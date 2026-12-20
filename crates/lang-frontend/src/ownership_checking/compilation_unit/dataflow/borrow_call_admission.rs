//! Sparse, immutable candidates for the existing straight-line borrow-call gate.
//! This is a scan cache, not a new admission proof or a CFG index.
use crate::{
    ast::{ExpressionId, ItemId, StatementId, TypeRefId},
    parser::{
        Expression, FunctionBody, FunctionForm, Item, NameMarker, ParsedFile, PrefixOperator,
        Statement,
    },
    source::{SourceId, Span},
};

pub(super) struct AdmissionIndex {
    functions: FunctionSpans,
    function_blocks: SourceBlockers,
    non_for_blocks: ExactSourceSpans,
    iteration_nothing: ExactSourceSpans,
    for_spans: ExactSourceSpans,
    direct_for_return_tails: std::collections::BTreeMap<usize, DirectForReturnTail>,
    direct_member_returns: std::collections::BTreeMap<usize, DirectMemberReturn>,
    direct_normal_members: std::collections::BTreeMap<usize, NameMarker>,
    call_blocks: SourceBlockers,
    nothing: OffsetBlockers,
    #[cfg(test)]
    visits: std::cell::Cell<usize>,
}

#[derive(Clone, Copy)]
pub(super) struct DirectMemberReturn {
    pub(super) receiver: NameMarker,
    pub(super) selector: NameMarker,
    pub(super) entry_scalar: Option<NameMarker>,
    pub(super) owner: ItemId,
    pub(super) tail: ExpressionId,
}

pub(super) struct DirectForReturnTail {
    pub(super) function: ItemId,
    pub(super) returns: TypeRefId,
    pub(super) value: ExpressionId,
    pub(super) span: Span,
}

impl AdmissionIndex {
    pub(super) fn new(parsed: &ParsedFile, is_nothing: impl Fn(ExpressionId) -> bool) -> Self {
        let mut index = Self {
            functions: FunctionSpans::Disjoint(Vec::new()),
            function_blocks: SourceBlockers::default(),
            non_for_blocks: ExactSourceSpans::default(),
            iteration_nothing: ExactSourceSpans::default(),
            for_spans: ExactSourceSpans::default(),
            direct_for_return_tails: Default::default(),
            direct_member_returns: Default::default(),
            direct_normal_members: Default::default(),
            call_blocks: SourceBlockers::default(),
            nothing: OffsetBlockers::default(),
            #[cfg(test)]
            visits: std::cell::Cell::new(0),
        };
        let mut functions = Vec::new();
        for (item, node) in parsed.ast().items().iter() {
            index.visit();
            if matches!(node.payload(), Item::Function { .. }) {
                functions.push(node.span());
                index.index_direct_normal_members(parsed, node.payload());
                index.index_direct_member_return(parsed, node.payload());
                if let Some((iteration, tail)) =
                    Self::direct_for_return_tail(parsed, item, node.payload())
                {
                    index
                        .direct_for_return_tails
                        .insert(iteration.index(), tail);
                }
            }
        }
        for (expression, node) in parsed.ast().expressions().iter() {
            index.visit();
            if matches!(
                node.payload(),
                Expression::If { .. }
                    | Expression::When { .. }
                    | Expression::Return { .. }
                    | Expression::Binary { .. }
            ) {
                index.function_blocks.push(node.span());
                index.non_for_blocks.push(node.span());
            }
            if matches!(
                node.payload(),
                Expression::NonNullAssert { .. }
                    | Expression::Prefix {
                        operator: PrefixOperator::Minus,
                        ..
                    }
            ) {
                index.call_blocks.push(node.span());
            }
            if matches!(node.payload(), Expression::Lambda { .. }) {
                index.non_for_blocks.push(node.span());
            }
            if is_nothing(expression) {
                index.nothing.push(node.span());
                index.iteration_nothing.push(node.span());
            }
        }
        for (_, node) in parsed.ast().statements().iter() {
            index.visit();
            if matches!(
                node.payload(),
                Statement::While { .. } | Statement::For { .. } | Statement::Loop { .. }
            ) {
                let span = node.span();
                index.function_blocks.push(span);
                if matches!(node.payload(), Statement::For { .. }) {
                    index.for_spans.push(span);
                } else {
                    index.non_for_blocks.push(span);
                }
            }
        }
        index.for_spans.finish();
        index.non_for_blocks.finish();
        index.iteration_nothing.finish();
        index.functions = FunctionSpans::new(functions);
        index.function_blocks.finish();
        index.call_blocks.finish();
        index.nothing.finish();
        index
    }

    fn index_direct_member_return(&mut self, parsed: &ParsedFile, item: &Item) {
        let Item::Function {
            parameters,
            extension_receiver: None,
            type_parameters,
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(body),
                    result_source: None,
                    ..
                },
            ..
        } = item
        else {
            return;
        };
        let (receiver, selector, entry_scalar) = match parameters.as_slice() {
            [receiver, selector] => (receiver, selector, None),
            [receiver, selector, scalar] if scalar.mode_marker.is_none() => {
                (receiver, selector, Some(scalar.name))
            }
            _ => return,
        };
        if !type_parameters.is_empty()
            || receiver.mode_marker.is_some()
            || selector.mode_marker.is_some()
        {
            return;
        }
        let ast = parsed.ast();
        let Ok(body) = ast.statements().get(*body) else {
            return;
        };
        let Statement::Block { elements } = body.payload() else {
            return;
        };
        let [binding, call, tail] = elements.as_slice() else {
            return;
        };
        let (Ok(binding), Ok(call), Ok(tail)) = (
            ast.statements().get(*binding),
            ast.statements().get(*call),
            ast.statements().get(*tail),
        ) else {
            return;
        };
        let (
            Statement::LocalVariable { declaration },
            Statement::Expression { expression },
            Statement::Expression { expression: tail },
        ) = (binding.payload(), call.payload(), tail.payload())
        else {
            return;
        };
        let Ok(call) = ast.expressions().get(*expression) else {
            return;
        };
        let Expression::Call {
            callee, arguments, ..
        } = call.payload()
        else {
            return;
        };
        if arguments.len() == 2
            && ast
                .expressions()
                .get(*callee)
                .is_ok_and(|node| matches!(node.payload(), Expression::Member { safe: false, .. }))
        {
            self.direct_member_returns.insert(
                expression.index(),
                DirectMemberReturn {
                    receiver: receiver.name,
                    selector: selector.name,
                    entry_scalar,
                    owner: *declaration,
                    tail: *tail,
                },
            );
        }
    }

    pub(super) fn direct_member_return(&self, call: ExpressionId) -> Option<DirectMemberReturn> {
        self.direct_member_returns.get(&call.index()).copied()
    }

    fn index_direct_normal_members(&mut self, parsed: &ParsedFile, item: &Item) {
        let Item::Function {
            parameters,
            extension_receiver: None,
            type_parameters,
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(body),
                    result_source: None,
                    ..
                },
            ..
        } = item
        else {
            return;
        };
        let [formal] = parameters.as_slice() else {
            return;
        };
        if !type_parameters.is_empty() || formal.mode_marker.is_some() {
            return;
        }
        let ast = parsed.ast();
        let Ok(block) = ast.statements().get(*body) else {
            return;
        };
        let Statement::Block { elements } = block.payload() else {
            return;
        };
        for &statement in elements {
            if let Ok(node) = ast.statements().get(statement)
                && let Statement::Expression { expression } = node.payload()
                && let Ok(call) = ast.expressions().get(*expression)
                && let Expression::Call {
                    callee, arguments, ..
                } = call.payload()
                && arguments.len() == 1
                && ast.expressions().get(*callee).is_ok_and(|node| {
                    matches!(node.payload(), Expression::Member { safe: false, .. })
                })
            {
                self.direct_normal_members
                    .insert(expression.index(), formal.name);
            }
        }
    }

    pub(super) fn normal_member_formal(&self, call: ExpressionId) -> Option<NameMarker> {
        self.direct_normal_members.get(&call.index()).copied()
    }

    fn direct_for_return_tail(
        parsed: &ParsedFile,
        function: ItemId,
        item: &Item,
    ) -> Option<(StatementId, DirectForReturnTail)> {
        let Item::Function {
            extension_receiver: None,
            type_parameters,
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(body),
                    type_ref,
                    result_source: None,
                    ..
                },
            ..
        } = item
        else {
            return None;
        };
        if !type_parameters.is_empty() {
            return None;
        }
        let ast = parsed.ast();
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let [.., iteration, tail] = elements.as_slice() else {
            return None;
        };
        if !matches!(
            ast.statements().get(*iteration).ok()?.payload(),
            Statement::For { .. }
        ) {
            return None;
        }
        let Statement::Expression { expression } = ast.statements().get(*tail).ok()?.payload()
        else {
            return None;
        };
        let tail = ast.expressions().get(*expression).ok()?;
        let Expression::Return {
            value: Some(value), ..
        } = tail.payload()
        else {
            return None;
        };
        Some((
            *iteration,
            DirectForReturnTail {
                function,
                returns: *type_ref,
                value: *value,
                span: tail.span(),
            },
        ))
    }

    pub(super) fn valued_iteration_tail(
        &self,
        statement: StatementId,
    ) -> Option<&DirectForReturnTail> {
        self.direct_for_return_tails.get(&statement.index())
    }

    pub(super) fn allows(&self, parsed: &ParsedFile, call: ExpressionId) -> bool {
        let Ok(node) = parsed.ast().expressions().get(call) else {
            return false;
        };
        let call = node.span();
        let Some(function) = self.functions.enclosing(call, || self.visit()) else {
            return false;
        };
        !self.function_blocks.within(function, || self.visit())
            && !self.call_blocks.within(call, || self.visit())
            // Preserve the old typed-Nothing check's offset-only containment.
            && !self.nothing.within(call, || self.visit())
    }

    // Map's first synchronous relay does not open the lambda/closure path,
    // even if the ordinary straight-line gate sees no control flow in it.
    pub(super) fn allows_bounded_map_call(&self, parsed: &ParsedFile, call: ExpressionId) -> bool {
        if !self.allows(parsed, call) {
            return false;
        }
        let Ok(call) = parsed.ast().expressions().get(call) else {
            return false;
        };
        let Some(function) = self.functions.enclosing(call.span(), || self.visit()) else {
            return false;
        };
        self.non_for_blocks.starting_within(function).is_empty()
    }

    // Exempt exactly the consuming for and the proven optional conditional jump.
    pub(super) fn allows_direct_iteration(
        &self,
        source: Span,
        statement: Span,
        stop: Option<(Span, Span)>,
        tail: Option<Span>,
        exact_guard: Option<Span>,
    ) -> bool {
        let Some(function) = self.functions.enclosing(source, || self.visit()) else {
            return false;
        };
        let is_exact = |span: Span| (span.start(), span.end());
        contains(function, statement)
            && contains(statement, source)
            && self.for_spans.starting_within(function) == [is_exact(statement)]
            && !self
                .non_for_blocks
                .starting_within(function)
                .iter()
                .any(|&(start, end)| {
                    end <= function.end()
                        && exact_guard.is_none_or(|guard| (start, end) != is_exact(guard))
                        && tail.is_none_or(|tail| (start, end) != is_exact(tail))
                        && stop.is_none_or(|(choice, jump)| {
                            (start, end) != is_exact(choice) && (start, end) != is_exact(jump)
                        })
                })
            && !self.call_blocks.within(source, || self.visit())
            && !self
                .iteration_nothing
                .starting_within(statement)
                .iter()
                .any(|&(start, end)| {
                    end <= statement.end()
                        && stop.is_none_or(|(_, jump)| (start, end) != is_exact(jump))
                })
    }

    pub(super) fn same_function(&self, declaration: Span, reference: Span) -> bool {
        let enclosing = |span| self.functions.enclosing(span, || self.visit());
        enclosing(declaration).is_some_and(|function| enclosing(reference) == Some(function))
    }

    #[inline]
    fn visit(&self) {
        #[cfg(test)]
        self.visits.set(self.visits.get() + 1);
    }
}

/// Most parsed files have disjoint function spans in one physical source.
/// Keep the original ordinal order when overlap makes the innermost rule
/// relevant, including equal-length ties and zero-width calls at a boundary.
enum FunctionSpans {
    Disjoint(Vec<Span>),
    Original(Vec<Span>),
}

impl FunctionSpans {
    fn new(functions: Vec<Span>) -> Self {
        if functions.len() <= 1 {
            return Self::Disjoint(functions);
        }
        let mut ordered = functions.clone();
        ordered.sort_unstable_by_key(|span| span.start());
        if ordered.windows(2).all(|pair| {
            pair[0].source_id() == pair[1].source_id() && pair[0].end() < pair[1].start()
        }) {
            Self::Disjoint(ordered)
        } else {
            Self::Original(functions)
        }
    }

    fn enclosing(&self, call: Span, mut visit: impl FnMut()) -> Option<Span> {
        let functions = match self {
            Self::Disjoint(functions) if functions.len() > 1 => {
                let end = functions.partition_point(|span| {
                    visit();
                    span.start() <= call.start()
                });
                let span = *functions.get(end.checked_sub(1)?)?;
                visit();
                return contains(span, call).then_some(span);
            }
            Self::Disjoint(functions) | Self::Original(functions) => functions,
        };
        functions
            .iter()
            .copied()
            .filter(|span| {
                visit();
                contains(*span, call)
            })
            .min_by_key(|span| span.end() - span.start())
    }
}

/// For a query [start, end], seek the first candidate starting at or after
/// start. If its suffix has an end at or before end, a contained blocker
/// exists. This does not assume that AST spans are nested or disjoint.
#[derive(Default)]
struct OffsetBlockers(Vec<(usize, usize)>);

impl OffsetBlockers {
    fn push(&mut self, span: Span) {
        self.0.push((span.start(), span.end()));
    }

    fn finish(&mut self) {
        self.0.sort_unstable();
        let mut min_end = usize::MAX;
        for (_, end) in self.0.iter_mut().rev() {
            min_end = min_end.min(*end);
            *end = min_end;
        }
    }

    fn within(&self, outer: Span, mut visit: impl FnMut()) -> bool {
        let first = self.0.partition_point(|&(start, _)| {
            visit();
            start < outer.start()
        });
        self.0.get(first).is_some_and(|&(_, end)| {
            visit();
            end <= outer.end()
        })
    }
}

// A ParsedFile normally has one physical source. Retain full SourceId
// equality (not just the raw index) even for spans from elsewhere.
#[derive(Default)]
struct SourceBlockers(Vec<(SourceId, OffsetBlockers)>);

impl SourceBlockers {
    fn push(&mut self, span: Span) {
        if let Some((_, offsets)) = self.0.iter_mut().find(|(id, _)| *id == span.source_id()) {
            offsets.push(span);
        } else {
            let mut offsets = OffsetBlockers::default();
            offsets.push(span);
            self.0.push((span.source_id(), offsets));
        }
    }

    fn finish(&mut self) {
        for (_, offsets) in &mut self.0 {
            offsets.finish();
        }
    }

    fn within(&self, outer: Span, visit: impl FnMut()) -> bool {
        self.0
            .iter()
            .find(|(id, _)| *id == outer.source_id())
            .is_some_and(|(_, offsets)| offsets.within(outer, visit))
    }
}

// Exact, source-qualified spans only for the one-direct-loop proof. A binary
// search restricts each query to that function or its single eligible loop.
#[derive(Default)]
struct ExactSourceSpans(Vec<(SourceId, Vec<(usize, usize)>)>);
impl ExactSourceSpans {
    fn push(&mut self, span: Span) {
        let offsets = (span.start(), span.end());
        if let Some((_, spans)) = self.0.iter_mut().find(|(id, _)| *id == span.source_id()) {
            spans.push(offsets);
        } else {
            self.0.push((span.source_id(), vec![offsets]));
        }
    }

    fn finish(&mut self) {
        for (_, spans) in &mut self.0 {
            spans.sort_unstable();
        }
    }

    fn starting_within(&self, span: Span) -> &[(usize, usize)] {
        let Some((_, spans)) = self.0.iter().find(|(id, _)| *id == span.source_id()) else {
            return &[];
        };
        let start = spans.partition_point(|&(start, _)| start < span.start());
        let end = spans.partition_point(|&(start, _)| start < span.end());
        &spans[start..end]
    }
}

fn contains(outer: Span, inner: Span) -> bool {
    outer.source_id() == inner.source_id()
        && outer.start() <= inner.start()
        && inner.end() <= outer.end()
}

#[cfg(test)]
mod tests;

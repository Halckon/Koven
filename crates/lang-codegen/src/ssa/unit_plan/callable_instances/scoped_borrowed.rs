//! Authenticate direct, synchronous uses of a borrowed callback formal before
//! lowering may forward independently checked capture permissions. This witness
//! cannot grant a loan, change the ordinary callable-view ABI, or prove loan ends.

use super::*;
use lang_frontend::{
    name_resolution::UnitReferenceTarget,
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitClosureCaptureSource,
    },
    type_checking::{BuiltinType, IntrinsicTypeConstructor},
};
use std::cell::OnceCell;
mod non_last_forward;
pub(in crate::ssa) use non_last_forward::NonLastBorrowSuffix;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BorrowedCallbackCustody {
    pub(in crate::ssa) formation: UnitExpressionId,
    pub(in crate::ssa) callable: CallableToken,
    pub(in crate::ssa) argument_index: usize,
    // Physical worker slot, including a trusted extension receiver when present.
    pub(in crate::ssa) parameter_index: usize,
    pub(in crate::ssa) extension: Option<UnitSymbolId>,
    pub(in crate::ssa) worker: UnitFunctionInstanceKey,
    pub(in crate::ssa) formal: UnitSymbolId,
    pub(in crate::ssa) invokes: BTreeSet<UnitExpressionId>,
    /// The only permitted nested use, keyed by constructor and direct initializer.
    pub(in crate::ssa) initializer: Option<(UnitExpressionId, UnitExpressionId)>,
    pub(in crate::ssa) captures: BTreeMap<UnitSymbolId, LoanKind>,
    pub(in crate::ssa) capture_order: Vec<UnitSymbolId>,
    /// Direct calls inside the worker that pass the callback formal itself on to a
    /// helper's borrowed callback formal; each helper gets its own private variant.
    pub(in crate::ssa) forwards: Vec<BorrowedForward>,
}

/// One hop of a borrowed callback formal handed, unchanged, to a helper declaration.
/// The helper's formal obeys the same direct-only discipline as the worker's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BorrowedForward {
    pub(in crate::ssa) call: UnitExpressionId,
    pub(in crate::ssa) argument_index: usize,
    pub(in crate::ssa) target: UnitCallableTarget,
    pub(in crate::ssa) parameter_index: usize,
    pub(in crate::ssa) suffix: Option<NonLastBorrowSuffix>,
    pub(in crate::ssa) formal: UnitSymbolId,
    pub(in crate::ssa) invokes: BTreeSet<UnitExpressionId>,
    pub(in crate::ssa) forwards: Vec<BorrowedForward>,
}

impl BorrowedCallbackCustody {
    /// The hop whose private variant serves `call`, searched through every level.
    pub(in crate::ssa) fn forward(&self, call: UnitExpressionId) -> Option<&BorrowedForward> {
        fn find(hops: &[BorrowedForward], call: UnitExpressionId) -> Option<&BorrowedForward> {
            hops.iter().find_map(|hop| {
                (hop.call == call)
                    .then_some(hop)
                    .or_else(|| find(&hop.forwards, call))
            })
        }
        find(&self.forwards, call)
    }
}

/// Maximum chain of helper hops a callback formal may be forwarded through.
const MAX_FORWARD_DEPTH: usize = 4;

type FormalUses = (BTreeSet<UnitExpressionId>, Vec<(UnitExpressionId, usize)>);

type Offsets = (usize, usize);
type CapturedSlots = (BTreeMap<UnitSymbolId, LoanKind>, Vec<UnitSymbolId>);

#[derive(Default)]
pub(super) struct Evidence {
    captures: OnceCell<BTreeMap<UnitExpressionId, Vec<usize>>>,
    refs: OnceCell<BTreeMap<UnitSymbolId, Vec<(SourceUnitId, Span)>>>,
    syntax: BTreeMap<SourceUnitId, SourceUses>,
    invocations: BTreeMap<UnitSymbolId, Option<FormalUses>>,
    non_last: OnceCell<non_last_forward::NonLastRows>,
}

#[derive(Default)]
struct SourceUses {
    direct: BTreeMap<Offsets, Option<(UnitExpressionId, Span)>>,
    // Plain unnamed name arguments: the enclosing call, argument index and call span.
    forwarded: BTreeMap<Offsets, Option<(UnitExpressionId, usize, Span)>>,
    // Prefix max of nested lambda end offsets. Any such enclosing lambda
    // would retain or reenter the callback outside a direct worker use.
    lambdas: Vec<(usize, usize)>,
}

fn offsets(span: Span) -> Offsets {
    (span.start(), span.end())
}

impl SourceUses {
    fn index(parsed: &ParsedFile, source: SourceUnitId) -> Self {
        let expressions = parsed.ast().expressions();
        let mut result = Self::default();
        for (id, node) in expressions.iter() {
            match node.payload() {
                Expression::Lambda { .. } => result.lambdas.push(offsets(node.span())),
                Expression::Call {
                    callee, arguments, ..
                } => {
                    for (index, argument) in arguments.iter().enumerate() {
                        let Ok(value) = expressions.get(argument.value) else {
                            continue;
                        };
                        if argument.named_prefix.is_none()
                            && argument.mode_marker.is_none()
                            && matches!(value.payload(), Expression::Name)
                        {
                            result
                                .forwarded
                                .entry(offsets(value.span()))
                                .and_modify(|existing| *existing = None)
                                .or_insert(Some((
                                    UnitExpressionId::new(source, id),
                                    index,
                                    node.span(),
                                )));
                        }
                    }
                    let Ok(callee) = expressions.get(*callee) else {
                        continue;
                    };
                    if matches!(callee.payload(), Expression::Name) {
                        result
                            .direct
                            .entry(offsets(callee.span()))
                            .and_modify(|existing| *existing = None)
                            .or_insert(Some((UnitExpressionId::new(source, id), node.span())));
                    }
                }
                _ => {}
            }
        }
        result.lambdas.sort_unstable();
        let mut max_end = 0;
        for (_, end) in &mut result.lambdas {
            max_end = max_end.max(*end);
            *end = max_end;
        }
        result
    }

    fn nested_in_lambda(&self, span: Span) -> bool {
        let end = self
            .lambdas
            .partition_point(|&(start, _)| start <= span.start());
        self.lambdas[..end]
            .last()
            .is_some_and(|&(_, max_end)| max_end >= span.end())
    }
}

impl Evidence {
    fn capture_rows(
        &self,
        owned: &dyn UnitLoweringFacts,
        typed: &CompilationUnitTypes,
        formation: UnitExpressionId,
    ) -> Option<Option<CapturedSlots>> {
        let index = self.captures.get_or_init(|| {
            let mut index = BTreeMap::<_, Vec<_>>::new();
            for (i, row) in owned.captures().iter().enumerate() {
                index.entry(row.lambda()).or_default().push(i);
            }
            index
        });
        let Some(rows) = index.get(&formation).filter(|rows| {
            rows.iter()
                .any(|&i| owned.captures()[i].borrow_kind() == Some(LoanKind::Exclusive))
        }) else {
            return Some(None);
        };
        let mut captures = BTreeMap::new();
        let mut order = Vec::with_capacity(rows.len());
        for &i in rows {
            let capture = owned.captures().get(i)?;
            let UnitClosureCaptureSource::Symbol(symbol) = capture.source() else {
                return None;
            };
            if capture.mode() != ClosureCaptureMode::Shared
                || capture.effect() != ClosureCaptureEffect::Borrow
                || symbol.source_unit() != formation.source_unit()
                || typed.symbol_type(symbol) != Some(capture.ty())
                || captures.insert(symbol, capture.borrow_kind()?).is_some()
            {
                return None;
            }
            order.push(symbol);
        }
        Some(Some((captures, order)))
    }

    /// Every use of `formal` inside its worker: direct invocations, and plain
    /// arguments handed to another call (resolved and checked by the planner).
    #[allow(clippy::too_many_arguments)]
    fn formal_uses(
        &mut self,
        names: &ValidatedCompilationUnitNames,
        parsed: &ParsedFile,
        typed: &CompilationUnitTypes,
        owned: &dyn UnitLoweringFacts,
        worker_source: SourceUnitId,
        worker_span: Span,
        formal: UnitSymbolId,
    ) -> Option<&FormalUses> {
        let refs = self.refs.get_or_init(|| {
            let mut index = BTreeMap::<_, Vec<_>>::new();
            for reference in names.names().references() {
                if let UnitReferenceTarget::Symbol(symbol) = reference.target() {
                    index
                        .entry(*symbol)
                        .or_default()
                        .push((reference.source_unit(), reference.span()));
                }
            }
            for spans in index.values_mut() {
                spans.sort_unstable_by_key(|&(source, span)| (source, offsets(span)));
                spans.dedup_by_key(|(source, span)| (*source, offsets(*span)));
            }
            index
        });
        let calls = self
            .syntax
            .entry(worker_source)
            .or_insert_with(|| SourceUses::index(parsed, worker_source));
        self.invocations
            .entry(formal)
            .or_insert_with(|| {
                let mut invokes = BTreeSet::new();
                let mut forwards = Vec::new();
                for &(source, span) in refs.get(&formal)? {
                    if source != worker_source || !span_contains(worker_span, span) {
                        return None;
                    }
                    if let Some(direct) = calls.direct.get(&offsets(span)) {
                        let (id, call_span) = (*direct)?;
                        let invocation = typed.call(id)?;
                        // Generic templates type the invocation by the formal's own
                        // return parameter; lowering checks the concrete thunk return.
                        if !span_contains(worker_span, call_span)
                            || calls.nested_in_lambda(call_span)
                            || invocation.target() != UnitCallTarget::FunctionValue
                            || invocation.receiver().is_some()
                            || invocation.borrow_return().is_some()
                            || invocation.aborts()
                            || owned.call_may_dispatch(id) != Some(true)
                            || !invokes.insert(id)
                        {
                            return None;
                        }
                        continue;
                    }
                    let (id, argument_index, call_span) =
                        (*calls.forwarded.get(&offsets(span))?)?;
                    if !span_contains(worker_span, call_span)
                        || calls.nested_in_lambda(call_span)
                        || forwards.iter().any(|&(call, _)| call == id)
                    {
                        return None;
                    }
                    // `m.withValue(k, f)` 在本体内同步调用 `f` 至多一次，与直接调用同样处理。
                    if let Some(query) = typed.map_with_value(id) {
                        let action = query.action();
                        if action.source_unit() != source
                            || parsed
                                .ast()
                                .expressions()
                                .get(action.expression())
                                .ok()?
                                .span()
                                != span
                            || !invokes.insert(id)
                        {
                            return None;
                        }
                        continue;
                    }
                    forwards.push((id, argument_index));
                }
                (!invokes.is_empty() || !forwards.is_empty()).then_some((invokes, forwards))
            })
            .as_ref()
    }
}

impl CallablePlanner<'_> {
    #[cfg(test)]
    fn observe_non_last_planner(
        &self,
        call: UnitExpressionId,
        stage: &'static str,
        accepted: bool,
    ) {
        if let Some(node) = self
            .parsed
            .get(call.source_unit().index())
            .and_then(|parsed| parsed.ast().expressions().get(call.expression()).ok())
        {
            crate::ssa::refine::route_gate_trace::non_last_planner_gate(
                node.span(),
                call,
                stage,
                accepted,
            );
        }
    }

    /// Record the proof only alongside an already frozen direct dispatch.
    /// Missing proof never authorizes the exclusive capture in the ordinary ABI.
    pub(super) fn freeze_borrowed_callback_custody(
        &mut self,
        caller: SourceToken,
        call: &UnitCallDescriptor,
    ) {
        let proof = self.borrowed_callback_custody(caller, call);
        let site = call.expression();
        #[cfg(test)]
        self.observe_non_last_planner(site, "custody-proof", proof.is_some());
        let Some(proof) = proof else {
            #[cfg(test)]
            self.observe_non_last_planner(site, "custody-published", false);
            return;
        };
        self.plan
            .borrowed_callback_formation
            .entry((caller, proof.formation))
            .and_modify(|prior| {
                if *prior != Some(site) {
                    *prior = None;
                }
            })
            .or_insert(Some(site));
        self.plan
            .borrowed_callback_custody
            .insert((caller, site), proof);
        #[cfg(test)]
        self.observe_non_last_planner(site, "custody-published", true);
    }

    fn borrowed_callback_custody(
        &mut self,
        caller: SourceToken,
        call: &UnitCallDescriptor,
    ) -> Option<BorrowedCallbackCustody> {
        let site = call.expression();
        let route = self.plan.call_site(caller, site)?;
        let worker = route.dispatch_key()?.clone();
        let worker = &worker;
        let UnitCallableTarget::Declaration(target) = worker.target() else {
            return None;
        };
        let unit = self.typed.types().builtin(BuiltinType::Unit)?;
        let template = self.templates.get(*self.by_target.get(&worker.target())?)?;
        let signature = unit_callable_signature(self.typed, worker.target())?;
        // A trusted or range extension takes its receiver as an ordinary leading shared
        // formal, so the callback's entity slot follows it; methods keep a real receiver.
        let extension =
            signature.trusted_extension().is_some() || signature.range_extension().is_some();
        let receiver_ok = match call.receiver() {
            None => signature.receiver().is_none(),
            Some(receiver) => extension && receiver.mode() == ParameterMode::Borrow,
        };
        if call.target() != UnitCallTarget::Declaration(target)
            || !route.delegation().is_empty()
            || !worker.callable_arguments().is_empty()
            || worker.deinit_owner().is_some()
            || worker.static_self().is_some()
            || !receiver_ok
            || call.borrow_return().is_some()
            || call.aborts()
            || self.owned.call_may_dispatch(site) != Some(true)
        {
            return None;
        }
        if template.owner.is_some() || !signature.has_body() {
            return None;
        }
        // Generic callees are monomorphized per instance: compare against the formal's
        // concrete type under this worker's own substitutions.
        let worker_substitutions = self.substitutions(worker, template.span).ok()?;
        // A scalar List or an owned String cannot retain a caller capture loan.
        // The String route additionally requires a synchronous inout callback.
        let worker_return = resolve_concrete_type(
            self.typed,
            signature.return_type(),
            &worker_substitutions,
            None,
            template.span,
        )
        .ok()?;
        let list_element = match self.typed.types().get(worker_return) {
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::List,
                arguments,
            }) => match arguments.as_slice() {
                [elem] if self.scalar_or_unit(*elem, unit) || self.scalar_value_class(*elem) => {
                    Some(*elem)
                }
                _ => None,
            },
            _ => None,
        };
        let list = list_element.is_some();
        let string = self.typed.types().builtin(BuiltinType::String) == Some(worker_return);
        if worker_return != call.return_type()
            || !(list
                || string
                || self.scalar_or_unit(worker_return, unit)
                || self.scalar_value_class(worker_return))
        {
            return None;
        }

        let parsed_caller = self.parsed.get(site.source_unit().index())?;
        let expressions = parsed_caller.ast().expressions();
        let call_node = expressions.get(site.expression()).ok()?;
        let Expression::Call { arguments, .. } = call_node.payload() else {
            return None;
        };
        if arguments.len() != call.arguments().len() {
            return None;
        }
        let mut proof = None;
        let mut seen_arguments = BTreeSet::new();
        for mapping in call.arguments() {
            let argument_index = mapping.argument_index();
            let parameter_index = mapping.parameter_index();
            let formation =
                UnitExpressionId::new(site.source_unit(), arguments.get(argument_index)?.value);
            if !seen_arguments.insert(argument_index)
                || !self.owned.call_argument_completed(formation)
            {
                return None;
            }
            let Some(callable) = self.plan.borrowed_argument(caller, formation) else {
                continue;
            };
            if !matches!(self.plan.callable(callable), Some(CallableKey::Lambda {
                owner, expression
            }) if *owner == caller && *expression == formation)
            {
                continue;
            }
            let Some((captures, capture_order)) = self
                .scoped_borrowed_evidence
                .capture_rows(self.owned, self.typed, formation)?
            else {
                continue;
            };
            let caller_key = self.plan.source(caller)?;
            let caller_template = self
                .templates
                .get(*self.by_target.get(&caller_key.target())?)?;
            let syntax = self
                .scoped_borrowed_evidence
                .syntax
                .entry(site.source_unit())
                .or_insert_with(|| SourceUses::index(parsed_caller, site.source_unit()));
            if caller_key.deinit_owner().is_some()
                || caller_template.source_unit != site.source_unit()
                || !span_contains(caller_template.span, call_node.span())
                || syntax.nested_in_lambda(call_node.span())
            {
                return None;
            }
            let parameter = signature.parameters().get(parameter_index)?;
            let formal = parameter.symbol()?;
            let expected = resolve_concrete_type(
                self.typed,
                parameter.ty(),
                &worker_substitutions,
                None,
                parameter.span(),
            )
            .ok()?;
            let mapped = resolve_concrete_type(
                self.typed,
                mapping.parameter_type(),
                &BTreeMap::new(),
                None,
                parameter.span(),
            )
            .ok()?;
            if proof.is_some()
                || formal.source_unit() != template.source_unit
                || parameter.mode() != ParameterMode::Borrow
                || mapping.mode() != ParameterMode::Borrow
                || mapped != expected
                || self.typed.expression_type(formation) != Some(expected)
                || !matches!(self.typed.types().get(expected), Some(UnitTypeKind::Function {
                     move_only: false, return_type, parameters,
                }) if (self.scalar_or_unit(*return_type, unit) || self.scalar_value_class(*return_type))
                    && (!string || (*return_type == unit && matches!(parameters.as_slice(),
                       [p] if p.mode() == ParameterMode::Inout)))
                    && (!list || (Some(*return_type) == list_element && matches!(parameters.as_slice(),
                       [p] if p.mode() == ParameterMode::Borrow))))
                || !matches!(
                    expressions.get(formation.expression()).ok()?.payload(),
                    Expression::Lambda {
                        move_span: None,
                        ..
                    }
                )
                || !matches!(self.owned.callable_origin(formation).map(|fact| fact.origin()),
                    Some(UnitCallableOrigin::Lambda(actual)) if actual == formation)
            {
                return None;
            }
            let (source_unit, span) = (template.source_unit, template.span);
            let mut visited = BTreeSet::from([worker.target()]);
            let tree = self.formal_tree(source_unit, span, formal, 0, &mut visited);
            #[cfg(test)]
            self.observe_non_last_planner(site, "formal-tree-accepted", tree.is_some());
            let (invokes, forwards, initializer) = match tree {
                Some((invokes, forwards)) if (!list && !string) || forwards.is_empty() => {
                    (invokes, forwards, None)
                }
                None if list => {
                    if captures.keys().any(|&s| {
                        !self
                            .typed
                            .symbol_type(s)
                            .is_some_and(|ty| self.scalar_primitive(ty))
                    }) {
                        return None;
                    }
                    let (constructor, lambda, invoke) = self.list_initializer(worker, formal)?;
                    (
                        BTreeSet::from([invoke]),
                        Vec::new(),
                        Some((constructor, lambda)),
                    )
                }
                _ => return None,
            };
            if forwards.iter().any(|hop| hop.suffix.is_some())
                && (extension
                    || template.source_unit != site.source_unit()
                    || argument_index != 1
                    || parameter_index != 1
                    || call.arguments().len() != 2
                    || capture_order.len() != 1
                    || captures.get(&capture_order[0]) != Some(&LoanKind::Exclusive)
                    || self.typed.symbol_type(capture_order[0])
                        != self.typed.types().builtin(BuiltinType::Int))
            {
                return None;
            }
            proof = Some(BorrowedCallbackCustody {
                formation,
                callable,
                argument_index,
                // Entity slot of the callback formal in the lowered worker.
                parameter_index: parameter_index + usize::from(extension),
                extension: signature
                    .extension_receiver_symbol()
                    .filter(|_| extension && call.receiver().is_some()),
                worker: worker.clone(),
                formal,
                invokes,
                initializer,
                captures,
                capture_order,
                forwards,
            });
        }
        proof
    }

    /// A nested use is normally rejected. Permit a single direct invocation
    /// only inside a List constructor's own inline, synchronously lent lambda.
    /// Both its shared captures must be the worker's original borrowed inputs.
    fn list_initializer(
        &self,
        worker: &UnitFunctionInstanceKey,
        formal: UnitSymbolId,
    ) -> Option<(UnitExpressionId, UnitExpressionId, UnitExpressionId)> {
        use lang_frontend::type_checking::{ContainerConstructionKind, SequentialContainerKind};
        let template = self.templates.get(*self.by_target.get(&worker.target())?)?;
        let signature = unit_callable_signature(self.typed, worker.target())?;
        let source = template.source_unit;
        let (root, ty) = match signature.parameters() {
            [callback] if callback.symbol() == Some(formal) => {
                let extension = signature.trusted_extension()?;
                if extension.callable() != worker.target()
                    || extension.receiver_mode() != ParameterMode::Borrow
                    || extension.source() != template.span.source_id()
                {
                    return None;
                }
                (
                    signature.extension_receiver_symbol()?,
                    extension.receiver_type(),
                )
            }
            [owner, callback]
                if callback.symbol() == Some(formal)
                    && owner.mode() == ParameterMode::Borrow
                    && signature.receiver().is_none() =>
            {
                (owner.symbol()?, owner.ty())
            }
            _ => return None,
        };
        let substitutions = self.substitutions(worker, template.span).ok()?;
        let ty = resolve_concrete_type(self.typed, ty, &substitutions, None, template.span).ok()?;
        let Some(UnitTypeKind::Intrinsic {
            constructor,
            arguments,
        }) = self.typed.types().get(ty)
        else {
            return None;
        };
        // Only List has an ordinary formal route. The other inputs must be
        // the authenticated shared receiver, never a same-typed argument.
        let supported = match constructor {
            IntrinsicTypeConstructor::List => true,
            IntrinsicTypeConstructor::Array
            | IntrinsicTypeConstructor::MutableList
            | IntrinsicTypeConstructor::View => {
                signature.trusted_extension().is_some()
                    && signature.extension_receiver_symbol() == Some(root)
            }
            _ => false,
        };
        if !supported || arguments.len() != 1 {
            return None;
        }

        // formal_tree already indexed *all* references, including uncalled uses.
        let evidence = &self.scoped_borrowed_evidence;
        let &[(unit, span)] = evidence.refs.get()?.get(&formal)?.as_slice() else {
            return None;
        };
        let syntax = evidence.syntax.get(&source)?;
        let (invoke, _) = (*syntax.direct.get(&offsets(span))?)?;
        let call = self.typed.call(invoke)?;
        if unit != source
            || call.target() != UnitCallTarget::FunctionValue
            || call.receiver().is_some()
            || call.borrow_return().is_some()
            || call.aborts()
            || self.owned.call_may_dispatch(invoke) != Some(true)
        {
            return None;
        }
        // Only an expression body returning the constructor itself may carry
        // this proof. A local binding or a branch does not inherit the scope.
        use lang_frontend::parser::{FunctionBody, FunctionForm};
        let file = self.parsed.get(source.index())?;
        let (
            _,
            Item::Function {
                form:
                    FunctionForm::Explicit {
                        body: FunctionBody::Expression { expression, .. },
                        ..
                    },
                ..
            },
            _,
        ) = crate::ssa::unit_lower::unwrap_modified(file, template.item).ok()?
        else {
            return None;
        };
        let constructor = UnitExpressionId::new(source, expression);
        let descriptor = self.typed.container_construction(constructor)?;
        if descriptor.kind() != ContainerConstructionKind::RuntimeLength
            || descriptor.container() != SequentialContainerKind::List
            || descriptor.container_type() != signature.return_type()
            || descriptor.parameter_modes() != [ParameterMode::Borrow, ParameterMode::Borrow]
        {
            return None;
        }
        let ast = file.ast();
        let expressions = ast.expressions();
        let Expression::Call { arguments, .. } = expressions.get(expression).ok()?.payload() else {
            return None;
        };
        let [_, initializer] = arguments.as_slice() else {
            return None;
        };
        let lambda = UnitExpressionId::new(source, initializer.value);
        let Expression::Lambda {
            move_span: None,
            body,
            parameters,
            ..
        } = expressions.get(initializer.value).ok()?.payload()
        else {
            return None;
        };
        let Statement::LambdaBody { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let ([statement], [binder]) = (elements.as_slice(), parameters.as_slice()) else {
            return None;
        };
        if !matches!(ast.statements().get(*statement).ok()?.payload(),
            Statement::Expression { expression } if *expression == invoke.expression())
        {
            return None;
        }
        // The sole element loan must use the captured source and this lambda's
        // own index. User-defined arithmetic and nested calls stay unsupported.
        let Expression::Call { arguments, .. } =
            expressions.get(invoke.expression()).ok()?.payload()
        else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        let arg = UnitExpressionId::new(source, arg.value);
        let (receiver, index) = if let Some(element) = self.typed.element_place(arg) {
            (element.receiver(), element.index())
        } else {
            let element = self.typed.range_element_place(arg)?;
            (element.receiver(), element.index())
        };
        let reads = evidence.refs.get()?;
        let index_symbol = self
            .names
            .names()
            .source_units()
            .get(source.index())?
            .resolution()
            .symbols()
            .iter()
            .find(|s| {
                s.span() == *binder
                    && s.kind() == lang_frontend::name_resolution::SymbolKind::LambdaParameter
            })?;
        let refers = |id: UnitExpressionId, symbol| {
            let span = expressions.get(id.expression()).ok()?.span();
            (id.source_unit() == source && reads.get(&symbol)?.contains(&(source, span)))
                .then_some(())
        };
        refers(receiver, root)?;
        refers(index, UnitSymbolId::new(source, index_symbol.id()))?;
        let mut required = BTreeSet::from([root, formal]);
        for &i in evidence.captures.get()?.get(&lambda)? {
            let capture = self.owned.captures().get(i)?;
            let UnitClosureCaptureSource::Symbol(symbol) = capture.source() else {
                return None;
            };
            if !required.remove(&symbol)
                || capture.mode() != ClosureCaptureMode::Shared
                || capture.effect() != ClosureCaptureEffect::Borrow
                || capture.borrow_kind() != Some(LoanKind::Shared)
                || self.typed.symbol_type(symbol) != Some(capture.ty())
            {
                return None;
            }
        }
        required.is_empty().then_some((constructor, lambda, invoke))
    }

    /// Resolve a formal's direct invocations and, recursively, every helper it is
    /// forwarded to. Each helper must be a plain body-carrying declaration taking the
    /// callback as its last, borrowed argument; recursion through a cycle is refused.
    fn formal_tree(
        &mut self,
        source_unit: SourceUnitId,
        span: Span,
        formal: UnitSymbolId,
        depth: usize,
        visited: &mut BTreeSet<UnitCallableTarget>,
    ) -> Option<(BTreeSet<UnitExpressionId>, Vec<BorrowedForward>)> {
        let (invokes, forward_uses) = self
            .scoped_borrowed_evidence
            .formal_uses(
                self.names,
                self.parsed.get(source_unit.index())?,
                self.typed,
                self.owned,
                source_unit,
                span,
                formal,
            )?
            .clone();
        let exact_outer = depth == 0 && invokes.is_empty() && forward_uses.len() == 1;
        let mut forwards = Vec::with_capacity(forward_uses.len());
        for (call_id, argument_index) in forward_uses {
            if depth >= MAX_FORWARD_DEPTH {
                return None;
            }
            let call = self.typed.call(call_id)?;
            let UnitCallTarget::Declaration(declaration) = call.target() else {
                return None;
            };
            let target = UnitCallableTarget::Declaration(declaration);
            if call.receiver().is_some()
                || call.borrow_return().is_some()
                || call.aborts()
                || self.owned.call_may_dispatch(call_id) != Some(true)
            {
                return None;
            }
            let suffix = if argument_index.checked_add(1) == Some(call.arguments().len()) {
                None
            } else if exact_outer && argument_index == 0 {
                if visited.len() != 1 {
                    return None;
                }
                #[cfg(test)]
                self.observe_non_last_planner(call_id, "non-last-attempt", true);
                let result =
                    self.non_last_borrow_suffix(*visited.first()?, formal, call_id, target);
                #[cfg(test)]
                self.observe_non_last_planner(
                    call_id,
                    "non-last-suffix-accepted",
                    result.is_some(),
                );
                Some(result?)
            } else {
                return None;
            };
            if !visited.insert(target) {
                return None;
            }
            let mapping = call
                .arguments()
                .iter()
                .find(|mapping| mapping.argument_index() == argument_index)?;
            let signature = unit_callable_signature(self.typed, target)?;
            let helper = self.templates.get(*self.by_target.get(&target)?)?;
            let (helper_source, helper_span) = (helper.source_unit, helper.span);
            let parameter = signature.parameters().get(mapping.parameter_index())?;
            let helper_formal = parameter.symbol()?;
            if helper.owner.is_some()
                || !signature.has_body()
                || signature.receiver().is_some()
                || signature.extension_receiver_symbol().is_some()
                || mapping.mode() != ParameterMode::Borrow
                || parameter.mode() != ParameterMode::Borrow
                || helper_formal.source_unit() != helper_source
                || !matches!(
                    self.typed.types().get(parameter.ty()),
                    Some(UnitTypeKind::Function {
                        move_only: false,
                        ..
                    })
                )
            {
                return None;
            }
            let (helper_invokes, helper_forwards) = self.formal_tree(
                helper_source,
                helper_span,
                helper_formal,
                depth + 1,
                visited,
            )?;
            if suffix.is_some() && (helper_invokes.len() != 1 || !helper_forwards.is_empty()) {
                return None;
            }
            // A helper stays visited: each appears once in the whole tree, so every
            // forwarding call names exactly one private variant.
            forwards.push(BorrowedForward {
                call: call_id,
                argument_index,
                target,
                parameter_index: mapping.parameter_index(),
                suffix,
                formal: helper_formal,
                invokes: helper_invokes,
                forwards: helper_forwards,
            });
        }
        Some((invokes, forwards))
    }

    fn scalar_primitive(&self, ty: UnitTypeId) -> bool {
        matches!(
            self.typed.types().get(ty),
            Some(UnitTypeKind::Builtin(
                BuiltinType::Boolean
                    | BuiltinType::Char
                    | BuiltinType::Byte
                    | BuiltinType::Short
                    | BuiltinType::Int
                    | BuiltinType::Long
                    | BuiltinType::UByte
                    | BuiltinType::UShort
                    | BuiltinType::UInt
                    | BuiltinType::ULong
                    | BuiltinType::Float
                    | BuiltinType::Double
            ))
        )
    }

    fn scalar_or_unit(&self, ty: UnitTypeId, unit: UnitTypeId) -> bool {
        ty == unit || self.scalar_primitive(ty)
    }

    fn scalar_value_class(&self, ty: UnitTypeId) -> bool {
        is_scalar_value_class(self.typed, ty, &mut BTreeSet::new())
    }
}

pub(in crate::ssa) fn is_scalar_value_class(
    typed: &CompilationUnitTypes,
    ty: UnitTypeId,
    visited: &mut BTreeSet<UnitTypeId>,
) -> bool {
    use lang_frontend::type_checking::{Copyability, NominalKind};
    if typed.copyability(ty) != Copyability::Copyable {
        return false;
    }
    match typed.types().get(ty) {
        Some(UnitTypeKind::Builtin(
            BuiltinType::Boolean
            | BuiltinType::Char
            | BuiltinType::Byte
            | BuiltinType::Short
            | BuiltinType::Int
            | BuiltinType::Long
            | BuiltinType::UByte
            | BuiltinType::UShort
            | BuiltinType::UInt
            | BuiltinType::ULong
            | BuiltinType::Float
            | BuiltinType::Double,
        )) => true,
        Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) => {
            let Some(nominal) = typed
                .signatures()
                .declaration(*declaration)
                .and_then(|signature| signature.nominal())
            else {
                return false;
            };
            if nominal.kind() != NominalKind::ValueClass || !visited.insert(ty) {
                return false;
            }
            let ok = crate::ssa::unit_plan::resolve_nominal_runtime_field_types(
                typed, ty, nominal, arguments,
            )
            .is_ok_and(|fields| {
                !fields.is_empty()
                    && fields
                        .into_iter()
                        .all(|field| is_scalar_value_class(typed, field, visited))
            });
            visited.remove(&ty);
            ok
        }
        _ => false,
    }
}

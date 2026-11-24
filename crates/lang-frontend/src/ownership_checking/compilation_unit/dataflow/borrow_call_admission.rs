//! Sparse, immutable candidates for the existing straight-line borrow-call gate.
//! This is a scan cache, not a new admission proof or a CFG index.
use crate::{
    ast::ExpressionId,
    parser::{Expression, Item, ParsedFile, PrefixOperator, Statement},
    source::{SourceId, Span},
};

#[derive(Default)]
pub(super) struct AdmissionIndex {
    functions: Vec<Span>,
    function_blocks: SourceBlockers,
    call_blocks: SourceBlockers,
    nothing: OffsetBlockers,
    #[cfg(test)]
    visits: std::cell::Cell<usize>,
}

impl AdmissionIndex {
    pub(super) fn new(parsed: &ParsedFile, is_nothing: impl Fn(ExpressionId) -> bool) -> Self {
        let mut index = Self::default();
        for (_, node) in parsed.ast().items().iter() {
            index.visit();
            if matches!(node.payload(), Item::Function { .. }) {
                index.functions.push(node.span());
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
            if is_nothing(expression) {
                index.nothing.push(node.span());
            }
        }
        for (_, node) in parsed.ast().statements().iter() {
            index.visit();
            if matches!(
                node.payload(),
                Statement::While { .. } | Statement::For { .. } | Statement::Loop { .. }
            ) {
                index.function_blocks.push(node.span());
            }
        }
        index.function_blocks.finish();
        index.call_blocks.finish();
        index.nothing.finish();
        index
    }

    pub(super) fn allows(&self, parsed: &ParsedFile, call: ExpressionId) -> bool {
        let Ok(node) = parsed.ast().expressions().get(call) else {
            return false;
        };
        let call = node.span();
        // Keep original iteration order, including min_by_key's equal-length tie rule.
        let Some(function) = self
            .functions
            .iter()
            .copied()
            .filter(|span| {
                self.visit();
                contains(*span, call)
            })
            .min_by_key(|span| span.end() - span.start())
        else {
            return false;
        };
        !self.function_blocks.within(function, || self.visit())
            && !self.call_blocks.within(call, || self.visit())
            // Preserve the old typed-Nothing check's offset-only containment.
            && !self.nothing.within(call, || self.visit())
    }

    #[inline]
    fn visit(&self) {
        #[cfg(test)]
        self.visits.set(self.visits.get() + 1);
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

fn contains(outer: Span, inner: Span) -> bool {
    outer.source_id() == inner.source_id()
        && outer.start() <= inner.start()
        && inner.end() <= outer.end()
}

#[cfg(test)]
mod tests;

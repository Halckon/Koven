//! AST 源码区间内的 `Result` 传播与嵌套 lambda 边界查询。
use super::*;

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn span_has_result_propagation(&self, span: Span) -> bool {
        self.inputs
            .parsed
            .ast()
            .expressions()
            .iter()
            .any(|(id, candidate)| {
                let target = candidate.span();
                span.source_id() == target.source_id()
                    && span.start() <= target.start()
                    && target.end() <= span.end()
                    && self.inputs.typed.result_propagation(self.id(id)).is_some()
                    && !self.inside_enclosing_lambda(span, target)
            })
    }

    pub(super) fn inside_enclosing_lambda(&self, span: Span, target: Span) -> bool {
        self.inputs
            .parsed
            .ast()
            .expressions()
            .iter()
            .any(|(_, boundary)| {
                let bspan = boundary.span();
                matches!(boundary.payload(), Expression::Lambda { .. })
                    && bspan != target
                    && span.source_id() == bspan.source_id()
                    && span.start() <= bspan.start()
                    && bspan.end() <= span.end()
                    && bspan.start() <= target.start()
                    && target.end() <= bspan.end()
            })
    }
}

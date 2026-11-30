//! Runtime container predicates for the ordinary statement walk.
use super::*;

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn stmt_has_runtime_container(
        &self,
        statement: lang_frontend::ast::StatementId,
    ) -> bool {
        let Ok(stmt) = self.inputs.parsed.ast().statements().get(statement) else {
            return false;
        };
        let span = stmt.span();
        self.inputs
            .parsed
            .ast()
            .expressions()
            .iter()
            .any(|(expr_id, node)| {
                let expr_span = node.span();
                span.source_id() == expr_span.source_id()
                    && span.start() <= expr_span.start()
                    && expr_span.end() <= span.end()
                    && self
                        .inputs
                        .typed
                        .container_construction(self.id(expr_id))
                        .is_some_and(|d| d.kind() == ContainerConstructionKind::RuntimeLength)
            })
    }
}

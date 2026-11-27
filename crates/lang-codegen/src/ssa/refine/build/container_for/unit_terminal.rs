//! Match the actual local Unit materialization after an exact terminal operation.
use super::*;
use crate::ssa::refine::body::RStmt;
use lang_frontend::parser::{Item, NameMarker, Statement};

impl Builder<'_, '_> {
    /// Ignore only the exact newly emitted lexical Unit slot, never arbitrary tail work.
    pub(super) fn before_terminal_unit_binding<'a>(
        &self,
        statement: StatementId,
        operations: &'a [RStmt],
        span: Span,
    ) -> Result<&'a [RStmt], LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let ast = self.inputs.parsed.ast();
        let node = ast.statements().get(statement).map_err(|_| missing())?;
        let Statement::LocalVariable { declaration } = node.payload() else {
            return Err(missing());
        };
        let item = ast.items().get(*declaration).map_err(|_| missing())?;
        let Item::Variable {
            name: NameMarker::Present(name),
            ..
        } = item.payload()
        else {
            return Err(missing());
        };
        let symbol = self.declared_symbol(*name)?;
        let ty = self
            .symbol_type(symbol)
            .filter(|ty| self.is_unit(*ty))
            .ok_or_else(missing)?;
        let (unit, prefix) = operations.split_last().ok_or_else(missing)?;
        let [slot] = unit.results.as_slice() else {
            return Err(missing());
        };
        if !matches!(unit.op, ROp::Constant(ScalarConstant::Unit))
            || unit.span != node.span()
            || self.bindings.get(&symbol) != Some(slot)
            || self.body.slots[slot.0] != EntityType::Value(self.ssa_type(ty, span)?)
            || prefix
                .iter()
                .any(|op| op.results.contains(slot) || op.op.operands().contains(slot))
        {
            return Err(missing());
        }
        Ok(prefix)
    }
}

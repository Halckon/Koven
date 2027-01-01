//! Lower the same named Copyable enum owner through transparent grouping.
use super::Builder;
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    refine::body::Slot,
};
use lang_frontend::{
    ownership_checking::UnitDropPoint,
    source::Span,
    type_checking::{UnitAggregateProjectionDescriptor, UnitTypeId},
};

impl Builder<'_, '_> {
    pub(super) fn grouped_enum_payload_owner(
        &mut self,
        projection: UnitAggregateProjectionDescriptor,
        root: UnitTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let (chain, symbol) = self
            .inputs
            .grouped_copy_enum_name(projection)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let name = *chain
            .last()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let narrowed_copy_enum = self.symbol_type(symbol).is_some_and(|declared| {
            matches!(
                self.inputs.typed.types().get(declared),
                Some(lang_frontend::type_checking::UnitTypeKind::Nullable(inner))
                    if self.c(*inner) == root
            )
        });
        if (self.symbol_type(symbol) != Some(root) && !narrowed_copy_enum) || self.move_only(root) {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let owner = self.narrowed_or_copyable_read(symbol, root, self.span(name))?;
        // The caller consumes the outer group's AfterExpression point.
        // Consume the inner name and any intermediate groups exactly once,
        // in the authored expression completion order.
        for inner in chain[1..].iter().rev() {
            self.drops(UnitDropPoint::AfterExpression(self.unit(*inner)))?;
        }
        Ok(owner)
    }
}

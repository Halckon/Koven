//! Explicit `return` lowering in the refined CFG.
use lang_frontend::{
    ast::ExpressionId, ownership_checking::UnitDropPoint, source::Span, type_checking::UnitTypeKind,
};

use super::{Builder, Lowered};
use crate::ssa::lowering_support::{LoweringError, LoweringErrorKind, error};

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn return_expression(
        &mut self,
        expression: ExpressionId,
        value: Option<ExpressionId>,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        if self.inputs.borrow_return.is_some() {
            let value = value.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            return self.lower_borrow_return(expression, value, span);
        }
        if self.inputs.carrier_return.is_some() {
            let value = value.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            return self.lower_carrier_return(expression, value, span);
        }
        let invariant = self.invariant_return_entry(expression, value, span)?;
        let unit_return = self.is_unit(self.inputs.return_type);
        let result = match value {
            Some(value) => {
                let saved_expected = self.expected_nullable;
                self.expected_nullable = if matches!(
                    self.inputs.typed.types().get(self.inputs.return_type),
                    Some(UnitTypeKind::Nullable(_))
                ) {
                    self.ssa_type(self.inputs.return_type, span).ok()
                } else {
                    None
                };
                let lowered = match self.returned_nullable_binding(value) {
                    Ok(Some(owner)) => Ok(Lowered::Value(owner)),
                    Ok(None) => self.expression_for_storage(value, self.inputs.return_type),
                    Err(error) => Err(error),
                };
                self.expected_nullable = saved_expected;
                let result = match lowered? {
                    Lowered::Value(slot) => {
                        Some(self.adapt(slot, value, self.inputs.return_type)?)
                    }
                    Lowered::Diverged => {
                        self.unreachable_drop_points
                            .push(UnitDropPoint::ControlTransfer(self.unit(expression)));
                        return Ok(Lowered::Diverged);
                    }
                    // An explicit Unit return still evaluates its operand and runs exit cleanup.
                    Lowered::Unit if unit_return && self.is_unit(self.expression_type(value)?) => {
                        None
                    }
                    Lowered::Unit => {
                        return Err(error(LoweringErrorKind::MissingFact, self.span(value)));
                    }
                };
                self.deliver(value);
                result
            }
            None => None,
        };
        self.end_enclosing_index_receiver_loans(span)?;
        self.finish_return_drops(UnitDropPoint::ControlTransfer(self.unit(expression)), span)?;
        self.arm_mixed_loop_return(self.unit(expression), unit_return && value.is_none(), span)?;
        self.owner_return(expression, result, unit_return, span)?;
        self.invariant_return_emitted(invariant.as_ref(), span)?;
        Ok(Lowered::Diverged)
    }
}

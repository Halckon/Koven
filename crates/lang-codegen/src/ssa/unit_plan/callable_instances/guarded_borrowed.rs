//! A selected callback gets the original concrete arms, never a joined owner.
use super::*;
use lang_frontend::{
    name_resolution::UnitReferenceTarget,
    ownership_checking::{LoanKind, UnitLoanFact, UnitLoanTarget},
    parser::{IntegerLiteralKind, LiteralKind},
    type_checking::BuiltinType,
};

impl CallablePlanner<'_> {
    pub(super) fn guarded_borrowed_arms(
        &self,
        caller: &UnitFunctionInstanceKey,
        descriptor: &UnitCallDescriptor,
        expression: UnitExpressionId,
        parameter_slot: usize,
        span: Span,
    ) -> Result<Option<[(UnitExpressionId, UnitSymbolId); 2]>, LoweringError> {
        let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
        let call = descriptor.expression();
        if let Some(proof) = self.owned.retained_alias_view(call) {
            if let Some(first) = proof.first_call()
                && (proof.callback_slot() != 1
                    || first.callback_slot() != 1
                    || self
                        .typed
                        .call(first.call())
                        .is_none_or(|earlier| earlier.target() != descriptor.target())
                    || self
                        .typed
                        .call(proof.points().1)
                        .is_none_or(|terminal| terminal.target() != descriptor.target())
                    || !matches!(descriptor.target(), UnitCallTarget::Declaration(_))
                    || !descriptor.instance().type_arguments().is_empty())
            {
                return Err(missing());
            }
            let (view, scalar, slot, temporary) = if proof.points().1 == call {
                (
                    proof.view_end(),
                    proof.scalar_loan(),
                    proof.callback_slot(),
                    proof.first_call().is_some(),
                )
            } else if let Some(first) = proof.first_call().filter(|first| first.call() == call) {
                (
                    first.view_end(),
                    first.scalar_loan(),
                    first.callback_slot(),
                    false,
                )
            } else {
                return Err(missing());
            };
            if view.call() != call
                || view.argument() != expression
                || view.kind() != LoanKind::Shared
                || !matches!(view.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == proof.bindings().1)
                || slot != parameter_slot
                || !self.retained_shared_scalar(caller, descriptor, view, scalar, slot, temporary)
            {
                return Err(missing());
            }
            return Ok(Some(proof.arms()));
        }
        let arms = self
            .owned
            .callback_cleanup(call)
            .and_then(|proof| (proof.points().2 == expression).then(|| proof.arms()))
            .or_else(|| {
                let proof = self.owned.conditional_alias_view(call)?;
                let view = proof.view_end()?;
                (view.call() == call && view.argument() == expression).then(|| proof.arms())
            });
        if arms.is_some() && parameter_slot != 0 {
            return Err(missing());
        }
        Ok(arms)
    }
    // Independently authenticate the actual mapped argument against the
    // retained site's Shared incoming formal or exact terminal literal.
    // Neither may be substituted for the other site's loan.
    fn retained_shared_scalar(
        &self,
        caller: &UnitFunctionInstanceKey,
        call: &UnitCallDescriptor,
        view: &UnitLoanFact,
        scalar: &UnitLoanFact,
        callback_slot: usize,
        temporary: bool,
    ) -> bool {
        let [first, second] = call.arguments() else {
            return false;
        };
        let Some(parsed) = self.parsed.get(call.expression().source_unit().index()) else {
            return false;
        };
        let Some(arguments) = call.source_arguments(parsed) else {
            return false;
        };
        let [first_operand, second_operand] = arguments.as_slice() else {
            return false;
        };
        let (operand, callback, scalar_mapping) = match callback_slot {
            0 if arguments
                .iter()
                .all(|arg| arg.named_prefix.is_none() && arg.mode_marker.is_none()) =>
            {
                (second_operand, first_operand, second)
            }
            1 => (first_operand, second_operand, first),
            _ => return false,
        };
        let Ok(node) = parsed.ast().expressions().get(operand.value) else {
            return false;
        };
        let scalar_id = UnitExpressionId::new(call.expression().source_unit(), operand.value);
        let source_ok = match scalar.target() {
            UnitLoanTarget::Temporary(id) if temporary => {
                *id == scalar_id
                    && matches!(
                        node.payload(),
                        Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
                    )
                    && self.typed.expression_type(scalar_id)
                        == Some(scalar_mapping.parameter_type())
            }
            UnitLoanTarget::Place(place) if !temporary && place.is_root() => {
                let [reference] = self
                    .names
                    .names()
                    .references_at(call.expression().source_unit(), node.span())
                else {
                    return false;
                };
                let Some(signature) = unit_callable_signature(self.typed, caller.target()) else {
                    return false;
                };
                let mut formals = signature
                    .parameters()
                    .iter()
                    .filter(|formal| formal.symbol() == Some(place.root()));
                let Some(formal) = formals.next() else {
                    return false;
                };
                matches!(node.payload(), Expression::Name)
                    && reference.target() == &UnitReferenceTarget::Symbol(place.root())
                    && formal.mode() == ParameterMode::Borrow
                    && formals.next().is_none()
                    && formal.ty() == scalar_mapping.parameter_type()
            }
            _ => false,
        };
        scalar.call() == call.expression()
            && scalar.argument()
                == UnitExpressionId::new(call.expression().source_unit(), operand.value)
            && scalar.kind() == LoanKind::Shared
            && view.argument()
                == UnitExpressionId::new(call.expression().source_unit(), callback.value)
            && first.argument_index() == 0
            && first.parameter_index() == 0
            && first.mode() == ParameterMode::Borrow
            && !first.crosses_thread()
            && second.argument_index() == 1
            && second.parameter_index() == 1
            && second.mode() == ParameterMode::Borrow
            && !second.crosses_thread()
            && self.typed.types().get(scalar_mapping.parameter_type())
                == Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            && source_ok
    }
}

//! A selected callback gets the original concrete arms, never a joined owner.
use super::*;
use lang_frontend::{
    name_resolution::UnitReferenceTarget,
    ownership_checking::{LoanKind, UnitLoanTarget, UnitRetainedConditionalAliasCleanup},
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
            let view = proof.view_end();
            if proof.points().1 != call
                || view.call() != call
                || view.argument() != expression
                || proof.callback_slot() != parameter_slot
                || !self.retained_shared_scalar(caller, descriptor, proof)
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
    // Retained callbacks use an incoming Shared Int formal, not a reborrow
    // from any Loan slot. Authenticate the actual source/mapped argument and
    // owning caller signature independently of the new retained cleanup row.
    fn retained_shared_scalar(
        &self,
        caller: &UnitFunctionInstanceKey,
        call: &UnitCallDescriptor,
        proof: &UnitRetainedConditionalAliasCleanup,
    ) -> bool {
        let scalar = proof.scalar_loan();
        let UnitLoanTarget::Place(place) = scalar.target() else {
            return false;
        };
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
        let (operand, callback, scalar_mapping) = match proof.callback_slot() {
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
        scalar.call() == call.expression()
            && scalar.argument()
                == UnitExpressionId::new(call.expression().source_unit(), operand.value)
            && scalar.kind() == LoanKind::Shared
            && place.is_root()
            && proof.view_end().argument()
                == UnitExpressionId::new(call.expression().source_unit(), callback.value)
            && matches!(node.payload(), Expression::Name)
            && reference.target() == &UnitReferenceTarget::Symbol(place.root())
            && first.argument_index() == 0
            && first.parameter_index() == 0
            && first.mode() == ParameterMode::Borrow
            && !first.crosses_thread()
            && second.argument_index() == 1
            && second.parameter_index() == 1
            && second.mode() == ParameterMode::Borrow
            && !second.crosses_thread()
            && formal.mode() == ParameterMode::Borrow
            && formals.next().is_none()
            && self.typed.types().get(formal.ty()) == Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            && formal.ty() == scalar_mapping.parameter_type()
    }
}

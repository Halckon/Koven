//! Ordinary scalar family trigger for one completed operand before a proven
//! call-prefix return. The normal Checker and Builder still own all evaluation
//! and cleanup; this only avoids demanding a never-formed callback's layout.
use lang_frontend::{
    ast::ExpressionId,
    parser::Expression,
    type_checking::{Copyability, ParameterMode, UnitCallTarget, UnitCallableTarget, UnitTypeKind},
};

use super::Checker;

impl Checker<'_, '_> {
    /// The exact supported prefix is one completed scalar, the authored
    /// scalar-valued Return, then one unreachable callable literal. No
    /// general skipping rule for arbitrary operands or callable bodies.
    pub(in crate::ssa::refine::subset) fn linear_scalar_abandoned_call_prefix(
        &self,
        expression: ExpressionId,
    ) -> Option<[ExpressionId; 2]> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let call = self.id(expression);
        let node = ast.expressions().get(expression).ok()?;
        let Expression::Call {
            callee,
            type_arguments,
            type_arguments_span,
            arguments,
        } = node.payload()
        else {
            return None;
        };
        let [prefix, exit, lambda] = arguments.as_slice() else {
            return None;
        };
        if inputs.constant_owned.is_some()
            || inputs.function_item.is_none()
            || inputs.function_owner.is_some()
            || inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || !inputs.substitutions.is_empty()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !type_arguments.is_empty()
            || type_arguments_span.is_some()
            || !matches!(
                ast.expressions().get(*callee).ok()?.payload(),
                Expression::Name
            )
            || arguments
                .iter()
                .any(|arg| arg.named_prefix.is_some() || arg.mode_marker.is_some())
        {
            return None;
        }
        let descriptor = inputs.typed.call(call)?;
        let UnitCallTarget::Declaration(target) = descriptor.target() else {
            return None;
        };
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        if descriptor.expression() != call
            || descriptor.receiver().is_some()
            || descriptor.borrow_return().is_some()
            || descriptor.aborts()
            || !descriptor.instance().type_arguments().is_empty()
            || !self.unit(self.c(descriptor.return_type()))
            || site.key().target() != UnitCallableTarget::Declaration(target)
            || site.key().is_specialized()
            || !site.delegation().is_empty()
            || site.dispatch_key().is_some()
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(false)
            || inputs.typed.expression_falls_through(call) != Some(false)
        {
            return None;
        }
        let [first, second, trailing] = descriptor.arguments() else {
            return None;
        };
        if [first, second, trailing]
            .into_iter()
            .enumerate()
            .any(|(ordinal, mapping)| {
                mapping.argument_index() != ordinal
                    || mapping.parameter_index() != ordinal
                    || mapping.mode() != ParameterMode::Borrow
                    || mapping.crosses_thread()
            })
        {
            return None;
        }

        let completed = self.id(prefix.value);
        let terminal = self.id(exit.value);
        let skipped = self.id(lambda.value);
        let prefix_ty = self.c(first.parameter_type());
        let exit_ty = self.c(second.parameter_type());
        let lambda_ty = self.c(trailing.parameter_type());
        if !self.nullable_scalar_inner(prefix_ty)
            || inputs.typed.copyability(prefix_ty) != Copyability::Copyable
            || self.expression_type(prefix.value) != Some(prefix_ty)
            || !self.nullable_scalar_inner(exit_ty)
            || inputs.typed.copyability(exit_ty) != Copyability::Copyable
            || exit_ty != inputs.return_type
            || !inputs.owned.call_argument_completed(completed)
            || inputs.typed.expression_falls_through(completed) != Some(true)
            || inputs.owned.call_argument_completed(terminal)
            || inputs.typed.expression_falls_through(terminal) != Some(false)
            || inputs.owned.call_argument_completed(skipped)
            || inputs.owned.lambda_was_entered(skipped)
            || inputs.callables.contains_key(&skipped)
        {
            return None;
        }

        let Expression::Return {
            value: Some(returned),
            ..
        } = ast.expressions().get(exit.value).ok()?.payload()
        else {
            return None;
        };
        if self.expression_type(*returned) != Some(inputs.return_type)
            || inputs.typed.expression_falls_through(self.id(*returned)) != Some(true)
            || !matches!(
                ast.expressions().get(lambda.value).ok()?.payload(),
                Expression::Lambda { .. }
            )
            || !matches!(self.kind(lambda_ty), Some(UnitTypeKind::Function {
                move_only: false, parameters, return_type,
            }) if parameters.is_empty() && self.unit(self.c(*return_type)))
        {
            return None;
        }
        // Do not recurse here. The family traversal checks these two actual
        // operands once; a failed recursive prefix cannot trigger a second
        // whole-argument traversal. Normal call admission still checks them.
        Some([prefix.value, exit.value])
    }
}

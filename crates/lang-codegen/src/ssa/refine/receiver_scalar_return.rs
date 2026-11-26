//! One imported shared receiver with one scalar operand that can return before dispatch.
use super::RefineInputs;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::UnitSymbolId,
    ownership_checking::{
        OwnershipBindingKind, UnitReceiverOwnershipFact, UnitReceiverOwnershipKind,
        UnitReceiverOwnershipTarget,
    },
    parser::{Expression, IntegerLiteralKind, LiteralKind, Statement},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ExpressionCategory, ParameterMode,
        UnitCallReceiverOrigin, UnitCallTarget, UnitCallableTarget, UnitExpressionId, UnitTypeKind,
    },
};

pub(super) struct ReceiverScalarReturn<'a> {
    pub(super) root: UnitSymbolId,
    pub(super) receiver: &'a UnitReceiverOwnershipFact,
}

impl<'a> RefineInputs<'a> {
    pub(super) fn receiver_scalar_return(
        &self,
        id: UnitExpressionId,
    ) -> Option<ReceiverScalarReturn<'a>> {
        if id.source_unit() != self.source_unit
            || self.receiver.is_some()
            || self.borrow_return.is_some()
            || self.carrier_return.is_some()
            || self.static_self.is_some()
            || !self.substitutions.is_empty()
            || self.typed.types().get(self.return_type)
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        {
            return None;
        }
        let ast = self.parsed.ast();
        let expression = |id: ExpressionId| ast.expressions().get(id).ok();
        let arm_value = |id: StatementId| match ast.statements().get(id).ok()?.payload() {
            Statement::Expression { expression } => Some(*expression),
            Statement::ControlBody { elements } => {
                let [stmt] = elements.as_slice() else {
                    return None;
                };
                let Statement::Expression { expression } =
                    ast.statements().get(*stmt).ok()?.payload()
                else {
                    return None;
                };
                Some(*expression)
            }
            _ => None,
        };
        let qualify = |expression| UnitExpressionId::new(self.source_unit, expression);
        let symbol = |id| {
            let node = expression(id)?;
            if !matches!(node.payload(), Expression::Name) {
                return None;
            }
            self.references
                .get(&(node.span().start(), node.span().end()))
                .copied()
        };
        let Expression::Call {
            callee, arguments, ..
        } = expression(id.expression())?.payload()
        else {
            return None;
        };
        let [operand] = arguments.as_slice() else {
            return None;
        };
        let Expression::Member {
            receiver: receiver_expression,
            safe: false,
            ..
        } = expression(*callee)?.payload()
        else {
            return None;
        };
        let root = symbol(*receiver_expression)?;
        let [receiver_formal, selector_formal] = self.parameters.as_slice() else {
            return None;
        };
        if root != *receiver_formal
            || self.modes.first() != Some(&ParameterMode::Borrow)
            || operand.mode_marker.is_some()
            || operand.named_prefix.is_some()
        {
            return None;
        }
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = expression(operand.value)?.payload()
        else {
            return None;
        };
        if symbol(*condition)? != *selector_formal
            || self
                .typed
                .expression_type(qualify(*condition))
                .and_then(|ty| self.typed.types().get(ty))
                != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        {
            return None;
        }
        let returned = arm_value(*then_branch)?;
        let literal = arm_value(*other)?;
        if !matches!(
            expression(returned)?.payload(),
            Expression::Return { value: None, .. }
        ) || !matches!(
            expression(literal)?.payload(),
            Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
        ) {
            return None;
        }

        let typed = self.typed.call(id)?;
        let UnitCallTarget::Symbol(member) = typed.target() else {
            return None;
        };
        let receiver = typed.receiver()?;
        let [arg] = typed.arguments() else {
            return None;
        };
        let ty = receiver.ty();
        if typed.aborts()
            || typed.result_source() != CallableResultSource::Owned
            || !typed.instance().type_arguments().is_empty()
            || self.typed.types().get(typed.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || receiver.origin()
                != UnitCallReceiverOrigin::Expression(qualify(*receiver_expression))
            || receiver.mode() != ParameterMode::Borrow
            || receiver.category() != ExpressionCategory::Place
            || !matches!(self.typed.types().get(ty), Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty())
            || self.typed.copyability(ty) != Copyability::MoveOnly
            || self.typed.is_resource_type(ty) != Some(false)
            || arg.argument_index() != 0
            || arg.parameter_index() != 0
            || arg.crosses_thread()
            || arg.mode() == ParameterMode::Inout
            || self.typed.types().get(arg.parameter_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            || self.typed.expression_type(qualify(literal)) != Some(arg.parameter_type())
        {
            return None;
        }
        let site = self.source_plan.call_site(self.source_token, id)?;
        let dispatch = site.dispatch_key()?;
        if !site.delegation().is_empty()
            || dispatch.target() != UnitCallableTarget::Symbol(member)
            || !self.function_ids.contains_key(dispatch)
        {
            return None;
        }
        let index = self.single_receiver_facts?;
        let fact = index.scalar_return_receiver(self.owned, id, qualify(returned))?;
        let UnitReceiverOwnershipTarget::Place(place) = fact.target() else {
            return None;
        };
        (place.is_root()
            && place.root() == root
            && fact.source() == receiver.origin()
            && fact.receiver_type() == ty
            && fact.kind() == UnitReceiverOwnershipKind::SharedLoan
            && !fact.is_receiver_reservation()
            && fact.activation_point().is_none()
            && index
                .binding(self.owned, root)
                .is_some_and(|binding| binding.kind() == OwnershipBindingKind::Shared))
        .then_some(ReceiverScalarReturn {
            root,
            receiver: fact,
        })
    }
}

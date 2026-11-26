//! A normal direct member call may consume a result borrowed from a different owner.
use super::super::{ActiveLoanOwner, ActiveLoanTarget, Checker, State};
use crate::{
    ast::ExpressionId,
    name_resolution::SymbolKind,
    ownership_checking::{
        LoanKind, OwnershipBindingKind, UnitReceiverOwnershipFact, UnitReceiverOwnershipKind,
        UnitReceiverOwnershipTarget,
    },
    parser::{CallArgument, Expression},
    type_checking::{
        BuiltinType, Copyability, IntrinsicTypeConstructor, ParameterMode, UnitCallReceiverOrigin,
        UnitCallTarget, UnitExpressionId, UnitTypeKind,
    },
};
use std::collections::BTreeMap;

pub(in super::super) type Receivers =
    BTreeMap<(UnitExpressionId, UnitExpressionId), Option<UnitReceiverOwnershipFact>>;

impl Checker<'_> {
    pub(in super::super) fn normal_member_receiver(
        &self,
        call: ExpressionId,
        arguments: &[CallArgument],
        start: usize,
        state: &State,
    ) -> Option<UnitReceiverOwnershipFact> {
        let argument = arguments.first()?;
        let member_return = arguments.len() == 2
            && self
                .imported_member_return_candidate(call, argument.value)
                .is_some();
        if arguments.len() != 1 && !member_return {
            return None;
        }
        let [fact] = self.receiver_facts.get(start..)? else {
            return None;
        };
        let source_call = self.borrow_result_call(argument.value)?;
        if source_call != argument.value
            || argument.mode_marker.is_some()
            || argument.named_prefix.is_some()
        {
            return None;
        }
        let id = self.unit_expression(call);
        let typed = self.typed.call(id)?;
        let receiver = typed.receiver()?;
        let UnitCallTarget::Symbol(_) = typed.target() else {
            return None;
        };
        let formal = typed.arguments().first()?;
        if typed.arguments().len() != arguments.len() {
            return None;
        }
        let UnitCallReceiverOrigin::Expression(receiver_operand) = fact.source() else {
            return None;
        };
        let UnitReceiverOwnershipTarget::Place(place) = fact.target() else {
            return None;
        };
        let ast = self.parsed.ast();
        let Expression::Call {
            callee,
            type_arguments,
            ..
        } = ast.expressions().get(call).ok()?.payload()
        else {
            return None;
        };
        let Expression::Member {
            receiver: explicit,
            safe: false,
            ..
        } = ast.expressions().get(*callee).ok()?.payload()
        else {
            return None;
        };
        if !type_arguments.is_empty()
            || receiver_operand != self.unit_expression(*explicit)
            || !matches!(
                ast.expressions().get(*explicit).ok()?.payload(),
                Expression::Name
            )
            || fact.call() != id
            || fact.source() != receiver.origin()
            || fact.receiver_type() != receiver.ty()
            || fact.kind() != UnitReceiverOwnershipKind::SharedLoan
            || fact.is_receiver_reservation()
            || fact.activation_point().is_some()
            || receiver.mode() != ParameterMode::Borrow
            || !matches!(self.typed.types().get(receiver.ty()),
                Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty())
            || self.typed.is_resource_type(receiver.ty()) != Some(false)
            || self.typed.copyability(receiver.ty()) != Copyability::MoveOnly
            || !place.is_root()
            || self.symbol_kind(place.root()) != Some(SymbolKind::ValueParameter)
            || !self
                .bindings
                .get(&place.root())
                .is_some_and(|row| row.kind() == OwnershipBindingKind::Shared)
            || formal.mode() != ParameterMode::Borrow
            || formal.argument_index() != 0
            || formal.parameter_index() != 0
            || formal.crosses_thread()
            || !typed.instance().type_arguments().is_empty()
            || typed.aborts()
            || self.typed.types().get(typed.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || self
                .typed
                .expression_type(self.unit_expression(argument.value))
                != Some(formal.parameter_type())
        {
            return None;
        }

        let UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::List,
            arguments: element,
        } = self.typed.types().get(formal.parameter_type())?
        else {
            return None;
        };
        let [element] = element.as_slice() else {
            return None;
        };
        if self.typed.types().get(*element) != Some(&UnitTypeKind::Builtin(BuiltinType::Int)) {
            return None;
        }
        let source = self.borrowed_call_source(source_call)?;
        if !matches!(
            ast.expressions().get(source).ok()?.payload(),
            Expression::Name
        ) {
            return None;
        }
        let source = self.place(source).ok()??;
        if !source.is_root()
            || source.root() == place.root()
            || self.symbol_kind(source.root()) != Some(SymbolKind::Variable)
            || state.moved.contains_key(&source.root())
            || state.borrow_bindings.contains_key(&source.root())
            || !self.borrow_call_shape_allows(call, argument.value)
        {
            return None;
        }
        if !member_return {
            let formal = self
                .borrow_call_admission
                .get()?
                .normal_member_formal(call)?;
            if self.marker_symbol(formal).copied() != Some(place.root()) {
                return None;
            }
        }
        let mut loans = state
            .loans
            .iter()
            .filter(|loan| loan.owner == ActiveLoanOwner::Call(id));
        let active = loans.next()?;
        (loans.next().is_none()
            && active.kind == LoanKind::Shared
            && !active.reserved
            && active.origin == fact.begin_span()
            && matches!(&active.target, ActiveLoanTarget::Place(root) if root == place))
        .then_some(fact.clone())
    }
}

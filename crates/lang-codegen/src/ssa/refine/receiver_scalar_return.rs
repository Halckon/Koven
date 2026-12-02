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
    pub(super) entry_scalar: Option<EntryScalarArgument>,
    pub(super) computed_scalar: Option<UnitExpressionId>,
    pub(super) receiver: &'a UnitReceiverOwnershipFact,
}

#[derive(Clone, Copy)]
pub(super) struct EntryScalarArgument {
    pub(super) symbol: UnitSymbolId,
    pub(super) control: UnitExpressionId,
    pub(super) exit: UnitExpressionId,
    pub(super) leaf: UnitExpressionId,
}

impl<'a> RefineInputs<'a> {
    pub(super) fn requires_exact_member_entry_scalar(&self, call: UnitExpressionId) -> bool {
        self.single_receiver_facts
            .is_some_and(|index| index.has_entry_scalar_call(self.owned, call))
    }

    /// Ordinary backend authority from the actual single normal transaction.
    pub(super) fn receiver_normal_member_borrow(
        &self,
        id: UnitExpressionId,
    ) -> Option<ReceiverScalarReturn<'a>> {
        use lang_frontend::ownership_checking::{LoanKind, UnitDropPoint, UnitLoanTarget};
        if id.source_unit() != self.source_unit
            || self.receiver.is_some()
            || self.borrow_return.is_some()
            || self.carrier_return.is_some()
            || self.static_self.is_some()
            || !self.substitutions.is_empty()
        {
            return None;
        }
        let ast = self.parsed.ast();
        let Expression::Call {
            callee, arguments, ..
        } = ast.expressions().get(id.expression()).ok()?.payload()
        else {
            return None;
        };
        let (argument, second) = match arguments.as_slice() {
            [first] => (first, None),
            [first, second] => (first, Some(second)),
            _ => return None,
        };
        let Expression::Member {
            receiver: receiver_expression,
            safe: false,
            ..
        } = ast.expressions().get(*callee).ok()?.payload()
        else {
            return None;
        };
        let root_node = ast.expressions().get(*receiver_expression).ok()?;
        if !matches!(root_node.payload(), Expression::Name)
            || argument.mode_marker.is_some()
            || argument.named_prefix.is_some()
        {
            return None;
        }
        let root = *self
            .references
            .get(&(root_node.span().start(), root_node.span().end()))?;
        let formal = self.parameters.first()?;
        if root != *formal || self.modes.first() != Some(&ParameterMode::Borrow) {
            return None;
        }
        if second.is_none() && self.parameters.len() != 1 {
            return None;
        }
        let operand = UnitExpressionId::new(self.source_unit, argument.value);
        let facts = self.owned.borrow_results().call_uses();
        let use_fact = self
            .drop_index?
            .synchronous_borrow_use(facts, (id, operand))?;
        let source = use_fact.source_loan();
        let index = self.single_receiver_facts?;
        let transaction = index.normal_member_transport(self.owned, id)?;
        let member = transaction.member_receiver()?;
        if second.is_none() && transaction.member_scalar().is_some() {
            return None;
        }
        let [child, upstream] = transaction.ended_loans();
        let UnitLoanTarget::Place(list) = use_fact.origin() else {
            return None;
        };
        let UnitReceiverOwnershipTarget::Place(receiver_place) = member.target() else {
            return None;
        };
        let typed = self.typed.call(id)?;
        let receiver = typed.receiver()?;
        let UnitCallTarget::Symbol(target) = typed.target() else {
            return None;
        };
        let map = typed.arguments().first()?;
        if typed.arguments().len() != arguments.len() {
            return None;
        }
        let mut entry_scalar = None;
        let mut computed_scalar = None;
        if let Some(second) = second {
            use lang_frontend::ownership_checking::UnitDropTarget;
            let entry = match transaction.member_scalar().map(|scalar| scalar.target()) {
                Some(UnitLoanTarget::Place(place)) if place.is_root() => Some(place.root()),
                Some(UnitLoanTarget::Place(_)) => return None,
                _ => None,
            };
            if (match entry {
                Some(symbol) => {
                    self.parameters.len() != 3
                        || self.parameters.get(2) != Some(&symbol)
                        || self.modes.get(2) != Some(&ParameterMode::Borrow)
                        || symbol == list.root()
                        || symbol == root
                }
                None => self.parameters.len() != 2,
            }) || second.mode_marker.is_some()
                || second.named_prefix.is_some()
                || self.typed.types().get(self.return_type)
                    != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            {
                return None;
            }
            let second_map = typed.arguments().get(1)?;
            if !matches!(
                second_map.mode(),
                ParameterMode::Value | ParameterMode::Borrow
            ) || second_map.argument_index() != 1
                || second_map.parameter_index() != 1
                || second_map.crosses_thread()
                || self.typed.types().get(second_map.parameter_type())
                    != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            {
                return None;
            }
            let [early] = self.owned.return_borrow_retirements_at(source.call()) else {
                return None;
            };
            let control = UnitExpressionId::new(self.source_unit, second.value);
            match (entry, second_map.mode(), transaction.member_scalar()) {
                (None, ParameterMode::Value, None) => {}
                (None, ParameterMode::Borrow, Some(scalar))
                    if scalar.call() == id
                        && scalar.argument() == control
                        && scalar.kind() == LoanKind::Shared
                        && scalar.target() == &UnitLoanTarget::Temporary(control)
                        && self.typed.expression_category(control)
                            == Some(ExpressionCategory::Temporary) => {}
                (Some(symbol), ParameterMode::Borrow, Some(scalar))
                    if scalar.call() == id
                        && scalar.argument() == control
                        && scalar.kind() == LoanKind::Shared
                        && matches!(scalar.target(), UnitLoanTarget::Place(place)
                            if place.is_root() && place.root() == symbol) => {}
                _ => return None,
            }
            if early.control() != control
                || early.member_receiver() != Some(member)
                || early.ended_loans() != transaction.ended_loans()
                || early.normal_tail().is_some()
                || early.exit().source_unit() != self.source_unit
                || early.owner_drop().point() != UnitDropPoint::ControlTransfer(early.exit())
                || early.owner_drop().target() != UnitDropTarget::Named(list.root())
            {
                return None;
            }
            let Expression::If {
                condition,
                then_branch,
                else_branch: Some(otherwise),
                ..
            } = ast.expressions().get(second.value).ok()?.payload()
            else {
                return None;
            };
            let condition_id = UnitExpressionId::new(self.source_unit, *condition);
            if let Some(authenticated) = early.member_guard() {
                if authenticated != condition_id
                    || entry.is_some()
                    || second_map.mode() != ParameterMode::Value
                {
                    return None;
                }
            } else {
                let selector = ast.expressions().get(*condition).ok()?;
                if !matches!(selector.payload(), Expression::Name)
                    || self
                        .references
                        .get(&(selector.span().start(), selector.span().end()))
                        != self.parameters.get(1)
                {
                    return None;
                }
            }
            if self
                .typed
                .expression_type(condition_id)
                .and_then(|ty| self.typed.types().get(ty))
                != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
            {
                return None;
            }
            let Statement::ControlBody { elements } =
                ast.statements().get(*then_branch).ok()?.payload()
            else {
                return None;
            };
            let [statement] = elements.as_slice() else {
                return None;
            };
            let Statement::Expression { expression: exit } =
                ast.statements().get(*statement).ok()?.payload()
            else {
                return None;
            };
            let Statement::Expression {
                expression: literal,
            } = ast.statements().get(*otherwise).ok()?.payload()
            else {
                return None;
            };
            let leaf = ast.expressions().get(*literal).ok()?;
            let leaf_id = UnitExpressionId::new(self.source_unit, *literal);
            let valid_value = match entry {
                Some(symbol) => {
                    matches!(leaf.payload(), Expression::Name)
                        && self
                            .references
                            .get(&(leaf.span().start(), leaf.span().end()))
                            == Some(&symbol)
                        && self.typed.expression_type(leaf_id) == Some(second_map.parameter_type())
                        && self.typed.expression_category(leaf_id)
                            == Some(ExpressionCategory::Place)
                }
                None => {
                    if second_map.mode() == ParameterMode::Borrow
                        && self.typed.is_checked_int_literal_addition(
                            self.source_unit,
                            self.parsed,
                            *literal,
                        )
                    {
                        computed_scalar = Some(leaf_id);
                        true
                    } else {
                        matches!(
                            leaf.payload(),
                            Expression::Literal(LiteralKind::Integer(
                                IntegerLiteralKind::Unsuffixed
                            ))
                        )
                    }
                }
            };
            if *exit != early.exit().expression()
                || !matches!(
                    ast.expressions().get(*exit).ok()?.payload(),
                    Expression::Return { value: None, .. }
                )
                || !valid_value
            {
                return None;
            }
            entry_scalar = entry.map(|symbol| EntryScalarArgument {
                symbol,
                control,
                exit: early.exit(),
                leaf: leaf_id,
            });
        }
        let site = self.source_plan.call_site(self.source_token, id)?;
        let dispatch = site.dispatch_key()?;
        let origin = UnitCallReceiverOrigin::Expression(UnitExpressionId::new(
            self.source_unit,
            *receiver_expression,
        ));
        (transaction.point() == UnitDropPoint::CallReturn(id)
            && use_fact.end_point() == transaction.point()
            && child.call() == id
            && child.argument() == operand
            && child.kind() == LoanKind::Shared
            && upstream.call() == source.call()
            && upstream.argument() == source.argument()
            && upstream.kind() == LoanKind::Shared
            && upstream.call() == use_fact.expression()
            && child.target() == use_fact.origin()
            && upstream.target() == use_fact.origin()
            && list.is_root()
            && list.root() != root
            && receiver_place.is_root()
            && receiver_place.root() == root
            && member.call() == id
            && member.source() == origin
            && receiver.origin() == origin
            && receiver.mode() == ParameterMode::Borrow
            && member.receiver_type() == receiver.ty()
            && receiver.category() == ExpressionCategory::Place
            && member.kind() == UnitReceiverOwnershipKind::SharedLoan
            && member.activation_point().is_none()
            && !member.is_receiver_reservation()
            && !typed.aborts()
            && typed.result_source() == CallableResultSource::Owned
            && typed.instance().type_arguments().is_empty()
            && self.typed.types().get(typed.return_type())
                == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            && map.mode() == ParameterMode::Borrow
            && map.argument_index() == 0
            && map.parameter_index() == 0
            && !map.crosses_thread()
            && site.delegation().is_empty()
            && dispatch.target() == UnitCallableTarget::Symbol(target)
            && self.function_ids.contains_key(dispatch))
        .then_some(ReceiverScalarReturn {
            root,
            receiver: member,
            entry_scalar,
            computed_scalar,
        })
    }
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
            entry_scalar: None,
            computed_scalar: None,
        })
    }
}

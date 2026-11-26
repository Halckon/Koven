//! Exact two-argument direct member: one List handoff, then one bounded Return.
use super::super::{ActiveLoanOwner, ActiveLoanTarget, Checker, State};
use crate::{
    ast::{ExpressionId, StatementId},
    ownership_checking::{
        LoanKind, UnitLoanTarget, UnitReceiverOwnershipFact, UnitReceiverOwnershipTarget,
    },
    parser::{Expression, IntegerLiteralKind, Item, LiteralKind, Statement, VariableKind},
    type_checking::{
        BorrowReturnOrigin, BuiltinType, CallableResultSource, ContainerConstructionKind,
        ParameterMode, SequentialContainerKind, UnitCallReceiverOrigin, UnitCallTarget,
        UnitTypeKind,
    },
};

impl Checker<'_> {
    pub(in super::super) fn imported_member_return_candidate(
        &self,
        outer: ExpressionId,
        first: ExpressionId,
    ) -> Option<(ExpressionId, ExpressionId, Option<ExpressionId>)> {
        let ast = self.parsed.ast();
        let expr = |id| ast.expressions().get(id).ok();
        let stmt = |id: StatementId| ast.statements().get(id).ok();
        let id = |expr| self.unit_expression(expr);
        let typed = self.typed.call(id(outer))?;
        let receiver = typed.receiver()?;
        let scope = self
            .borrow_call_admission
            .get_or_init(|| {
                super::super::borrow_call_admission::AdmissionIndex::new(
                    self.parsed,
                    |expression| self.is_nothing_expression(id(expression)),
                )
            })
            .direct_member_return(outer)?;
        let bare_name = |expression| {
            let node = expr(expression)?;
            if !matches!(node.payload(), Expression::Name) {
                return None;
            }
            self.reference_symbol(node.span())
        };
        let [first_map, second_map] = typed.arguments() else {
            return None;
        };
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = expr(outer)?.payload()
        else {
            return None;
        };
        let Expression::Member {
            receiver: explicit,
            safe: false,
            ..
        } = expr(*callee)?.payload()
        else {
            return None;
        };
        let [argument, second] = arguments.as_slice() else {
            return None;
        };
        let reader = bare_name(*explicit)?;
        if !matches!(typed.target(), UnitCallTarget::Symbol(_))
            || typed.aborts()
            || typed.result_source() != CallableResultSource::Owned
            || self.typed.types().get(typed.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || receiver.mode() != ParameterMode::Borrow
            || receiver.origin() != UnitCallReceiverOrigin::Expression(id(*explicit))
            || self.marker_symbol(scope.receiver).copied() != Some(reader)
            || argument.value != first
            || !type_arguments.is_empty()
            || !typed.instance().type_arguments().is_empty()
            || arguments
                .iter()
                .any(|arg| arg.mode_marker.is_some() || arg.named_prefix.is_some())
            || first_map.mode() != ParameterMode::Borrow
            || first_map.argument_index() != 0
            || first_map.parameter_index() != 0
            || first_map.crosses_thread()
            || !matches!(
                second_map.mode(),
                ParameterMode::Value | ParameterMode::Borrow
            )
            || (second_map.mode() == ParameterMode::Borrow
                && self.typed.expression_category(id(second.value))
                    != Some(crate::type_checking::ExpressionCategory::Temporary))
            || second_map.argument_index() != 1
            || second_map.parameter_index() != 1
            || second_map.crosses_thread()
            || self.typed.types().get(second_map.parameter_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        {
            return None;
        }

        let inner = self.typed.call(id(first))?;
        let [map] = inner.arguments() else {
            return None;
        };
        let Expression::Call {
            callee: producer,
            arguments,
            type_arguments,
            ..
        } = expr(first)?.payload()
        else {
            return None;
        };
        let [source] = arguments.as_slice() else {
            return None;
        };
        let owner = bare_name(source.value)?;
        let Item::Variable {
            kind: VariableKind::Val,
            name,
            initializer,
            ..
        } = ast.items().get(scope.owner).ok()?.payload()
        else {
            return None;
        };
        let formed = self.typed.container_construction(id(*initializer))?;
        if owner == reader
            || self.marker_symbol(*name).copied() != Some(owner)
            || formed.kind() != ContainerConstructionKind::ListForm
            || formed.container() != SequentialContainerKind::List
            || formed.container_type() != first_map.parameter_type()
            || self.typed.types().get(formed.element_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            || !matches!(expr(*producer)?.payload(), Expression::Name)
            || !type_arguments.is_empty()
            || source.mode_marker.is_some()
            || source.named_prefix.is_some()
            || !matches!(inner.target(), UnitCallTarget::Declaration(_))
            || inner.receiver().is_some()
            || inner.aborts()
            || !inner.instance().type_arguments().is_empty()
            || inner.borrow_return()?.origin() != BorrowReturnOrigin::Parameter(0)
            || map.mode() != ParameterMode::Borrow
            || map.argument_index() != 0
            || map.parameter_index() != 0
            || map.crosses_thread()
            || map.parameter_type() != first_map.parameter_type()
        {
            return None;
        }

        let tail = self.typed.call(id(scope.tail))?;
        let [move_map] = tail.arguments() else {
            return None;
        };
        let Expression::Call { arguments, .. } = expr(scope.tail)?.payload() else {
            return None;
        };
        let [moved] = arguments.as_slice() else {
            return None;
        };
        if bare_name(moved.value)? != owner
            || tail.receiver().is_some()
            || tail.aborts()
            || !matches!(tail.target(), UnitCallTarget::Declaration(_))
            || tail.result_source() != CallableResultSource::Owned
            || self.typed.types().get(tail.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || move_map.mode() != ParameterMode::Value
            || move_map.crosses_thread()
            || move_map.parameter_type() != formed.container_type()
        {
            return None;
        }

        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(otherwise),
            ..
        } = expr(second.value)?.payload()
        else {
            return None;
        };
        if self.marker_symbol(scope.selector).copied() != Some(bare_name(*condition)?)
            || self
                .typed
                .expression_type(id(*condition))
                .and_then(|ty| self.typed.types().get(ty))
                != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        {
            return None;
        }
        let Statement::ControlBody { elements } = stmt(*then_branch)?.payload() else {
            return None;
        };
        let [statement] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression {
            expression: returned,
        } = stmt(*statement)?.payload()
        else {
            return None;
        };
        let Statement::Expression { expression: normal } = stmt(*otherwise)?.payload() else {
            return None;
        };
        (matches!(
            expr(*returned)?.payload(),
            Expression::Return { value: None, .. }
        ) && matches!(
            expr(*normal)?.payload(),
            Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
        ) && self.typed.expression_type(id(*normal)) == Some(second_map.parameter_type()))
        .then_some((second.value, *returned, None))
    }

    /// Check the actual receiver, transferred List source, and consumer child
    /// still live immediately before control leaves the argument prefix.
    pub(in super::super) fn accepts_imported_member_prefix(
        &self,
        call: ExpressionId,
        operand: ExpressionId,
        receiver: &UnitReceiverOwnershipFact,
        start: usize,
        state: &State,
    ) -> bool {
        let call = self.unit_expression(call);
        let operand = self.unit_expression(operand);
        let Some(source_operand) = self.borrowed_call_source(operand.expression()) else {
            return false;
        };
        let source_operand = self.unit_expression(source_operand);
        let Some(loans) = self.loans.get(start..) else {
            return false;
        };
        let mut pair = loans.iter().filter(|loan| {
            (loan.call(), loan.argument()) == (call, operand)
                || (loan.call(), loan.argument()) == (operand, source_operand)
        });
        let (Some(source), Some(child), None) = (pair.next(), pair.next(), pair.next()) else {
            return false;
        };
        let UnitLoanTarget::Place(list) = source.target() else {
            return false;
        };
        let UnitReceiverOwnershipTarget::Place(reader) = receiver.target() else {
            return false;
        };
        if receiver.call() != call
            || !reader.is_root()
            || !list.is_root()
            || list.root() == reader.root()
            || source.kind() != LoanKind::Shared
            || child.kind() != LoanKind::Shared
            || (source.call(), source.argument()) != (operand, source_operand)
            || (child.call(), child.argument()) != (call, operand)
            || child.target() != source.target()
            || child.begin_span() == source.begin_span()
        {
            return false;
        }
        let actual = |target, span| {
            state
                .loans
                .iter()
                .filter(|loan| {
                    loan.owner == ActiveLoanOwner::Call(call)
                        && loan.kind == LoanKind::Shared
                        && !loan.reserved
                        && loan.origin == span
                        && matches!(&loan.target, ActiveLoanTarget::Place(place) if place == target)
                })
                .count()
                == 1
        };
        state
            .loans
            .iter()
            .filter(|loan| loan.owner == ActiveLoanOwner::Call(call))
            .count()
            == 3
            && actual(reader, receiver.begin_span())
            && actual(list, source.begin_span())
            && actual(list, child.begin_span())
    }
}

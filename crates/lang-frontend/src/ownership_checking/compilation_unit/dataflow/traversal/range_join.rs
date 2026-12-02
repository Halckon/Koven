//! Closed continuing arms for the ordinary Unit last-use walker only.
use super::super::{
    ActiveLoan, ActiveLoanOwner, ActiveLoanTarget, LoanKind, Span, UnitSymbolId,
    UnitValueDeliveryFact,
};
use super::*;
use crate::ownership_checking::UnitValueDeliveryKind;
use crate::{
    parser::{NameMarker, VariableKind},
    type_checking::{
        BorrowReturnOrigin, BuiltinType, CallableResultSource, ParameterMode, UnitCallTarget,
        UnitTypeKind,
    },
};

use crate::ownership_checking::{
    NamedRangeLoopTransfer, borrow_result::ClosedRangeJoinTerminalMove,
};

type ClosedRangeControl = (
    StatementId,
    ExpressionId,
    StatementId,
    UnitSymbolId,
    UnitSymbolId,
    ExpressionId,
    ExpressionId,
    ExpressionId,
);
type TerminalMove = (
    ExpressionId,
    ClosedRangeJoinTerminalMove<crate::type_checking::UnitExpressionId, UnitSymbolId>,
);

impl Checker<'_> {
    pub(super) fn verified_closed_range_binding(
        &self,
        first_binding: usize,
        binding: UnitSymbolId,
        root: UnitSymbolId,
    ) -> bool {
        use crate::ownership_checking::{BorrowBindingStorage, UnitLoanTarget};
        self.borrow_results
            .bindings
            .get(first_binding..)
            .is_some_and(|local| {
                let mut matching = local.iter().filter(|fact| fact.binding() == binding);
                matching.next().is_some_and(|fact| {
                    fact.storage() == BorrowBindingStorage::NewRangeDescriptor
                        && fact.source_loan().is_some()
                        && matches!(fact.origin(), UnitLoanTarget::Place(place)
                        if place.is_root() && place.root() == root)
                }) && matching.next().is_none()
            })
    }

    pub(super) fn verified_closed_range_loop(
        &self,
        statement: StatementId,
        source: ExpressionId,
        binding: UnitSymbolId,
        root: UnitSymbolId,
        checked: &Flows,
    ) -> bool {
        let loop_id = crate::type_checking::UnitStatementId::new(self.source_unit, statement);
        let Some(plan) = self.iterations.get(&loop_id) else {
            return false;
        };
        let Some(state) = checked.next.as_ref() else {
            return false;
        };
        plan.descriptor().source() == self.unit_expression(source)
            && matches!(plan.source(), Some(crate::ownership_checking::UnitLoanTarget::Place(place))
                if place.is_root() && place.root() == binding)
            && state.borrow_bindings.contains_key(&binding)
            && state.loans.iter().any(|loan| {
                loan.owner == ActiveLoanOwner::BorrowBinding(binding)
                    && matches!(&loan.target, ActiveLoanTarget::Place(place)
                        if place.is_root() && place.root() == root)
            })
            && !state.loans.iter().any(|loan| {
                matches!(loan.owner,
                ActiveLoanOwner::IterationSource(id) | ActiveLoanOwner::IterationElement(id)
                    if id == loop_id)
            })
    }

    pub(super) fn closed_range_join(
        &self,
        elements: &[StatementId],
    ) -> Option<(ClosedRangeControl, Option<TerminalMove>)> {
        self.closed_range_control(elements, false)
    }

    pub(super) fn closed_range_for_reuse(
        &self,
        elements: &[StatementId],
    ) -> Option<ClosedRangeControl> {
        self.closed_range_control(elements, true)
            .map(|(control, _)| control)
    }

    fn closed_range_control(
        &self,
        elements: &[StatementId],
        for_reuse: bool,
    ) -> Option<(ClosedRangeControl, Option<TerminalMove>)> {
        let ast = self.parsed.ast();
        let expr = |statement| match ast.statements().get(statement).ok()?.payload() {
            Statement::Expression { expression } => Some(*expression),
            _ => None,
        };
        let declaration = |statement| match ast.statements().get(statement).ok()?.payload() {
            Statement::LocalVariable { declaration } => ast.items().get(*declaration).ok(),
            _ => None,
        };
        let borrow_declaration = |id| {
            declaration(id).is_some_and(|item| {
                matches!(
                    item.payload(),
                    Item::Variable {
                        kind: VariableKind::BorrowVal(_),
                        ..
                    }
                )
            })
        };
        let (binding, choice, observe, consume, suffix) = match elements {
            [.., binding, choice, observe, consume] if borrow_declaration(*binding) => {
                (binding, choice, observe, consume, None)
            }
            [.., binding, choice, observe, consume, suffix]
                if !for_reuse && borrow_declaration(*binding) =>
            {
                (binding, choice, observe, consume, Some(*suffix))
            }
            _ => return None,
        };
        let Item::Variable {
            kind: VariableKind::BorrowVal(_),
            name: NameMarker::Present(marker),
            initializer,
            ..
        } = declaration(*binding)?.payload()
        else {
            return None;
        };
        let borrow_declarations = elements
            .iter()
            .filter_map(|id| declaration(*id))
            .filter(|item| {
                matches!(
                    item.payload(),
                    Item::Variable {
                        kind: VariableKind::BorrowVal(_),
                        ..
                    }
                )
            })
            .count();
        if borrow_declarations != 1 {
            return None;
        }
        let named = *self.marker_symbol(NameMarker::Present(*marker))?;
        let builtin =
            |ty, expected| self.typed.types().get(ty) == Some(&UnitTypeKind::Builtin(expected));
        let ordinary_call = |id| {
            self.typed.call(self.unit_expression(id)).filter(|call| {
                !call.aborts()
                    && call.receiver().is_none()
                    && matches!(call.target(), UnitCallTarget::Declaration(_))
            })
        };
        let producer = ordinary_call(*initializer)?;
        let CallableResultSource::Carrier(contract) = producer.result_source() else {
            return None;
        };
        let Expression::Call { arguments, .. } =
            ast.expressions().get(*initializer).ok()?.payload()
        else {
            return None;
        };
        let [source, ..] = arguments.as_slice() else {
            return None;
        };
        let source_node = ast.expressions().get(source.value).ok()?;
        let root = self.reference_symbol(source_node.span())?;
        if contract.origin() != BorrowReturnOrigin::Parameter(0)
            || contract.from_span().is_none()
            || !matches!(source_node.payload(), Expression::Name)
            || !matches!(producer.arguments().first(), Some(map) if map.mode() == ParameterMode::Borrow
                && map.argument_index() == 0 && map.parameter_index() == 0 && !map.crosses_thread())
        {
            return None;
        }
        let single_arg = |id, mode| {
            let call = ordinary_call(id)?;
            let [map] = call.arguments() else {
                return None;
            };
            let Expression::Call { arguments, .. } = ast.expressions().get(id).ok()?.payload()
            else {
                return None;
            };
            let [arg] = arguments.as_slice() else {
                return None;
            };
            (builtin(call.return_type(), BuiltinType::Unit)
                && call.result_source() == CallableResultSource::Owned
                && map.mode() == mode
                && map.parameter_index() == 0
                && map.argument_index() == 0
                && !map.crosses_thread()
                && arg.mode_marker.is_none()
                && arg.named_prefix.is_none())
            .then_some((arg.value, map.parameter_type()))
        };
        let (read, _) = single_arg(expr(*observe)?, ParameterMode::Borrow)?;
        let read_node = ast.expressions().get(read).ok()?;
        if !matches!(read_node.payload(), Expression::Name)
            || self.reference_symbol(read_node.span()) != Some(named)
        {
            return None;
        }
        let consume = expr(*consume)?;
        let (moved, _) = single_arg(consume, ParameterMode::Value)?;
        let moved_node = ast.expressions().get(moved).ok()?;
        if self.reference_symbol(moved_node.span()) != Some(root)
            || !matches!(moved_node.payload(), Expression::Name)
        {
            return None;
        }
        if for_reuse {
            use crate::parser::{IntegerLiteralKind, LiteralKind};
            let [_, count] = arguments.as_slice() else {
                return None;
            };
            if !matches!(
                ast.expressions().get(count.value).ok()?.payload(),
                Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
            ) {
                return None;
            }
            let [owner, _, _, _, _] = elements else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name,
                initializer: owner_init,
                ..
            } = declaration(*owner)?.payload()
            else {
                return None;
            };
            if self.marker_symbol(*name).copied() != Some(root)
                || self
                    .typed
                    .container_construction(self.unit_expression(*owner_init))
                    .is_none()
            {
                return None;
            }
            let Statement::For { source, body, .. } = ast.statements().get(*choice).ok()?.payload()
            else {
                return None;
            };
            let source_node = ast.expressions().get(*source).ok()?;
            if !matches!(source_node.payload(), Expression::Name)
                || self.reference_symbol(source_node.span()) != Some(named)
            {
                return None;
            }
            let statement = crate::type_checking::UnitStatementId::new(self.source_unit, *choice);
            let typed = self.typed.sequential_iteration(statement)?;
            let crate::type_checking::UnitSequentialIterationBinding::Name(item) = typed.binding()
            else {
                return None;
            };
            if typed.source() != self.unit_expression(*source)
                || typed.provider() != crate::type_checking::IterationProvider::RangeView
                || !builtin(typed.element_type(), BuiltinType::Int)
            {
                return None;
            }
            let body_control = self.closed_range_for_body(*body, *item)?;
            return Some((
                (
                    *choice,
                    *source,
                    *observe,
                    named,
                    root,
                    body_control,
                    consume,
                    moved,
                ),
                None,
            ));
        }
        let control = expr(*choice)?;
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = ast.expressions().get(control).ok()?.payload()
        else {
            return None;
        };
        let condition_node = ast.expressions().get(*condition).ok()?;
        if !matches!(condition_node.payload(), Expression::Name)
            || !builtin(
                self.typed
                    .expression_type(self.unit_expression(*condition))?,
                BuiltinType::Boolean,
            )
        {
            return None;
        }
        let replacement = self.range_join_replacement(control, named, root);
        if let Some(suffix) = suffix {
            let replacement = replacement.as_ref()?;
            let (operand, ty) = single_arg(expr(suffix)?, ParameterMode::Value)?;
            let operand = ast.expressions().get(operand).ok()?;
            if !matches!(operand.payload(), Expression::Name)
                || self.reference_symbol(operand.span()) != Some(replacement.other)
                || ty != replacement.other_type
            {
                return None;
            }
        }
        let independent = (!for_reuse && suffix.is_none() && replacement.is_none())
            .then(|| self.range_join_independent(control, named, root))
            .flatten();
        let mut terminal_move = None;
        let mut has_return = false;
        // Verify the continuing opposite arm before a terminal-owner candidate
        // can open the lazy index. This is matching order, not evaluation order.
        for (index, arm) in [(1, other), (0, then_branch)] {
            if replacement
                .as_ref()
                .is_some_and(|replacement| replacement.moves[index].is_some())
            {
                continue;
            }
            let Statement::ControlBody { elements: arm } =
                ast.statements().get(*arm).ok()?.payload()
            else {
                return None;
            };
            let only = match arm.as_slice() {
                [only] => only,
                [_, _] if index == 0 && !has_return && replacement.is_none() => {
                    terminal_move =
                        Some(self.closed_range_join_terminal_move(elements, control, named, root)?);
                    continue;
                }
                _ => return None,
            };
            let arm_expression = expr(*only)?;
            if matches!(
                ast.expressions().get(arm_expression).ok()?.payload(),
                Expression::Return { value: None, .. }
            ) {
                if replacement.is_some() || std::mem::replace(&mut has_return, true) {
                    return None;
                }
                continue;
            }
            if index == 0
                && !has_return
                && independent
                    .as_ref()
                    .is_some_and(|arm| arm.call() == self.unit_expression(arm_expression))
            {
                continue;
            }
            let (argument, ty) = single_arg(arm_expression, ParameterMode::Borrow)?;
            if !builtin(ty, BuiltinType::Int)
                || !matches!(
                    ast.expressions().get(argument).ok()?.payload(),
                    Expression::Literal(_)
                )
            {
                return None;
            }
        }
        Some((
            (
                *choice, *condition, *observe, named, root, control, consume, moved,
            ),
            terminal_move,
        ))
    }

    // This is a typed candidate, not authority. The owning product must find
    // the actual independent Move and selected opposite-arm Drop before issuing
    // admission; normal last-use and terminal backing rows are still mandatory.
    fn closed_range_join_terminal_move(
        &self,
        statements: &[StatementId],
        control: ExpressionId,
        binding: UnitSymbolId,
        backing: UnitSymbolId,
    ) -> Option<TerminalMove> {
        let [other, backing_decl, _, _, _, _] = statements else {
            return None;
        };
        let ast = self.parsed.ast();
        let statement = |id| ast.statements().get(id).ok();
        let expression = |id| ast.expressions().get(id).ok();
        let expression_statement = |id| match statement(id)?.payload() {
            Statement::Expression { expression } => Some(*expression),
            _ => None,
        };
        let local_list = |id| {
            let Statement::LocalVariable { declaration } = statement(id)?.payload() else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name,
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            let root = self.marker_symbol(*name).copied()?;
            (root.source_unit() == self.source_unit).then_some((root, *initializer))
        };
        let (root, other_init) = local_list(*other)?;
        let (actual_backing, backing_init) = local_list(*backing_decl)?;
        if root == binding || root == backing || actual_backing != backing {
            return None;
        }
        let Expression::If { then_branch, .. } = expression(control)?.payload() else {
            return None;
        };
        let Statement::ControlBody { elements } = statement(*then_branch)?.payload() else {
            return None;
        };
        let [consume, returned] = elements.as_slice() else {
            return None;
        };
        let (consume, returned) = (
            expression_statement(*consume)?,
            expression_statement(*returned)?,
        );
        if !matches!(
            expression(returned)?.payload(),
            Expression::Return { value: None, .. }
        ) {
            return None;
        }
        let Expression::Call { arguments, .. } = expression(consume)?.payload() else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let operand = expression(argument.value)?;
        if argument.mode_marker.is_some()
            || argument.named_prefix.is_some()
            || !matches!(operand.payload(), Expression::Name)
            || self.reference_symbol(operand.span()) != Some(root)
        {
            return None;
        }
        let typed = self.typed.call(self.unit_expression(consume))?;
        let [mapped] = typed.arguments() else {
            return None;
        };
        if typed.aborts()
            || typed.receiver().is_some()
            || !matches!(typed.target(), UnitCallTarget::Declaration(_))
            || typed.result_source() != CallableResultSource::Owned
            || self.typed.types().get(typed.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || mapped.mode() != ParameterMode::Value
            || mapped.parameter_index() != 0
            || mapped.argument_index() != 0
            || mapped.crosses_thread()
        {
            return None;
        }
        // Only this fully matched source candidate opens the shared Unit index.
        let forms = self.indexed_list_forms()?;
        let (other_type, element_type) = (*forms.get(&self.unit_expression(other_init))?)?;
        if self.typed.types().get(element_type) != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            || forms.get(&self.unit_expression(backing_init))
                != Some(&Some((other_type, element_type)))
            || mapped.parameter_type() != other_type
        {
            return None;
        }
        Some((
            returned,
            ClosedRangeJoinTerminalMove {
                call: self.unit_expression(consume),
                operand: self.unit_expression(argument.value),
                root,
            },
        ))
    }

    pub(super) fn closed_range_join_return(&self, control: ExpressionId) -> Option<ExpressionId> {
        let ast = self.parsed.ast();
        let Expression::If {
            then_branch,
            else_branch: Some(other),
            ..
        } = ast.expressions().get(control).ok()?.payload()
        else {
            return None;
        };
        [*then_branch, *other].into_iter().find_map(|arm| {
            let Statement::ControlBody { elements } = ast.statements().get(arm).ok()?.payload()
            else {
                return None;
            };
            let [statement] = elements.as_slice() else {
                return None;
            };
            let Statement::Expression { expression } =
                ast.statements().get(*statement).ok()?.payload()
            else {
                return None;
            };
            matches!(
                ast.expressions().get(*expression).ok()?.payload(),
                Expression::Return { value: None, .. }
            )
            .then_some(*expression)
        })
    }

    fn closed_range_for_body(
        &self,
        body: StatementId,
        item: crate::name_resolution::UnitSymbolId,
    ) -> Option<ExpressionId> {
        use crate::parser::{BinaryOperator, IntegerLiteralKind, LiteralKind};
        let ast = self.parsed.ast();
        let classify = || -> Option<ExpressionId> {
            let single = |id| {
                let (Statement::Block { elements } | Statement::ControlBody { elements }) =
                    ast.statements().get(id).ok()?.payload()
                else {
                    return None;
                };
                let [statement] = elements.as_slice() else {
                    return None;
                };
                let Statement::Expression { expression } =
                    ast.statements().get(*statement).ok()?.payload()
                else {
                    return None;
                };
                Some(*expression)
            };
            let control = single(body)?;
            let Expression::If {
                condition,
                then_branch,
                else_branch: None,
                ..
            } = ast.expressions().get(control).ok()?.payload()
            else {
                return None;
            };
            let Expression::Binary {
                left,
                right,
                operator: BinaryOperator::Equal,
                ..
            } = ast.expressions().get(*condition).ok()?.payload()
            else {
                return None;
            };
            let lhs = ast.expressions().get(*left).ok()?;
            if !matches!(lhs.payload(), Expression::Name)
                || self.reference_symbol(lhs.span()) != Some(item)
                || !matches!(
                    ast.expressions().get(*right).ok()?.payload(),
                    Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
                )
            {
                return None;
            }
            if self.named_range_loop_jump(control).is_some()
                || self.named_range_loop_bare_return(control).is_some()
            {
                return Some(control);
            }
            self.named_range_loop_literal_print(single(*then_branch)?)
                .then_some(control)
        };
        classify()
    }

    fn named_range_loop_literal_print(&self, print: ExpressionId) -> bool {
        use crate::parser::StringPart;
        let ast = self.parsed.ast();
        let Ok(call) = ast.expressions().get(print) else {
            return false;
        };
        let Expression::Call { arguments, .. } = call.payload() else {
            return false;
        };
        let [literal] = arguments.as_slice() else {
            return false;
        };
        let Ok(argument) = ast.expressions().get(literal.value) else {
            return false;
        };
        let Expression::String { parts } = argument.payload() else {
            return false;
        };
        self.typed
            .call(self.unit_expression(print))
            .is_some_and(|call| call.prints_line())
            && parts.iter().all(|part| matches!(part, StringPart::Text(_)))
    }

    /// This exact otherwise-empty loop arm has one explicit transfer.
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn named_range_loop_jump(
        &self,
        control: ExpressionId,
    ) -> Option<NamedRangeLoopTransfer<ExpressionId>> {
        let expression = self.named_range_loop_transfer_expression(control, false)?;
        let ast = self.parsed.ast();
        match ast.expressions().get(expression).ok()?.payload() {
            Expression::Break { .. } => Some(NamedRangeLoopTransfer::Break(expression)),
            Expression::Continue { .. } => Some(NamedRangeLoopTransfer::Continue(expression)),
            _ => None,
        }
    }

    pub(super) fn named_range_loop_bare_return(
        &self,
        control: ExpressionId,
    ) -> Option<ExpressionId> {
        let expression = self.named_range_loop_transfer_expression(control, true)?;
        matches!(
            self.parsed
                .ast()
                .expressions()
                .get(expression)
                .ok()?
                .payload(),
            Expression::Return { value: None, .. },
        )
        .then_some(expression)
    }

    fn named_range_loop_transfer_expression(
        &self,
        control: ExpressionId,
        allow_return_forms: bool,
    ) -> Option<ExpressionId> {
        let ast = self.parsed.ast();
        let Expression::If {
            then_branch,
            else_branch: None,
            ..
        } = ast.expressions().get(control).ok()?.payload()
        else {
            return None;
        };
        let Statement::ControlBody { elements } =
            ast.statements().get(*then_branch).ok()?.payload()
        else {
            return None;
        };
        if let [prefix, terminal] = elements.as_slice()
            && allow_return_forms
        {
            let Statement::Expression { expression: prefix } =
                ast.statements().get(*prefix).ok()?.payload()
            else {
                return None;
            };
            if !self.named_range_loop_literal_print(*prefix) {
                return None;
            }
            let Statement::Expression { expression } =
                ast.statements().get(*terminal).ok()?.payload()
            else {
                return None;
            };
            return Some(*expression);
        }
        let [only] = elements.as_slice() else {
            return None;
        };
        let node = ast.statements().get(*only).ok()?;
        let node = match node.payload() {
            Statement::Block { elements } if allow_return_forms => {
                let [only] = elements.as_slice() else {
                    return None;
                };
                ast.statements().get(*only).ok()?
            }
            _ => node,
        };
        let Statement::Expression { expression } = node.payload() else {
            return None;
        };
        Some(*expression)
    }
}

/// Scoped admission candidate. The typed arm shape alone never authorizes a Range end.
#[derive(Clone)]
pub(in super::super) struct RangeJoinArm {
    pub(in super::super) control: ExpressionId,
    binding: UnitSymbolId,
    root: UnitSymbolId,
    other: UnitSymbolId,
    other_type: crate::type_checking::UnitTypeId,
    moves: [Option<RangeJoinMove>; 2],
    pub(in super::super) proven: bool,
}

#[derive(Clone)]
struct RangeJoinMove {
    other: UnitSymbolId,
    other_type: crate::type_checking::UnitTypeId,
    call: UnitExpressionId,
    argument: UnitExpressionId,
    move_span: Span,
    assignment: UnitExpressionId,
    assigned: bool,
}

impl RangeJoinArm {
    pub(in super::super) fn original_loan<'a>(&self, state: &'a State) -> Option<&'a ActiveLoan> {
        if state.moved.contains_key(&self.root)
            || state.moved.contains_key(&self.other)
            || !state
                .borrow_bindings
                .get(&self.binding)
                .is_some_and(|place| place.is_root() && place.root() == self.root)
        {
            return None;
        }
        let mut loans = state
            .loans
            .iter()
            .filter(|loan| loan.owner == ActiveLoanOwner::BorrowBinding(self.binding));
        let loan = loans.next()?;
        (loans.next().is_none() && loan.kind == LoanKind::Shared && !loan.reserved
            && matches!(&loan.target, ActiveLoanTarget::Place(place) if place.is_root() && place.root() == self.root))
        .then_some(loan)
    }

    pub(in super::super) fn commit(
        &mut self,
        assignment: UnitExpressionId,
        root: UnitSymbolId,
        state: &State,
    ) {
        for movement in self.moves.iter_mut().flatten() {
            if movement.assignment == assignment
                && self.other == root
                && state.moved.get(&root) == Some(&movement.move_span)
            {
                movement.assigned = true;
            }
        }
    }

    pub(in super::super) fn verifies_arm(
        &self,
        index: usize,
        entry: &ActiveLoan,
        flows: &Flows,
        moves: &[UnitValueDeliveryFact],
    ) -> bool {
        let mut moved = moves
            .iter()
            .filter(|delivery| delivery.kind() == UnitValueDeliveryKind::Move);
        flows.breaks.is_none()
            && flows.continues.is_none()
            && flows
                .next
                .as_ref()
                .and_then(|state| self.original_loan(state))
                == Some(entry)
            && match &self.moves[index] {
                Some(movement) => {
                    movement.assigned
                        && moved.next().is_some_and(|row| {
                            row.call() == movement.call
                                && row.argument() == movement.argument
                                && row.place().is_some_and(|place| {
                                    place.is_root() && place.root() == self.other
                                })
                        })
                        && moved.next().is_none()
                }
                None => moved.next().is_none(),
            }
    }
}

impl Checker<'_> {
    pub(super) fn range_join_replacement(
        &self,
        control: ExpressionId,
        binding: UnitSymbolId,
        root: UnitSymbolId,
    ) -> Option<RangeJoinArm> {
        let ast = self.parsed.ast();
        let Expression::If {
            then_branch,
            else_branch,
            ..
        } = ast.expressions().get(control).ok()?.payload()
        else {
            return None;
        };
        let first = self.range_join_replacement_arm(*then_branch, binding, root)?;
        let second =
            else_branch.and_then(|arm| self.range_join_replacement_arm(arm, binding, root));
        if second.as_ref().is_some_and(|movement| {
            movement.other != first.other
                || movement.other_type != first.other_type
                || movement.call == first.call
                || movement.assignment == first.assignment
        }) {
            return None;
        }
        Some(RangeJoinArm {
            control,
            binding,
            root,
            other: first.other,
            other_type: first.other_type,
            moves: [Some(first), second],
            proven: false,
        })
    }

    fn range_join_replacement_arm(
        &self,
        arm: StatementId,
        binding: UnitSymbolId,
        root: UnitSymbolId,
    ) -> Option<RangeJoinMove> {
        use crate::{
            parser::{AssignmentOperator, LiteralKind},
            type_checking::{ContainerConstructionKind, SequentialContainerKind},
        };
        let ast = self.parsed.ast();
        let expr = |id| ast.expressions().get(id).ok();
        let statement = |id| ast.statements().get(id).ok();
        let ordinary = |id| match statement(id)?.payload() {
            Statement::Expression { expression } => Some(*expression),
            _ => None,
        };
        let Statement::ControlBody { elements } = statement(arm)?.payload() else {
            return None;
        };
        let [consume, replace] = elements.as_slice() else {
            return None;
        };
        let call = ordinary(*consume)?;
        let assignment = ordinary(*replace)?;
        let Expression::Call { arguments, .. } = expr(call)?.payload() else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let consume = self.typed.call(self.unit_expression(call))?;
        let [arg] = consume.arguments() else {
            return None;
        };
        if consume.aborts()
            || consume.receiver().is_some()
            || !matches!(consume.target(), UnitCallTarget::Declaration(_))
            || self.typed.types().get(consume.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || consume.result_source() != CallableResultSource::Owned
            || arg.mode() != ParameterMode::Value
            || arg.crosses_thread()
            || arg.argument_index() != 0
            || arg.parameter_index() != 0
            || argument.mode_marker.is_some()
            || argument.named_prefix.is_some()
        {
            return None;
        }
        let operand = expr(argument.value)?;
        let move_span = operand.span();
        let other = self.reference_symbol(move_span)?;
        if !matches!(operand.payload(), Expression::Name) || other == root || other == binding {
            return None;
        }
        let Expression::Assignment {
            target,
            operator: AssignmentOperator::Assign,
            value,
            ..
        } = expr(assignment)?.payload()
        else {
            return None;
        };
        let target = expr(*target)?;
        if !matches!(target.payload(), Expression::Name)
            || self.reference_symbol(target.span()) != Some(other)
        {
            return None;
        }
        let fresh = self
            .typed
            .container_construction(self.unit_expression(*value))?;
        let Expression::Call { arguments, .. } = expr(*value)?.payload() else {
            return None;
        };
        if fresh.kind() != ContainerConstructionKind::ListForm
            || fresh.container() != SequentialContainerKind::List
            || fresh.container_type() != arg.parameter_type()
            || self.typed.types().get(fresh.element_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            || arguments.iter().any(|arg| {
                !matches!(
                    expr(arg.value).map(|node| node.payload()),
                    Some(Expression::Literal(LiteralKind::Integer(_)))
                )
            })
        {
            return None;
        }
        Some(RangeJoinMove {
            other,
            other_type: arg.parameter_type(),
            call: self.unit_expression(call),
            argument: self.unit_expression(argument.value),
            move_span,
            assignment: self.unit_expression(assignment),
            assigned: false,
        })
    }
}

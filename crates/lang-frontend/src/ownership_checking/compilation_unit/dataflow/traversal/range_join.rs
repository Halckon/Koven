//! Closed continuing arms for the ordinary Unit last-use walker only.
use super::*;
use crate::{
    parser::{NameMarker, VariableKind},
    type_checking::{
        BorrowReturnOrigin, BuiltinType, CallableResultSource, ParameterMode, UnitCallTarget,
        UnitTypeKind,
    },
};

use crate::ownership_checking::NamedRangeLoopTransfer;

impl Checker<'_> {
    pub(super) fn closed_range_join(
        &self,
        elements: &[StatementId],
    ) -> Option<(
        StatementId,
        ExpressionId,
        StatementId,
        crate::name_resolution::UnitSymbolId,
        crate::name_resolution::UnitSymbolId,
        ExpressionId,
        ExpressionId,
        ExpressionId,
    )> {
        self.closed_range_control(elements, false)
    }

    pub(super) fn closed_range_for_reuse(
        &self,
        elements: &[StatementId],
    ) -> Option<(
        StatementId,
        ExpressionId,
        StatementId,
        crate::name_resolution::UnitSymbolId,
        crate::name_resolution::UnitSymbolId,
        ExpressionId,
        ExpressionId,
        ExpressionId,
    )> {
        self.closed_range_control(elements, true)
    }

    fn closed_range_control(
        &self,
        elements: &[StatementId],
        for_reuse: bool,
    ) -> Option<(
        StatementId,
        ExpressionId,
        StatementId,
        crate::name_resolution::UnitSymbolId,
        crate::name_resolution::UnitSymbolId,
        ExpressionId,
        ExpressionId,
        ExpressionId,
    )> {
        let [.., binding, choice, observe, consume] = elements else {
            return None;
        };
        let ast = self.parsed.ast();
        let expr = |statement| match ast.statements().get(statement).ok()?.payload() {
            Statement::Expression { expression } => Some(*expression),
            _ => None,
        };
        let declaration = |statement| match ast.statements().get(statement).ok()?.payload() {
            Statement::LocalVariable { declaration } => ast.items().get(*declaration).ok(),
            _ => None,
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
                *choice,
                *source,
                *observe,
                named,
                root,
                body_control,
                consume,
                moved,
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
        let mut has_return = false;
        for arm in [then_branch, other] {
            let Statement::ControlBody { elements } = ast.statements().get(*arm).ok()?.payload()
            else {
                return None;
            };
            let [only] = elements.as_slice() else {
                return None;
            };
            let arm_expression = expr(*only)?;
            if matches!(
                ast.expressions().get(arm_expression).ok()?.payload(),
                Expression::Return { value: None, .. }
            ) {
                if std::mem::replace(&mut has_return, true) {
                    return None;
                }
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
            *choice, *condition, *observe, named, root, control, consume, moved,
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
    pub(super) fn named_range_loop_jump(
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

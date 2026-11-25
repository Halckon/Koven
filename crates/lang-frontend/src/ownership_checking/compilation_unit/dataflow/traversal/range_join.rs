//! Closed continuing arms for the ordinary Unit last-use walker only.
use super::*;
use crate::{
    parser::{NameMarker, VariableKind},
    type_checking::{
        BorrowReturnOrigin, BuiltinType, CallableResultSource, ParameterMode, UnitCallTarget,
        UnitTypeKind,
    },
};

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
        for arm in [then_branch, other] {
            let Statement::ControlBody { elements } = ast.statements().get(*arm).ok()?.payload()
            else {
                return None;
            };
            let [only] = elements.as_slice() else {
                return None;
            };
            let (argument, ty) = single_arg(expr(*only)?, ParameterMode::Borrow)?;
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
}

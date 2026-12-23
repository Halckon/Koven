//! Call-argument admission helpers for Elvis fallback positions.
use super::super::RefineInputs;
use lang_frontend::{
    ast::ExpressionId,
    parser::{Expression, StringPart},
    type_checking::{
        BuiltinType, Copyability, ExpressionCategory, ParameterMode, UnitExpressionId, UnitTypeKind,
    },
};

/// N03: admits calls whose positional unmarked actuals are Copyable scalar
/// reads (including nullable scalar parameters) or plain `String` literal temporaries
/// passed by `Borrow` whose loan closes inside the call.
pub(super) fn closed_string_call_arguments(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
) -> bool {
    let ast = inputs.parsed.ast();
    let types = inputs.typed.types();
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let Ok(Expression::Call { arguments, .. }) =
        ast.expressions().get(source).map(|node| node.payload())
    else {
        return false;
    };
    let Some(call) = inputs.typed.call(at(source)) else {
        return false;
    };
    let is_scalar = |t| {
        matches!(types.get(t), Some(UnitTypeKind::Builtin(b))
            if matches!(b, BuiltinType::Boolean | BuiltinType::Char)
                || crate::ssa::lowering_support::is_integer_builtin(*b)
                || crate::ssa::lowering_support::is_float_builtin(*b))
    };
    let simple_read = |mut expr: ExpressionId| loop {
        match ast.expressions().get(expr).map(|node| node.payload()) {
            Ok(Expression::Group { expression }) => expr = *expression,
            Ok(Expression::Literal(_) | Expression::Name) => return true,
            _ => return false,
        }
    };
    arguments.len() == call.arguments().len()
        && call.arguments().iter().enumerate().all(|(index, arg)| {
            let Some(actual) = arguments.get(index) else {
                return false;
            };
            let Some(ty) = inputs.concrete(arg.parameter_type()) else {
                return false;
            };
            let expr = at(actual.value);
            if actual.mode_marker.is_some()
                || actual.named_prefix.is_some()
                || arg.argument_index() != index
                || arg.parameter_index() != index
                || arg.crosses_thread()
                || inputs.typed.expression_falls_through(expr) != Some(true)
                || !inputs.owned.call_argument_completed(expr)
            {
                return false;
            }
            let actual_ty = inputs
                .typed
                .expression_type(expr)
                .and_then(|t| inputs.concrete(t));
            let scalar_ok = matches!(arg.mode(), ParameterMode::Value | ParameterMode::Borrow)
                && inputs.typed.copyability(ty) == Copyability::Copyable
                && simple_read(actual.value)
                && match types.get(ty) {
                    Some(UnitTypeKind::Nullable(inner)) => {
                        is_scalar(*inner)
                            && actual_ty.is_some_and(|a| {
                                a == ty || a == *inner || super::is_null_only(inputs, a)
                            })
                    }
                    _ => is_scalar(ty) && actual_ty == Some(ty),
                };
            let string_ok = arg.mode() == ParameterMode::Borrow
                && types.get(ty) == Some(&UnitTypeKind::Builtin(BuiltinType::String))
                && actual_ty == Some(ty)
                && inputs.typed.expression_category(expr) == Some(ExpressionCategory::Temporary)
                && ast.expressions().get(actual.value).is_ok_and(|node| {
                    matches!(node.payload(), Expression::String { parts }
                        if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
                })
                && inputs.closed_shared_temporary_argument(at(source), expr);
            scalar_ok || string_ok
        })
}

/// Every actual of the call at `source` is a positional, Copyable scalar literal or
/// name read: evaluating it cannot mutate caller storage or retire a MoveOnly owner.
pub(super) fn scalar_call_arguments(inputs: &RefineInputs<'_>, source: ExpressionId) -> bool {
    let ast = inputs.parsed.ast();
    let types = inputs.typed.types();
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let Ok(node) = ast.expressions().get(source) else {
        return false;
    };
    let (Expression::Call { arguments, .. }, Some(call)) =
        (node.payload(), inputs.typed.call(at(source)))
    else {
        return false;
    };
    let simple_read = |mut expr: ExpressionId| loop {
        match ast.expressions().get(expr).map(|node| node.payload()) {
            Ok(Expression::Group { expression }) => expr = *expression,
            Ok(Expression::Literal(_) | Expression::Name) => return true,
            _ => return false,
        }
    };
    arguments.len() == call.arguments().len()
        && call
            .arguments()
            .iter()
            .enumerate()
            .all(|(index, argument)| {
                let Some(actual) = arguments.get(index) else {
                    return false;
                };
                let Some(ty) = inputs.concrete(argument.parameter_type()) else {
                    return false;
                };
                let expression = at(actual.value);
                actual.mode_marker.is_none()
                    && actual.named_prefix.is_none()
                    && argument.argument_index() == index
                    && argument.parameter_index() == index
                    && matches!(
                        argument.mode(),
                        ParameterMode::Value | ParameterMode::Borrow
                    )
                    && !argument.crosses_thread()
                    && {
                        let is_scalar = |t| {
                            matches!(types.get(t), Some(UnitTypeKind::Builtin(b))
                            if matches!(b, BuiltinType::Boolean | BuiltinType::Char)
                                || crate::ssa::lowering_support::is_integer_builtin(*b)
                                || crate::ssa::lowering_support::is_float_builtin(*b))
                        };
                        let actual_ty = inputs
                            .typed
                            .expression_type(expression)
                            .and_then(|a| inputs.concrete(a));
                        match types.get(ty) {
                            Some(UnitTypeKind::Nullable(inner)) => {
                                is_scalar(*inner)
                                    && actual_ty.is_some_and(|a| {
                                        a == ty || a == *inner || super::is_null_only(inputs, a)
                                    })
                            }
                            _ => is_scalar(ty) && actual_ty == Some(ty),
                        }
                    }
                    && inputs.typed.copyability(ty) == Copyability::Copyable
                    && inputs.typed.expression_falls_through(expression) == Some(true)
                    && inputs.owned.call_argument_completed(expression)
                    && simple_read(actual.value)
            })
}

/// The single named `String` / `String?` root is borrowed by the left call only.
pub(super) fn shared_string_argument(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
) -> Option<()> {
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let ast = inputs.parsed.ast();
    let types = inputs.typed.types();
    let Expression::Call { arguments, .. } = ast.expressions().get(source).ok()?.payload() else {
        return None;
    };
    let ([actual], [arg]) = (
        arguments.as_slice(),
        inputs.typed.call(at(source))?.arguments(),
    ) else {
        return None;
    };
    let operand = at(actual.value);
    let root = crate::ssa::borrow_result_support::ungroup(inputs.parsed, actual.value, inputs.span)
        .ok()?;
    let node = ast.expressions().get(root).ok()?;
    let span = node.span();
    let symbol = *inputs.references.get(&(span.start(), span.end()))?;
    let ty = inputs.concrete(arg.parameter_type())?;
    let is_string = |t: lang_frontend::type_checking::UnitTypeId| {
        types.get(t) == Some(&UnitTypeKind::Builtin(BuiltinType::String))
    };
    let string_param = is_string(ty)
        || matches!(types.get(ty), Some(UnitTypeKind::Nullable(inner)) if is_string(*inner));
    let actual_ty = inputs.concrete(inputs.typed.expression_type(operand)?)?;
    let actual_matches = actual_ty == ty
        || matches!(
            types.get(ty),
            Some(UnitTypeKind::Nullable(inner)) if actual_ty == *inner
        );
    (string_param
        && actual_matches
        && matches!(node.payload(), Expression::Name)
        && actual.mode_marker.is_none()
        && actual.named_prefix.is_none()
        && arg.argument_index() == 0
        && arg.parameter_index() == 0
        && arg.mode() == ParameterMode::Borrow
        && !arg.crosses_thread()
        && inputs.typed.expression_falls_through(operand) == Some(true)
        && inputs.owned.call_argument_completed(operand)
        && inputs.has_shared_call_place(at(source), operand, symbol, &[]))
    .then_some(())
}

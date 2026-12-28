//! Authenticate the literal/scalar output using the real Unit source.
use super::*;
use crate::parser::StringPart;

pub(in super::super) fn static_output(
    checker: &Checker<'_>,
    expression: ExpressionId,
) -> Option<ExpressionId> {
    let operand = completed_output_operand(checker, expression)?;
    let value = checker.parsed.ast().expressions().get(operand).ok()?;
    matches!(value.payload(), Expression::String { parts, .. }
            if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
    .then_some(operand)
}

// A typed expression identifies the builtin and exact argument, but is not
// evidence that the call or the operand completed on the checked path.
pub(super) fn typed_output_operand(
    checker: &Checker<'_>,
    expression: ExpressionId,
) -> Option<ExpressionId> {
    let call_id = checker.unit_expression(expression);
    let call = checker.typed.call(call_id)?;
    if !call.prints_line()
        || call.aborts()
        || call.receiver().is_some()
        || call.result_source() != crate::type_checking::CallableResultSource::Owned
        || Some(call.return_type()) != checker.typed.types().builtin(BuiltinType::Unit)
    {
        return None;
    }
    let ast = checker.parsed.ast().expressions();
    let Expression::Call { arguments, .. } = ast.get(expression).ok()?.payload() else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    (argument.named_prefix.is_none()
        && argument.mode_marker.is_none()
        && checker
            .typed
            .expression_type(checker.unit_expression(argument.value))
            == checker.typed.types().builtin(BuiltinType::String))
    .then_some(argument.value)
}

pub(in super::super) fn completed_output_operand(
    checker: &Checker<'_>,
    expression: ExpressionId,
) -> Option<ExpressionId> {
    let operand = typed_output_operand(checker, expression)?;
    (checker
        .call_dispatch
        .get(&checker.unit_expression(expression))
        == Some(&true)
        && checker
            .completed_arguments
            .contains(&checker.unit_expression(operand)))
    .then_some(operand)
}

/// Exact inert literal binding; no resource acquisition or private lowering.
pub(super) fn scalar_literal(
    checker: &Checker<'_>,
    local: StatementId,
) -> Option<(UnitSymbolId, crate::type_checking::UnitTypeId, BuiltinType)> {
    use crate::{
        parser::{Item, LiteralKind, VariableKind},
        type_checking::{Copyability, UnitTypeKind},
    };
    let ast = checker.parsed.ast();
    let typed = checker.typed;
    let Statement::LocalVariable { declaration } = ast.statements().get(local).ok()?.payload()
    else {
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
    let symbol = *checker.marker_symbol(*name)?;
    let ty = typed.symbol_type(symbol)?;
    let UnitTypeKind::Builtin(builtin) = typed.types().get(ty)? else {
        return None;
    };
    let init = checker.unit_expression(*initializer);
    if !matches!(builtin, BuiltinType::Int | BuiltinType::Boolean)
        || typed.expression_type(init) != Some(ty)
        || typed.expression_falls_through(init) != Some(true)
        || typed.copyability(ty) != Copyability::Copyable
        || typed.is_resource_type(ty) != Some(false)
        || !matches!(
            ast.expressions().get(*initializer).ok()?.payload(),
            Expression::Literal(LiteralKind::Integer(_) | LiteralKind::Boolean(_))
        )
    {
        return None;
    }
    Some((symbol, ty, *builtin))
}

/// Certify a literal Copyable val and its sole direct builtin format read.
/// Both the binding and format still use ordinary lowering.
pub(in super::super) fn scalar_output(
    checker: &Checker<'_>,
    local: StatementId,
    output: StatementId,
) -> Option<UnitExpressionId> {
    use crate::type_checking::{UnitDisplayTarget, UnitInterpolationPart};
    let (symbol, ty, builtin) = scalar_literal(checker, local)?;
    let ast = checker.parsed.ast();
    let typed = checker.typed;
    let Statement::Expression { expression } = ast.statements().get(output).ok()?.payload() else {
        return None;
    };
    let call = checker.unit_expression(*expression);
    let value = checker.unit_expression(completed_output_operand(checker, *expression)?);
    let mut steps = typed
        .interpolation_plan(value)?
        .iter()
        .filter(|part| !matches!(part, UnitInterpolationPart::Text(_)));
    let &UnitInterpolationPart::Format { operand, target } = steps.next()? else {
        return None;
    };
    if steps.next().is_some()
        || operand.source_unit() != checker.source_unit
        || target != UnitDisplayTarget::Builtin(builtin)
        || typed.expression_type(operand) != Some(ty)
        || typed.expression_falls_through(call) != Some(true)
        || !matches!(
            ast.expressions().get(operand.expression()).ok()?.payload(),
            Expression::Name
        )
    {
        return None;
    }
    let place = checker.place(operand.expression()).ok()??;
    let evaluation = checker.interpolation_evaluations.get(&operand)?;
    (place.is_root()
        && place.root() == symbol
        && evaluation.completes()
        && evaluation.requirement().is_none())
    .then_some(call)
}

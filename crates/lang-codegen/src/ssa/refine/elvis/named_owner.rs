//! 左侧是具名可空所有者的 Elvis。非空边整体移出载荷；空边只剩空包装，随右侧离开（SPEC-1384）。
use super::{RefineInputs, owned_join_payload};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    parser::Expression,
    type_checking::{ParameterMode, UnitExpressionId, UnitTypeId, UnitTypeKind},
};

/// 左侧的自有局部或 `own` 形参，及其 MoveOnly 载荷类型。
fn named_owner(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
) -> Option<(UnitSymbolId, UnitTypeId)> {
    let expressions = inputs.parsed.ast().expressions();
    let at = |id| UnitExpressionId::new(inputs.source_unit, id);
    let mut root = left;
    let operand = loop {
        let node = expressions.get(root).ok()?;
        match node.payload() {
            Expression::Group { expression } => root = *expression,
            Expression::Name => break node.span(),
            _ => return None,
        }
    };
    let symbol = *inputs.references.get(&(operand.start(), operand.end()))?;
    let owned = if inputs.parameters.contains(&symbol) {
        inputs
            .parameters
            .iter()
            .zip(&inputs.modes)
            .any(|(parameter, mode)| *parameter == symbol && *mode == ParameterMode::Value)
    } else {
        inputs
            .owned
            .formed_owned_locals()
            .binary_search(&symbol)
            .is_ok()
    };
    let payload = inputs.concrete(inputs.typed.expression_type(at(expression))?)?;
    let nullable = inputs.concrete(inputs.typed.expression_type(at(left))?)?;
    (owned
        && inputs.typed.non_null_use(at(root)).is_none()
        && inputs.typed.types().get(nullable) == Some(&UnitTypeKind::Nullable(payload))
        && inputs.concrete(inputs.typed.symbol_type(symbol)?) == Some(nullable)
        && owned_join_payload(inputs, payload))
    .then_some((symbol, payload))
}

/// SPEC-1384：右侧必定离开（`val r = a ?: return -1`）。空包装由前端在离开点安排释放，
/// 或随 `continue` 留给下一轮。
pub(in crate::ssa::refine) fn named_owner_exit(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
) -> Option<(UnitSymbolId, UnitTypeId)> {
    (inputs
        .typed
        .expression_falls_through(UnitExpressionId::new(inputs.source_unit, right))
        == Some(false))
    .then(|| named_owner(inputs, expression, left))?
}

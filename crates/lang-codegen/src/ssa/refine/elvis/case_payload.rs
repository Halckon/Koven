//! 左侧是收窄 case 的单层 MoveOnly 载荷（`line.success ?: "eof"`）的 Elvis。按 Guide 10
//! enum payload 消费式匹配，求值左侧即整体消费 owned subject（SPEC-0935 的取出路径），
//! 载荷成为 Elvis 独占的可空值：非空边移出内层，空边释放空包装后求值右侧。
use super::{
    RefineInputs, branch_exits_balanced, joined_position, owned_join_payload,
    position::ungroup_expr,
};
use lang_frontend::{
    ast::ExpressionId,
    parser::Expression,
    type_checking::{UnitExpressionId, UnitTypeId, UnitTypeKind},
};

/// 返回左侧的载荷投影与 Elvis 结果的 MoveOnly 类型。
pub(in crate::ssa::refine) fn case_payload_join(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
) -> Option<(ExpressionId, UnitTypeId)> {
    if !joined_position(inputs, expression) {
        return None;
    }
    let at = |id| UnitExpressionId::new(inputs.source_unit, id);
    let (source, payload) = owned_case_payload_source(inputs, expression, left)?;
    (inputs.typed.expression_falls_through(at(right)) == Some(true)
        && inputs
            .typed
            .expression_type(at(right))
            .and_then(|ty| inputs.concrete(ty))
            == Some(payload)
        && branch_exits_balanced(inputs, expression, right, None))
    .then_some((source, payload))
}

/// 右侧必发散时（如 `(e.r ?: return -2).id`）：空边释放空包装后离开，非空边移出载荷继续。
pub(in crate::ssa::refine) fn case_payload_exit(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
) -> Option<(ExpressionId, UnitTypeId)> {
    let at = |id| UnitExpressionId::new(inputs.source_unit, id);
    let (source, payload) = owned_case_payload_source(inputs, expression, left)?;
    (inputs.typed.expression_falls_through(at(right)) == Some(false)).then_some((source, payload))
}

fn owned_case_payload_source(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
) -> Option<(ExpressionId, UnitTypeId)> {
    if inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || inputs.constant_owned.is_some()
    {
        return None;
    }
    let at = |id| UnitExpressionId::new(inputs.source_unit, id);
    let source = ungroup_expr(inputs, left);
    if !matches!(
        inputs
            .parsed
            .ast()
            .expressions()
            .get(source)
            .ok()?
            .payload(),
        Expression::Member { safe: false, .. }
    ) {
        return None;
    }
    let projection = inputs.typed.aggregate_projection(at(source))?;
    let payload = inputs.concrete(inputs.typed.expression_type(at(expression))?)?;
    let nullable = inputs.concrete(inputs.typed.expression_type(at(left))?)?;
    let owned_case = inputs.owned_case_payload(projection)
        || (inputs.concrete(projection.ty()).is_some_and(|ty| {
            inputs.typed.copyability(ty) == lang_frontend::type_checking::Copyability::MoveOnly
        }) && inputs.borrowed_case_field(at(source)).is_some_and(|field| {
            inputs.owned_parameter(field.case.symbol) || inputs.holds_owned_local(field.case.symbol)
        }));
    (owned_case
        && inputs.typed.types().get(nullable) == Some(&UnitTypeKind::Nullable(payload))
        && inputs.typed.expression_falls_through(at(left)) == Some(true)
        && owned_join_payload(inputs, payload))
    .then_some((source, payload))
}

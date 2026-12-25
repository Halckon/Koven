//! SPEC-1384：具名可空所有者配合必定离开的右侧（`val r = a ?: return -1`）。
use super::{RefineInputs, owned_join_payload};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::Expression,
    type_checking::{ParameterMode, UnitExpressionId, UnitTypeId, UnitTypeKind},
};

/// 左侧所有者在非空边上整体移出，在空边上只剩空包装。
#[derive(Clone, Copy)]
pub(in crate::ssa::refine) struct NamedOwnerExit {
    pub(in crate::ssa::refine) symbol: UnitSymbolId,
    pub(in crate::ssa::refine) payload: UnitTypeId,
    /// 前端没有为空边安排析构，由构建阶段在右侧之前释放空包装。
    pub(in crate::ssa::refine) retire_empty: bool,
}

pub(in crate::ssa::refine) fn named_owner_exit(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
) -> Option<NamedOwnerExit> {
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
    let owned_parameter = inputs
        .parameters
        .iter()
        .zip(&inputs.modes)
        .any(|(parameter, mode)| *parameter == symbol && *mode == ParameterMode::Value);
    let owned_local = !inputs.parameters.contains(&symbol)
        && inputs
            .owned
            .formed_owned_locals()
            .binary_search(&symbol)
            .is_ok();
    if !(owned_parameter || owned_local)
        || inputs.typed.non_null_use(at(root)).is_some()
        || inputs.typed.expression_falls_through(at(right)) != Some(false)
    {
        return None;
    }
    let payload = inputs.concrete(inputs.typed.expression_type(at(expression))?)?;
    let nullable = inputs.concrete(inputs.typed.expression_type(at(left))?)?;
    if inputs.typed.types().get(nullable) != Some(&UnitTypeKind::Nullable(payload))
        || inputs.concrete(inputs.typed.symbol_type(symbol)?)? != nullable
        || !owned_join_payload(inputs, payload)
    {
        return None;
    }
    let right = expressions.get(right).ok()?.span();
    let inside = |start, end| start >= right.start() && end <= right.end();
    let planned = inputs.owned.drops().iter().any(|drop| {
        drop.target() == UnitDropTarget::Named(symbol)
            && matches!(drop.point(),
            UnitDropPoint::ControlTransfer(id)
            | UnitDropPoint::AfterExpression(id)
            | UnitDropPoint::CallReturn(id)
                if id.source_unit() == inputs.source_unit
                    && expressions.get(id.expression()).is_ok_and(|node| {
                        inside(node.span().start(), node.span().end())
                    }))
    });
    let read = inputs
        .references
        .iter()
        .any(|(&(start, end), &read)| read == symbol && inside(start, end));
    if !planned && read {
        return None;
    }
    Some(NamedOwnerExit {
        symbol,
        payload,
        retire_empty: !planned,
    })
}

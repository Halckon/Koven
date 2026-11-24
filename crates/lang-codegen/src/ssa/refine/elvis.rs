//! Bounded ownership evidence for a direct nullable owner call with an empty return fallback.
use super::{RefineBody, RefineInputs};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::{Expression, Item, Statement, VariableKind},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ExpressionCategory, NominalKind,
        UnitCallTarget, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

/// A checked bottom-nullable has no non-null payload to store.
pub(super) fn is_null_only(inputs: &RefineInputs<'_>, ty: UnitTypeId) -> bool {
    let types = inputs.typed.types();
    matches!(types.get(ty), Some(UnitTypeKind::Nullable(inner))
        if types.get(*inner) == Some(&UnitTypeKind::Builtin(BuiltinType::Nothing)))
}

/// The declaration may be omitted only when establishing it cannot run code.
pub(super) fn storage_free_null_local(
    inputs: &RefineInputs<'_>,
    kind: VariableKind,
    ty: UnitTypeId,
    initializer: ExpressionId,
) -> bool {
    kind == VariableKind::Val
        && is_null_only(inputs, ty)
        && inputs
            .typed
            .expression_type(UnitExpressionId::new(inputs.source_unit, initializer))
            .is_some_and(|ty| is_null_only(inputs, ty))
        && crate::ssa::lowering_support::is_null_literal(inputs.parsed, initializer)
}

/// A known-null local cannot bypass a bare return. The binding was admitted
/// without a slot; lowering must still emit the left read's cleanup point.
pub(super) fn null_local_returns(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
    storage_free: impl FnOnce(UnitSymbolId) -> bool,
) -> bool {
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let ast = inputs.parsed.ast();
    let (Ok(left_node), Ok(right_node)) =
        (ast.expressions().get(left), ast.expressions().get(right))
    else {
        return false;
    };
    let span = left_node.span();
    matches!(left_node.payload(), Expression::Name)
        && matches!(right_node.payload(), Expression::Return { value: None, .. })
        && inputs
            .typed
            .expression_type(at(left))
            .is_some_and(|ty| is_null_only(inputs, ty))
        && inputs.typed.expression_falls_through(at(expression)) == Some(false)
        && inputs.typed.expression_falls_through(at(right)) == Some(false)
        && inputs
            .references
            .get(&(span.start(), span.end()))
            .copied()
            .is_some_and(storage_free)
}

pub(super) fn returning_call_operand(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
) -> Option<(ExpressionId, UnitTypeId)> {
    let RefineBody::Block(body) = &inputs.body else {
        return None;
    };
    if inputs.receiver.is_some()
        || inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || !inputs.parameters.is_empty()
        || !inputs.substitutions.is_empty()
    {
        return None;
    }
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let types = inputs.typed.types();
    let ast = inputs.parsed.ast();
    // This first slice has no ambient branch/loop owner state: the Elvis
    // expression is the first immutable binding's direct initializer.
    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    let Statement::LocalVariable { declaration } =
        ast.statements().get(*elements.first()?).ok()?.payload()
    else {
        return None;
    };
    if !matches!(ast.items().get(*declaration).ok()?.payload(),
        Item::Variable { kind: VariableKind::Val, initializer, .. } if *initializer == expression)
    {
        return None;
    }
    // Parentheses do not own the temporary. Frontend cleanup names the call
    // occurrence even when the condition's left operand has grouping nodes.
    let mut source = left;
    let operand = loop {
        let node = ast.expressions().get(source).ok()?;
        match node.payload() {
            Expression::Group { expression } => source = *expression,
            _ => break node,
        }
    };
    let fallback = ast.expressions().get(right).ok()?;
    if !matches!(operand.payload(), Expression::Call { .. })
        || !matches!(fallback.payload(), Expression::Return { value: None, .. })
        || types.get(inputs.return_type) != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        || inputs.typed.expression_category(at(source)) != Some(ExpressionCategory::Temporary)
        || inputs.typed.expression_falls_through(at(right)) != Some(false)
    {
        return None;
    }
    let call = inputs.typed.call(at(source))?;
    if !matches!(call.target(), UnitCallTarget::Declaration(_))
        || call.receiver().is_some()
        || !call.arguments().is_empty()
        || !call.instance().type_arguments().is_empty()
        || call.aborts()
        || call.result_source() != CallableResultSource::Owned
        || inputs.owned.call_may_dispatch(at(source)) != Some(true)
    {
        return None;
    }
    let payload = inputs.typed.expression_type(at(expression))?;
    let nullable = inputs.typed.expression_type(at(source))?;
    if types.get(nullable) != Some(&UnitTypeKind::Nullable(payload))
        || inputs.typed.expression_type(at(left)) != Some(nullable)
        || call.return_type() != nullable
        || inputs.typed.copyability(payload) != Copyability::MoveOnly
        || inputs.typed.is_resource_type(payload) != Some(false)
    {
        return None;
    }
    let UnitTypeKind::Nominal {
        declaration,
        arguments,
    } = types.get(payload)?
    else {
        return None;
    };
    if !arguments.is_empty()
        || inputs
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?
            .kind()
            != NominalKind::Class
    {
        return None;
    }
    let point = UnitDropPoint::ControlTransfer(at(right));
    let mut drops = inputs
        .owned
        .drops()
        .iter()
        .filter(|drop| drop.point() == point);
    let drop = drops.next()?;
    (drops.next().is_none()
        && drop.target() == UnitDropTarget::Temporary(at(source))
        && drop.value_origin() == operand.span()
        && !drop.is_conditional_temporary()
        && inputs.owned.iteration_cleanup_at(point).is_none()
        && !inputs
            .owned
            .borrow_results()
            .ends()
            .iter()
            .any(|end| end.point() == point)
        && !inputs
            .owned
            .conditional_receiver_drops()
            .iter()
            .any(|drop| drop.point() == point))
    .then_some((source, payload))
}

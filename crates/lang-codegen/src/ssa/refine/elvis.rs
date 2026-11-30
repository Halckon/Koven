//! Shared admission receipts for the supported Elvis shapes.
#[cfg(test)]
mod cleanup_work;
use super::{RefineBody, RefineInputs};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::{Expression, Item, Statement, VariableKind},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ExpressionCategory, NominalKind,
        ParameterMode, UnitCallTarget, UnitExpressionId, UnitTypeId, UnitTypeKind,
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

fn null_local_operand(
    inputs: &RefineInputs<'_>,
    left: ExpressionId,
    storage_free: impl FnOnce(UnitSymbolId) -> bool,
) -> bool {
    let Ok(node) = inputs.parsed.ast().expressions().get(left) else {
        return false;
    };
    let span = node.span();
    matches!(node.payload(), Expression::Name)
        && inputs
            .typed
            .expression_type(UnitExpressionId::new(inputs.source_unit, left))
            .is_some_and(|ty| is_null_only(inputs, ty))
        && inputs
            .references
            .get(&(span.start(), span.end()))
            .copied()
            .is_some_and(storage_free)
}

/// A known-null local cannot bypass a bare return.
pub(super) fn null_local_returns(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
    storage_free: impl FnOnce(UnitSymbolId) -> bool,
) -> bool {
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    inputs.typed.expression_falls_through(at(expression)) == Some(false)
        && inputs.typed.expression_falls_through(at(right)) == Some(false)
        && inputs
            .parsed
            .ast()
            .expressions()
            .get(right)
            .is_ok_and(|node| matches!(node.payload(), Expression::Return { value: None, .. }))
        && null_local_operand(inputs, left, storage_free)
}

/// Matches the frontend's RHS-only callable delivery. The concrete lambda,
/// not the result's abstract function type, defines the SSA representation.
pub(super) fn null_local_closure(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
    storage_free: impl FnOnce(UnitSymbolId) -> bool,
) -> Option<ExpressionId> {
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let ty = inputs.typed.expression_type(at(expression))?;
    if inputs.typed.expression_type(at(right)) != Some(ty)
        || !matches!(
            inputs.typed.types().get(ty),
            Some(UnitTypeKind::Function { .. })
        )
        || inputs.typed.expression_falls_through(at(expression)) != Some(true)
        || !null_local_operand(inputs, left, storage_free)
    {
        return None;
    }
    let mut root = right;
    loop {
        match inputs.parsed.ast().expressions().get(root).ok()?.payload() {
            Expression::Group { expression } => root = *expression,
            Expression::Lambda { .. } if inputs.callables.contains_key(&at(root)) => {
                return Some(root);
            }
            _ => return None,
        }
    }
}

/// Ordinary value and shared-borrow Int? parameters can provide a Copyable inline value.
pub(super) fn returning_scalar_parameter(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
) -> Option<UnitTypeId> {
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let ast = inputs.parsed.ast();
    let types = inputs.typed.types();
    let node = ast.expressions().get(left).ok()?;
    if !matches!(node.payload(), Expression::Name)
        || !matches!(
            ast.expressions().get(right).ok()?.payload(),
            Expression::Return { value: None, .. }
        )
        || types.get(inputs.return_type) != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        || inputs.typed.expression_falls_through(at(right)) != Some(false)
        || inputs.typed.expression_falls_through(at(expression)) != Some(true)
        || inputs.typed.non_null_use(at(left)).is_some()
    {
        return None;
    }
    let span = node.span();
    let symbol = inputs.references.get(&(span.start(), span.end()))?;
    if !inputs
        .parameters
        .iter()
        .zip(&inputs.modes)
        .any(|(parameter, mode)| {
            parameter == symbol && matches!(mode, ParameterMode::Value | ParameterMode::Borrow)
        })
    {
        return None;
    }
    let payload = inputs.typed.expression_type(at(expression))?;
    let wrapper = inputs.typed.expression_type(at(left))?;
    (types.get(payload) == Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        && types.get(wrapper) == Some(&UnitTypeKind::Nullable(payload))
        && inputs.typed.copyability(wrapper) == Copyability::Copyable)
        .then_some(payload)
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
    #[cfg(test)]
    cleanup_work::probe();
    let facts = inputs.owned.drops();
    let (rows, fallback) = match inputs.drop_index {
        Some(index) => (index.emission_rows(point, facts), &[][..]),
        None => (&[][..], facts),
    };
    let mut drops = rows
        .iter()
        .filter_map(|&row| facts.get(row))
        .chain(fallback)
        .filter(|drop| {
            let matched = drop.point() == point;
            #[cfg(test)]
            cleanup_work::visit(matched);
            matched
        });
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

/// Only a first immutable binding can take a named owned nullable parameter
/// into a normal RHS join. The existing RHS planning must retire the wrapper.
pub(super) fn named_owned_parameter_join(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
) -> Option<(UnitSymbolId, UnitTypeId)> {
    let RefineBody::Block(body) = inputs.body else {
        return None;
    };
    if inputs.receiver.is_some()
        || inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || !inputs.substitutions.is_empty()
        || inputs.constant_owned.is_some()
    {
        return None;
    }
    let ast = inputs.parsed.ast();
    let types = inputs.typed.types();
    if types.get(inputs.return_type) != Some(&UnitTypeKind::Builtin(BuiltinType::Unit)) {
        return None;
    }
    let at = |id| UnitExpressionId::new(inputs.source_unit, id);
    let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
        return None;
    };
    let [statement] = elements.as_slice() else {
        return None;
    };
    let Statement::LocalVariable { declaration } = ast.statements().get(*statement).ok()?.payload()
    else {
        return None;
    };
    if !matches!(ast.items().get(*declaration).ok()?.payload(),
        Item::Variable { kind: VariableKind::Val, initializer, .. } if *initializer == expression)
    {
        return None;
    }
    let operand = ast.expressions().get(left).ok()?;
    if !matches!(operand.payload(), Expression::Name)
        || !matches!(
            ast.expressions().get(right).ok()?.payload(),
            Expression::If {
                else_branch: Some(_),
                ..
            }
        )
        || inputs.typed.non_null_use(at(left)).is_some()
        || inputs.typed.expression_falls_through(at(right)) != Some(true)
    {
        return None;
    }
    let span = operand.span();
    let symbol = *inputs.references.get(&(span.start(), span.end()))?;
    let mut owned_parameters = inputs
        .parameters
        .iter()
        .zip(&inputs.modes)
        .filter_map(|(parameter, mode)| (*mode == ParameterMode::Value).then_some(*parameter));
    if owned_parameters.next() != Some(symbol)
        || owned_parameters.next().is_some()
        || inputs.modes.contains(&ParameterMode::Inout)
    {
        return None;
    }
    let payload = inputs.typed.expression_type(at(expression))?;
    let nullable = inputs.typed.expression_type(at(left))?;
    if types.get(nullable) != Some(&UnitTypeKind::Nullable(payload))
        || inputs.typed.expression_type(at(right)) != Some(payload)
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
    (arguments.is_empty()
        && inputs
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?
            .kind()
            == NominalKind::Class)
        .then_some((symbol, payload))
}

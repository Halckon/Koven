//! Shared source/ABI authentication for the separately sealed retained-root case.
use super::*;
use lang_frontend::{
    ownership_checking::{LoanKind, UnitLoanTarget, UnitRetainedConditionalAliasCleanup},
    parser::Statement,
    type_checking::{BuiltinType, ParameterMode, UnitCallTarget, UnitTypeKind},
};

pub(in crate::ssa::refine) struct RetainedShape {
    pub(in crate::ssa::refine) condition: ExpressionId,
    pub(in crate::ssa::refine) bodies: [StatementId; 2],
    pub(in crate::ssa::refine) scalar: ExpressionId,
    pub(in crate::ssa::refine) callback: ExpressionId,
}

pub(in crate::ssa::refine) fn retained_shape(
    inputs: &RefineInputs<'_>,
    scope: UnitStatementId,
    elements: &[StatementId],
    proof: &UnitRetainedConditionalAliasCleanup,
) -> Option<RetainedShape> {
    let (split, call) = proof.points();
    if proof.scope() != scope
        || proof.callback_slot() > 1
        || !proof.ordered_statements().eq(elements
            .iter()
            .copied()
            .map(|s| UnitStatementId::new(inputs.source_unit, s)))
        || [split, call]
            .iter()
            .any(|id| id.source_unit() != inputs.source_unit)
        || proof.bindings().0 != proof.bindings().1
    {
        return None;
    }
    let ast = inputs.parsed.ast();
    let expr = |id| ast.expressions().get(id).ok().map(|node| node.payload());
    let (condition, bodies) = alias_if(expr(split.expression())?)?;
    let descriptor = inputs.typed.call(call)?;
    let [first, second] = descriptor.arguments() else {
        return None;
    };
    let (scalar, callback) = match proof.callback_slot() {
        0 => (second, first),
        1 => (first, second),
        _ => return None,
    };
    if !matches!(
        descriptor.target(),
        UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
    ) || descriptor.receiver().is_some()
        || descriptor.aborts()
        || descriptor.borrow_return().is_some()
        || !matches!(
            inputs.typed.types().get(descriptor.return_type()),
            Some(UnitTypeKind::Builtin(BuiltinType::Unit))
        )
        || [first, second].into_iter().enumerate().any(|(slot, arg)| {
            arg.mode() != ParameterMode::Borrow
                || arg.argument_index() != slot
                || arg.parameter_index() != slot
                || arg.crosses_thread()
        })
        || !matches!(
            inputs.typed.types().get(scalar.parameter_type()),
            Some(UnitTypeKind::Builtin(BuiltinType::Int))
        )
        || !matches!(inputs.typed.types().get(callback.parameter_type()), Some(UnitTypeKind::Function { parameters, return_type, .. }) if parameters.is_empty() && inputs.typed.types().get(*return_type) == Some(&UnitTypeKind::Builtin(BuiltinType::Unit)))
    {
        return None;
    }
    let Statement::Expression { expression } = ast
        .statements()
        .get(proof.call_statement().statement())
        .ok()?
        .payload()
    else {
        return None;
    };
    if *expression != call.expression() {
        return None;
    }
    let Expression::Call { arguments, .. } = expr(call.expression())? else {
        return None;
    };
    let [first, second] = arguments.as_slice() else {
        return None;
    };
    let (scalar, callback) = match proof.callback_slot() {
        0 if arguments
            .iter()
            .all(|arg| arg.named_prefix.is_none() && arg.mode_marker.is_none()) =>
        {
            (second, first)
        }
        1 => (first, second),
        _ => return None,
    };
    let scalar = scalar.value;
    let callback = callback.value;
    let loan = proof.view_end();
    let scalar_loan = proof.scalar_loan();
    if !matches!(expr(scalar)?, Expression::Name)
        || !matches!(expr(callback)?, Expression::Name)
        || loan.call() != call
        || loan.argument() != UnitExpressionId::new(inputs.source_unit, callback)
        || loan.kind() != LoanKind::Shared
        || !matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == proof.bindings().1)
        || scalar_loan.call() != call
        || scalar_loan.argument() != UnitExpressionId::new(inputs.source_unit, scalar)
        || scalar_loan.kind() != LoanKind::Shared
        || !matches!(scalar_loan.target(), UnitLoanTarget::Place(place) if place.is_root())
    {
        return None;
    }
    // The duplicated middle is an original, normally completing print, not a
    // generic CFG or effectful call expansion. The ordinary statement path
    // still lowers its interpolation and retires its actual temporaries.
    let [middle] = proof.between() else {
        return None;
    };
    let Statement::Expression { expression } =
        ast.statements().get(middle.statement()).ok()?.payload()
    else {
        return None;
    };
    let middle = UnitExpressionId::new(inputs.source_unit, *expression);
    if !inputs
        .typed
        .call(middle)
        .is_some_and(|call| call.prints_line() && !call.aborts() && call.receiver().is_none())
        || inputs.typed.expression_falls_through(middle) != Some(true)
    {
        return None;
    }
    Some(RetainedShape {
        condition,
        bodies,
        scalar,
        callback,
    })
}

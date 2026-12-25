//! Shared source/ABI authentication for the separately sealed retained-root case.
use super::*;
use lang_frontend::{
    ownership_checking::{
        LoanKind, UnitLoanFact, UnitLoanTarget, UnitRetainedConditionalAliasCleanup,
    },
    parser::{IntegerLiteralKind, LiteralKind, Statement},
    type_checking::{BuiltinType, ParameterMode, UnitCallTarget, UnitCallableTarget, UnitTypeKind},
};

pub(in crate::ssa::refine) struct RetainedShape {
    pub(in crate::ssa::refine) condition: ExpressionId,
    pub(in crate::ssa::refine) bodies: [StatementId; 2],
    pub(in crate::ssa::refine) terminal: RetainedCallShape,
    pub(in crate::ssa::refine) first: Option<(RetainedCallShape, UnitStatementId)>,
}

#[derive(Clone, Copy)]
pub(in crate::ssa::refine) struct RetainedCallShape {
    pub(in crate::ssa::refine) call: UnitExpressionId,
    pub(in crate::ssa::refine) scalar: ExpressionId,
    pub(in crate::ssa::refine) callback: ExpressionId,
    pub(in crate::ssa::refine) callback_slot: usize,
    pub(in crate::ssa::refine) scalar_root: Option<lang_frontend::name_resolution::UnitSymbolId>,
}

pub(in crate::ssa::refine) fn retained_shape(
    inputs: &RefineInputs<'_>,
    scope: UnitStatementId,
    elements: &[StatementId],
    proof: &UnitRetainedConditionalAliasCleanup,
) -> Option<RetainedShape> {
    let (split, call) = proof.points();
    if proof.scope() != scope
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
    let (condition, bodies) = alias_if(ast.expressions().get(split.expression()).ok()?.payload())?;
    let first = if let Some(site) = proof.first_call() {
        if site.call() == call
            || site.statement() == proof.call_statement()
            || site.callback_slot() != 1
            || site.callback_slot() != proof.callback_slot()
            || !same_direct_consumer(inputs, site.call(), call)
            || !retained_print(inputs, site.following_print())
            || !literal_print(inputs, site.following_print())
        {
            return None;
        }
        Some((
            retained_call_shape(
                inputs,
                proof,
                (site.call(), site.statement(), site.callback_slot()),
                site.view_end(),
                site.scalar_loan(),
                false,
            )?,
            site.following_print(),
        ))
    } else {
        None
    };
    let terminal = retained_call_shape(
        inputs,
        proof,
        (call, proof.call_statement(), proof.callback_slot()),
        proof.view_end(),
        proof.scalar_loan(),
        first.is_some(),
    )?;
    let [middle] = proof.between() else {
        return None;
    };
    retained_print(inputs, *middle).then_some(RetainedShape {
        condition,
        bodies,
        terminal,
        first,
    })
}

// The two-site slice is only one ordinary nongeneric consumer used twice,
// not two independently inferred view ABIs or an arbitrary call graph.
fn same_direct_consumer(
    inputs: &RefineInputs<'_>,
    first: UnitExpressionId,
    last: UnitExpressionId,
) -> bool {
    let Some(first_call) = inputs.typed.call(first) else {
        return false;
    };
    let UnitCallTarget::Declaration(declaration) = first_call.target() else {
        return false;
    };
    [first, last].into_iter().all(|call| {
        let Some(typed) = inputs.typed.call(call) else {
            return false;
        };
        let Some(site) = inputs.source_plan.call_site(inputs.source_token, call) else {
            return false;
        };
        let Some(key) = site.dispatch_key() else {
            return false;
        };
        let Ok(node) = inputs.parsed.ast().expressions().get(call.expression()) else {
            return false;
        };
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = node.payload()
        else {
            return false;
        };
        call.source_unit() == inputs.source_unit
            && typed.target() == UnitCallTarget::Declaration(declaration)
            && typed.instance().type_arguments().is_empty()
            && type_arguments.is_empty()
            && arguments
                .iter()
                .all(|arg| arg.named_prefix.is_none() && arg.mode_marker.is_none())
            && !key.is_specialized()
            && site.delegation().is_empty()
            && key.target() == UnitCallableTarget::Declaration(declaration)
            && inputs.function_ids.contains_key(key)
            && inputs.typed.expression_falls_through(call) == Some(true)
            && inputs.owned.call_may_dispatch(call) == Some(true)
    })
}

fn literal_print(inputs: &RefineInputs<'_>, statement: UnitStatementId) -> bool {
    let ast = inputs.parsed.ast();
    let Ok(node) = ast.statements().get(statement.statement()) else {
        return false;
    };
    let Statement::Expression { expression } = node.payload() else {
        return false;
    };
    let Ok(call) = ast.expressions().get(*expression) else {
        return false;
    };
    let Expression::Call { arguments, .. } = call.payload() else {
        return false;
    };
    let [argument] = arguments.as_slice() else {
        return false;
    };
    ast.expressions().get(argument.value).is_ok_and(|node| matches!(node.payload(), Expression::String { parts } if parts.iter().all(|part| matches!(part, lang_frontend::parser::StringPart::Text(_)))))
}

fn retained_call_shape(
    inputs: &RefineInputs<'_>,
    proof: &UnitRetainedConditionalAliasCleanup,
    (call, statement, callback_slot): (UnitExpressionId, UnitStatementId, usize),
    loan: &UnitLoanFact,
    scalar_loan: &UnitLoanFact,
    temporary_scalar: bool,
) -> Option<RetainedCallShape> {
    if call.source_unit() != inputs.source_unit || statement.source_unit() != inputs.source_unit {
        return None;
    }
    let ast = inputs.parsed.ast();
    let expr = |id| ast.expressions().get(id).ok().map(|node| node.payload());
    let descriptor = inputs.typed.call(call)?;
    let [first, second] = descriptor.arguments() else {
        return None;
    };
    let (scalar, callback) = match callback_slot {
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
    let Statement::Expression { expression } =
        ast.statements().get(statement.statement()).ok()?.payload()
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
    let (scalar, callback) = match callback_slot {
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
    let scalar_root = match scalar_loan.target() {
        UnitLoanTarget::Place(place)
            if !temporary_scalar
                && place.is_root()
                && matches!(expr(scalar)?, Expression::Name) =>
        {
            Some(place.root())
        }
        UnitLoanTarget::Temporary(id)
            if temporary_scalar
                && *id == UnitExpressionId::new(inputs.source_unit, scalar)
                && matches!(
                    expr(scalar)?,
                    Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
                ) =>
        {
            None
        }
        _ => return None,
    };
    let scalar_id = UnitExpressionId::new(inputs.source_unit, scalar);
    let callback_id = UnitExpressionId::new(inputs.source_unit, callback);
    let facts = inputs.owned.loans();
    let index = inputs.drop_index?;
    if !matches!(expr(callback)?, Expression::Name)
        || loan.call() != call
        || loan.argument() != callback_id
        || loan.kind() != LoanKind::Shared
        || !matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == proof.bindings().1)
        || scalar_loan.call() != call
        || scalar_loan.argument() != scalar_id
        || scalar_loan.kind() != LoanKind::Shared
        || inputs
            .typed
            .types()
            .get(inputs.typed.expression_type(scalar_id)?)
            != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        || index.call_loan_count(call, facts) != 2
        || index.exact_call_loan(call, callback_id, facts) != Some(loan)
        || index.exact_call_loan(call, scalar_id, facts) != Some(scalar_loan)
    {
        return None;
    }
    Some(RetainedCallShape {
        call,
        scalar,
        callback,
        callback_slot,
        scalar_root,
    })
}

fn retained_print(inputs: &RefineInputs<'_>, statement: UnitStatementId) -> bool {
    if statement.source_unit() != inputs.source_unit {
        return false;
    }
    let ast = inputs.parsed.ast();
    let Ok(node) = ast.statements().get(statement.statement()) else {
        return false;
    };
    let Statement::Expression { expression } = node.payload() else {
        return false;
    };
    let middle = UnitExpressionId::new(inputs.source_unit, *expression);
    inputs
        .typed
        .call(middle)
        .is_some_and(|call| call.prints_line() && !call.aborts() && call.receiver().is_none())
        && inputs.typed.expression_falls_through(middle) == Some(true)
}

//! Admit the final clear only with a genuine same-generation observation retirement.
#[path = "read_then_clear/fresh_guard.rs"]
mod fresh_guard;
use super::*;
pub(in crate::ssa::refine) use fresh_guard::static_output;
use lang_frontend::{
    ownership_checking::{LoanKind as SourceLoanKind, UnitDropTarget},
    type_checking::{CallableResultSource, UnitCallTarget, UnitCallableTarget},
};

pub(in crate::ssa::refine) fn owned_class_observe_then_clear_target(
    inputs: &RefineInputs<'_>,
    plan: &UnitNullableWhenOwnershipPlan,
) -> Option<UnitExpressionId> {
    let desc = plan.descriptor();
    let root = desc.stable_symbol()?;
    let inner = inputs.concrete(desc.inner_type())?;
    let typed = inputs.typed;
    let control = desc.expression();
    if control.source_unit() != inputs.source_unit
        || root.source_unit() != inputs.source_unit
        || desc.source_category() != NullableWhenSubjectCategory::OwnedRoot
        || typed.is_resource_type(inner) != Some(false)
        || !matches!(typed.types().get(inner), Some(UnitTypeKind::Nominal { declaration, arguments })
            if arguments.is_empty() && typed.signatures().declaration(*declaration)
                .and_then(|entry| entry.nominal()).is_some_and(|nominal| nominal.kind() == NominalKind::Class))
    {
        return None;
    }
    let [null_arm, arm] = desc.entries() else {
        return None;
    };
    if !null_arm.falls_through() || !arm.falls_through() {
        return None;
    }
    let [read] = plan.uses() else {
        return None;
    };
    let ([observe, clear], tail) = direct_arm(inputs, arm.body())?;
    let id = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let ast = inputs.parsed.ast();
    let call_node = ast.expressions().get(observe).ok()?;
    let Expression::Call {
        callee,
        arguments,
        type_arguments,
        ..
    } = call_node.payload()
    else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    let operand = id(argument.value);
    let call_id = id(observe);
    let call = typed.call(call_id)?;
    let UnitCallTarget::Declaration(observer) = call.target() else {
        return None;
    };
    let [formal] = call.arguments() else {
        return None;
    };
    let site = inputs.source_plan.call_site(inputs.source_token, call_id)?;
    let dispatch = site.dispatch_key()?;
    if !matches!(
        ast.expressions().get(*callee).ok()?.payload(),
        Expression::Name
    ) || !matches!(
        ast.expressions().get(argument.value).ok()?.payload(),
        Expression::Name
    ) || argument.mode_marker.is_some()
        || argument.named_prefix.is_some()
        || !type_arguments.is_empty()
        || !call.instance().type_arguments().is_empty()
        || call.receiver().is_some()
        || call.aborts()
        || call.result_source() != CallableResultSource::Owned
        || typed.expression_falls_through(call_id) != Some(true)
        || typed.types().get(call.return_type()) != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        || formal.mode() != ParameterMode::Borrow
        || formal.argument_index() != 0
        || formal.parameter_index() != 0
        || formal.crosses_thread()
        || inputs.concrete(formal.parameter_type()) != Some(inner)
        || !site.delegation().is_empty()
        || dispatch.target() != UnitCallableTarget::Declaration(observer)
        || !inputs.function_ids.contains_key(dispatch)
        || read.kind() != UnitNullableWhenUseKind::Observe
        || read.call() != call_id
        || read.argument() != operand
        || read.reference() != operand
    {
        return None;
    }

    let clear_node = ast.expressions().get(clear).ok()?;
    let Expression::Assignment {
        operator: AssignmentOperator::Assign,
        target,
        value,
        ..
    } = clear_node.payload()
    else {
        return None;
    };
    let target_node = ast.expressions().get(*target).ok()?;
    let mut witnesses = inputs.nullable_when_uses(control);
    let first = *witnesses.next()?;
    let second = *witnesses.next()?;
    if witnesses.next().is_some() {
        return None;
    }
    let write = match (first == read.witness(), second == read.witness()) {
        (true, false) => second,
        (false, true) => first,
        _ => return None,
    };
    let generation = desc.source_generation()?;
    let witnessed = |fact: UnitNullableWhenUseWitness, reference| {
        fact.control() == control
            && fact.reference() == reference
            && fact.expression() == reference
            && fact.subject() == desc.subject()
            && fact.entry_index() == 1
            && fact.body() == arm.body()
            && fact.symbol() == root
            && fact.source_generation() == generation
    };
    if !witnessed(read.witness(), operand)
        || !witnessed(write, id(*target))
        || !matches!(target_node.payload(), Expression::Name)
        || inputs
            .references
            .get(&(target_node.span().start(), target_node.span().end()))
            != Some(&root)
        || !matches!(
            ast.expressions().get(*value).ok()?.payload(),
            Expression::Literal(LiteralKind::Null)
        )
        || typed.expression_type(id(*value)) != Some(desc.nullable_type())
        || call_node.span().end() > clear_node.span().start()
    {
        return None;
    }
    let loan = read.loan()?;
    if loan.kind() != SourceLoanKind::Shared
        || loan.call() != call_id
        || loan.argument() != operand
        || !matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == root)
    {
        return None;
    }
    let index = inputs.drop_index?;
    let assignment = index.indexed_assignment(id(clear), typed.assignments())?;
    if assignment.target() != id(*target)
        || assignment.value() != id(*value)
        || assignment.operator() != AssignmentOperator::Assign
        || assignment.target_type() != desc.nullable_type()
        || !assignment.falls_through()
    {
        return None;
    }

    let point = UnitDropPoint::CallReturn(call_id);
    let ends = inputs.owned.direct_call_loan_ends();
    let [end] = index.direct_call_end_rows(point, ends) else {
        return None;
    };
    let end = ends.get(*end)?;
    if end.point() != point || end.loan() != loan {
        return None;
    }

    // Rows preserve the point-local ordinals used by the actual end record.
    let drops = inputs.owned.drops();
    let named_at = |point| {
        let mut rows = index
            .emission_rows(point, drops)
            .iter()
            .enumerate()
            .filter_map(|(ordinal, &row)| {
                let drop = drops.get(row)?;
                (drop.point() == point && drop.target() == UnitDropTarget::Named(root))
                    .then_some((ordinal, drop.value_origin()))
            });
        let selected = rows.next()?;
        rows.next().is_none().then_some(selected)
    };
    let (ordinal, origin) = named_at(point)?;
    let (_, null_origin) = named_at(UnitDropPoint::BranchExit { control, branch: 0 })?;
    if end.preceding_drops() > ordinal
        || origin != null_origin
        || origin.source_id() != call_node.span().source_id()
        || origin.end() > call_node.span().start()
    {
        return None;
    }
    if let Some(tail) = tail {
        fresh_guard::check(inputs, desc, observer, root, control, &tail)?;
    }
    Some(id(*target))
}

struct FreshClearTail {
    prefix: Vec<(UnitStatementId, ExpressionId)>,
    guard: ExpressionId,
    suffix: Vec<ExpressionId>,
}

type ClearArm = ([ExpressionId; 2], Option<FreshClearTail>);

fn direct_arm(inputs: &RefineInputs<'_>, body: UnitStatementId) -> Option<ClearArm> {
    let ast = inputs.parsed.ast();
    let statements = ast.statements();
    let Statement::ControlBody { elements } = statements.get(body.statement()).ok()?.payload()
    else {
        return None;
    };
    let expression = |statement| match statements.get(statement).ok()?.payload() {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let [read, write, rest @ ..] = elements.as_slice() else {
        return None;
    };
    let first = [expression(*read)?, expression(*write)?];
    if rest.is_empty() {
        return Some((first, None));
    }
    let tail = rest
        .iter()
        .copied()
        .map(expression)
        .collect::<Option<Vec<_>>>()?;
    let guard_at = tail.iter().position(|&expr| {
        ast.expressions()
            .get(expr)
            .is_ok_and(|node| matches!(node.payload(), Expression::If { .. }))
    })?;
    let (prefix, branch) = tail.split_at(guard_at);
    let (guard, suffix) = branch.split_first()?;
    // Keep the existing required explicit tail. Anything else (including an
    // additional control transfer) must not stand in for a static effect.
    (!suffix.is_empty()).then(|| {
        (
            first,
            Some(FreshClearTail {
                prefix: rest[..guard_at]
                    .iter()
                    .zip(prefix)
                    .map(|(&stmt, &expr)| (UnitStatementId::new(inputs.source_unit, stmt), expr))
                    .collect(),
                guard: *guard,
                suffix: suffix.to_vec(),
            }),
        )
    })
}

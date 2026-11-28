//! Named rotating-scope lowering; phase state carries physical holder and loan identities.
use super::*;
use lang_frontend::ownership_checking::{UnitIterationExitKind as Exit, UnitRotationBody};
mod carriers;
pub(in crate::ssa) mod conditional_break;
mod context;
mod delivery;
pub(in crate::ssa) mod direct_shared;
pub(in crate::ssa) mod nullable_recurrence;
use context::NamedBuilder;
pub(in crate::ssa) use context::NamedInputs;
mod exits;
mod thunks;
pub(in crate::ssa) use thunks::ThunkRole;
pub(in crate::ssa::refine) use thunks::build_named_thunk;

#[derive(Clone, Copy)]
struct Request {
    providers: [UnitStatementId; 2],
    assignments: [UnitExpressionId; 2],
    bindings: [UnitSymbolId; 3],
}

impl Request {
    fn new(plan: &UnitRotationBody) -> Self {
        Self {
            providers: plan
                .providers()
                .map(|provider| provider.descriptor().statement()),
            assignments: plan.scope().2,
            bindings: plan.bindings(),
        }
    }
}

pub(in crate::ssa::refine) fn checked_rotation_builder_body(
    inputs: &NamedInputs<'_>,
    entities: &[crate::ssa::model::EntityId],
    types: &RefineTypes<'_>,
    plan: &UnitRotationBody,
    variants: [&crate::ssa::refine::RefineCallable; 3],
) -> Result<RefinedBody, LoweringError> {
    let unsupported = || error(LoweringErrorKind::UnsupportedNode, inputs.span);
    let scope = inputs.scope;
    let ast = inputs.parsed.ast();
    let Statement::Block { elements } = ast
        .statements()
        .get(scope)
        .map_err(|_| unsupported())?
        .payload()
    else {
        return Err(unsupported());
    };
    let [backing, first, second, rotating, _, independent, _] = elements.as_slice() else {
        return Err(unsupported());
    };
    let request = Request::new(plan);
    let [template, independent_plan] = plan.providers();
    let [authoritative_fallthrough, _] = template.exits() else {
        return Err(unsupported());
    };
    if plan.scope().0 != UnitStatementId::new(inputs.source_unit, scope)
        || independent_plan.descriptor().statement() != request.providers[1]
        || request.providers.map(|id| id.source_unit()) != [inputs.source_unit; 2]
        || request.providers.map(|id| id.statement()) != [*rotating, *independent]
        || template.descriptor().statement() != request.providers[0]
    {
        return Err(unsupported());
    }
    let mut builder = NamedBuilder::new(inputs, types);
    builder.bind_parameters(entities)?;
    builder.prelude(plan, [*backing, *first, *second])?;
    let first = builder.rotation_guarded_first(template, *rotating)?;
    let [current_name, previous_name, backing_name] = request.bindings;
    let backing_zero = builder.bindings[&backing_name];
    let zero = ExitRole {
        block: first.zero,
        source_loan: first.protecting,
        backing: backing_zero,
        holders: [
            builder.bindings[&current_name],
            builder.bindings[&previous_name],
        ],
        children: [None, None],
    };
    let first_commit = builder.rotation_first_holder(
        request,
        Retirement::Initial(plan.initial_retirement()),
        authoritative_fallthrough,
        first.element,
        first.source_body,
    )?;
    let second = builder.rotation_guarded_second(
        first,
        [
            first_commit.backing,
            first_commit.previous,
            first_commit.current,
            first_commit.child,
        ],
        None,
    )?;
    let one = ExitRole {
        block: second.zero,
        source_loan: second.protecting,
        backing: first_commit.backing,
        holders: [first_commit.current, first_commit.previous],
        children: [Some(first_commit.child), None],
    };
    let second_commit = builder.rotation_first_holder(
        request,
        Retirement::Second(first_commit),
        authoritative_fallthrough,
        second.element,
        second.source_body,
    )?;
    if second_commit.previous == second_commit.current
        || second_commit.previous_child.is_none()
        || second_commit.previous_child == Some(second_commit.child)
    {
        return Err(unsupported());
    }
    let previous_child = second_commit.previous_child.ok_or_else(unsupported)?;
    let backing = second_commit.backing;
    let (steady, cursor, roles) = builder.rotation_guarded_steady(
        second,
        [
            backing,
            second_commit.previous,
            previous_child,
            second_commit.current,
            second_commit.child,
        ],
    )?;
    let [older, older_child, current, child] = roles;
    if older_child == child || roles.contains(&steady.protecting) {
        return Err(unsupported());
    }
    let [first_name, second_name, _] = request.bindings;
    builder.bindings.insert(first_name, current);
    builder.bindings.insert(second_name, older);
    let committed = builder.rotation_first_holder(
        request,
        Retirement::Steady(Commit {
            backing,
            previous: older,
            previous_child: Some(older_child),
            current,
            child,
        }),
        authoritative_fallthrough,
        steady.element,
        steady.source_body,
    )?;
    let outgoing = [
        committed.previous,
        committed.previous_child.ok_or_else(unsupported)?,
        committed.current,
        committed.child,
    ];
    if outgoing[1] != child || outgoing.contains(&older_child) || outgoing[1] == outgoing[3] {
        return Err(unsupported());
    }
    // Same-root children have equal types. Authenticate their positions
    // against the actual installed/relocated holder pair, not their type.
    let corresponds = |[old, old_child, fresh, fresh_child]: [Slot; 4]| {
        [old, fresh] == [committed.previous, committed.current]
            && Some(old_child) == committed.previous_child
            && fresh_child == committed.child
    };
    if !corresponds(outgoing) {
        return Err(unsupported());
    }
    let many = ExitRole {
        block: steady.zero,
        source_loan: steady.protecting,
        backing,
        holders: [current, older],
        children: [Some(child), Some(older_child)],
    };
    builder.rotation_close_backedge(steady, cursor, roles, outgoing)?;
    let join = builder.body.block();
    for (ordinal, (role, variant)) in [zero, one, many].into_iter().zip(variants).enumerate() {
        builder.rotation_exhausted_wrapper(
            request,
            plan,
            *independent,
            ordinal,
            role,
            variant,
            join,
        )?;
    }
    builder.enter(join);
    builder.terminate(RTerm::Return(None), inputs.span)?;
    Ok(builder.body)
}

struct Commit {
    backing: Slot,
    previous: Slot,
    previous_child: Option<Slot>,
    current: Slot,
    child: Slot,
}

enum Retirement {
    Initial(lang_frontend::ownership_checking::UnitDropFact),
    // Exact first result proves old second is still thin and has no child.
    // The original retirement row is never used for this phase.
    Second(Commit),
    Steady(Commit),
}

struct ExitRole {
    block: BlockRef,
    source_loan: Slot,
    backing: Slot,
    holders: [Slot; 2],
    children: [Option<Slot>; 2],
}

pub(in crate::ssa) mod nested_scope;

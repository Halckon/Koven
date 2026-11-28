//! Exact named DirectShared experiment, with separate initial and steady roles.
use super::*;
use crate::ssa::{model::LoanKind, refine::body::holder_child::HolderChild};
use lang_frontend::{
    name_resolution::DeclarationId,
    ownership_checking::{
        UnitDirectSharedDeclaration, UnitDropTarget, UnitIterationCleanupAction as Action,
    },
    type_checking::UnitItemId,
};

pub(in crate::ssa) fn emit_direct_shared(
    inputs: &NamedInputs<'_>,
    types: &RefineTypes<'_>,
    receipt: &UnitDirectSharedDeclaration,
    item: UnitItemId,
    owner: DeclarationId,
    function: &mut crate::ssa::model::Function,
) -> Result<(), LoweringError> {
    let at = inputs.span;
    let missing = || error(LoweringErrorKind::MissingFact, at);
    let ([initial, fresh], [xs, ys], provider) = receipt
        .authenticated_identity(inputs.typed, item, owner)
        .ok_or_else(missing)?;
    let template = receipt
        .provider(inputs.typed, item, owner)
        .ok_or_else(missing)?;
    let (first, element_end, [zero, nonzero]) = receipt
        .actions(inputs.typed, item, owner)
        .ok_or_else(missing)?;
    let [assign, rhs_id, terminal] = receipt
        .expressions(inputs.typed, item, owner)
        .ok_or_else(missing)?;
    if inputs
        .typed
        .assignment(assign)
        .is_none_or(|assignment| assignment.value() != rhs_id)
        || zero[3..]
            .iter()
            .any(|(point, _)| *point != UnitDropPoint::CallReturn(terminal))
    {
        return Err(missing());
    }
    let [x_param, y_param, source] = inputs.parameters else {
        return Err(missing());
    };
    if [*x_param, *y_param] != [xs, ys]
        || !matches!(template.source(), Some(lang_frontend::ownership_checking::UnitLoanTarget::Place(place))
             if place.is_root() && place.root() == *source)
    {
        return Err(missing());
    }
    let mut builder = NamedBuilder::new(inputs, types);
    for (symbol, borrowed) in [(xs, false), (ys, false), (*source, true)] {
        let ty = builder.ssa_type(inputs.typed.symbol_type(symbol).ok_or_else(missing)?, at)?;
        let (entity, bindings) = if borrowed {
            (
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: ty,
                },
                &mut builder.borrowed,
            )
        } else {
            (EntityType::Value(ty), &mut builder.bindings)
        };
        let slot = builder.body.slot(entity);
        builder.body.parameters.push(slot);
        bindings.insert(symbol, slot);
    }
    let old_root = builder.bindings[&xs];
    let new_root = builder.bindings[&ys];
    let make = |builder: &mut NamedBuilder<'_>,
                id: UnitExpressionId,
                root: Slot|
     -> Result<HolderChild, LoweringError> {
        let layout = inputs.callables.get(&id).ok_or_else(missing)?;
        let (_, span) = builder.node(id.expression())?;
        let block = builder.current(span)?;
        let start = builder.body.blocks[block.0].statements.len();
        let formed = builder.form_callable(id.expression(), span)?;
        let pair = HolderChild::from_direct_formation(
            &builder.body.blocks[block.0].statements[start..],
            root,
            formed,
            (layout.callable, layout.thunk),
        )
        .ok_or_else(missing)?;
        if builder.temporaries.remove(&id) != Some(formed) {
            return Err(missing());
        }
        Ok(pair)
    };
    let initial_pair = make(&mut builder, initial, old_root)?;
    let [old, old_child] = initial_pair.slots();
    let guard = builder.rotation_guarded_first(template, provider.statement())?;
    let (rhs, end_old) = &first[0];
    if *rhs != UnitDropPoint::AfterExpression(rhs_id)
        || !matches!(end_old, Action::EndCaptureLoan { closure, source }
        if *closure == initial && *source == lang_frontend::ownership_checking::UnitClosureCaptureSource::Symbol(xs))
        || !matches!(&first[1], (p, Action::Drop(fact)) if p == rhs && matches!(fact.target(), UnitDropTarget::Named(_)))
        || !matches!(&first[2], (p, Action::Drop(fact)) if p == rhs && fact.target() == UnitDropTarget::Named(xs))
        || element_end
            != &(
                UnitDropPoint::AfterStatement(UnitStatementId::new(
                    inputs.source_unit,
                    guard.source_body,
                )),
                Action::EndElement(provider),
            )
    {
        return Err(missing());
    }
    let first_fresh = make(&mut builder, fresh, new_root)?;
    let [first_holder, first_child] = first_fresh.slots();
    if old == first_holder || [old_child, guard.element, guard.protecting].contains(&first_child) {
        return Err(missing());
    }
    let yes = builder.current(at)?;
    // These pins include values defined in the preheader. Folding the
    // guard into it would turn those pins into upward-exposed uses at
    // the function entry, before their actual closure/loan definitions.
    builder.body.blocks[guard.header.0].preserve_header = true;
    for block in [guard.header, yes, guard.zero] {
        builder.body.blocks[block.0].pinned.extend([
            old,
            old_child,
            old_root,
            new_root,
            guard.protecting,
        ]);
    }
    let rhs_span = builder.node(rhs_id.expression())?.1;
    builder.push(ROp::Drop { owner: old }, vec![], rhs_span)?;
    builder.push(ROp::Drop { owner: old_root }, vec![], rhs_span)?;
    builder.push(
        ROp::BorrowEnd {
            loan: guard.element,
        },
        vec![],
        at,
    )?;
    let current = first_fresh
        .reserve_like(&mut builder.body)
        .ok_or_else(missing)?;
    let install = |b: &mut NamedBuilder<'_>, pair: HolderChild| {
        for (source, target) in pair.aliases_to(current, &b.body).ok_or_else(missing)? {
            b.push(ROp::Alias { source }, vec![target], rhs_span)?;
        }
        Ok::<(), LoweringError>(())
    };
    install(&mut builder, first_fresh)?;
    let [current_holder, current_child] = current.slots();
    let first_zero = guard.zero;
    let protecting = guard.protecting;
    let steady =
        builder.rotation_guarded_second(guard, [new_root, current_holder, current_child])?;
    let renewed = make(&mut builder, fresh, new_root)?;
    let [renewed_holder, renewed_child] = renewed.slots();
    if [first_holder, current_holder].contains(&renewed_holder)
        || [
            first_child,
            current_child,
            steady.element,
            steady.protecting,
        ]
        .contains(&renewed_child)
    {
        return Err(missing());
    }
    // This is the subsequent physical replacement, not a second use of
    // the first xs retirement receipt. The same qualified normal Assign
    // produced a fresh ys capture while current remains independently live.
    builder.push(
        ROp::Drop {
            owner: current_holder,
        },
        vec![],
        rhs_span,
    )?;
    install(&mut builder, renewed)?;
    builder.push(
        ROp::BorrowEnd {
            loan: steady.element,
        },
        vec![],
        at,
    )?;
    builder.advance_rotation_cursor(steady.cursor, steady.cursor, steady.int_ty, at)?;
    builder.goto(steady.header, at)?;

    let exit = UnitDropPoint::LoopExit(provider);
    let terminal_point = UnitDropPoint::CallReturn(terminal);
    let (_, call_span) = builder.node(terminal.expression())?;
    let owned_holder = match &first[1].1 {
        Action::Drop(fact) => fact.target(),
        _ => return Err(missing()),
    };
    for (block, source_loan, rows, pair, root, symbol, form, skip) in [
        (
            first_zero,
            protecting,
            zero,
            initial_pair,
            old_root,
            xs,
            initial,
            Some(new_root),
        ),
        (
            steady.zero,
            steady.protecting,
            nonzero,
            current,
            new_root,
            ys,
            fresh,
            None,
        ),
    ] {
        let [finish, end, other @ ..] = rows else {
            return Err(missing());
        };
        if *finish != (exit, Action::FinishProvider(provider))
            || *end != (exit, Action::EndSource(provider))
        {
            return Err(missing());
        }
        let [holder, _child] = pair.slots();
        builder.enter(block);
        builder.push(ROp::BorrowEnd { loan: source_loan }, vec![], at)?;
        let rest = if let Some(value) = skip {
            let [(point, Action::Drop(unused)), rest @ ..] = other else {
                return Err(missing());
            };
            if *point != exit || unused.target() != UnitDropTarget::Named(ys) {
                return Err(missing());
            }
            builder.push(ROp::Drop { owner: value }, vec![], at)?;
            rest
        } else {
            other
        };
        let [
            child,
            (holder_at, Action::Drop(holder_drop)),
            (root_at, Action::Drop(root_drop)),
        ] = rest
        else {
            return Err(missing());
        };
        if *child
            != (
                terminal_point,
                Action::EndCaptureLoan {
                    closure: form,
                    source: lang_frontend::ownership_checking::UnitClosureCaptureSource::Symbol(
                        symbol,
                    ),
                },
            )
            || *holder_at != terminal_point
            || *root_at != terminal_point
            || holder_drop.target() != owned_holder
            || root_drop.target() != UnitDropTarget::Named(symbol)
        {
            return Err(missing());
        }
        builder.push(
            ROp::CallableInvoke {
                callable: holder,
                arguments: vec![],
            },
            vec![],
            call_span,
        )?;
        // Dropping the holder retires its contained child; no stand-alone child End.
        builder.push(ROp::Drop { owner: holder }, vec![], call_span)?;
        builder.push(ROp::Drop { owner: root }, vec![], call_span)?;
        builder.terminate(RTerm::Return(None), call_span)?;
    }
    let entry = function.entry_block().ok_or_else(missing)?;
    let entities = function
        .block(entry)
        .ok_or_else(missing)?
        .parameters
        .clone();
    if !matches!(
        entities.as_slice(),
        [
            crate::ssa::model::EntityId::Value(_),
            crate::ssa::model::EntityId::Value(_),
            crate::ssa::model::EntityId::Loan(_)
        ]
    ) {
        return Err(missing());
    }
    crate::ssa::refine::emit::emit(&builder.body, function, entry, &entities, at)
}

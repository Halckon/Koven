//! Named direct Shared replacement with independent initial, steady and bypass paths.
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
    let outer = receipt.outer_skip(inputs.typed, item, owner);
    let (x_param, y_param, flag, source) = match (inputs.parameters, outer) {
        ([x, y, source], None) => (*x, *y, None, *source),
        ([x, y, flag, source], Some((_, expected, _))) if *flag == expected => {
            (*x, *y, Some(*flag), *source)
        }
        _ => return Err(missing()),
    };
    if [x_param, y_param] != [xs, ys]
        || !matches!(template.source(), Some(lang_frontend::ownership_checking::UnitLoanTarget::Place(place))
             if place.is_root() && place.root() == source)
    {
        return Err(missing());
    }
    let mut builder = NamedBuilder::new(inputs, types);
    let formals = [(xs, false), (ys, false)]
        .into_iter()
        .chain(flag.map(|flag| (flag, true)))
        .chain([(source, true)]);
    for (symbol, borrowed) in formals {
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
    // The skipped edge never initializes a provider, cursor, or its loan.
    // It uses the same already-formed xs holder as an entered empty loop,
    // but releases ys at its own qualified outer BranchExit.
    let skipped_block = if let Some((condition, flag, (point, Action::Drop(release)))) = outer {
        let (condition_node, condition_span) = builder.node(condition.expression())?;
        if condition.source_unit() != inputs.source_unit
            || !matches!(condition_node, lang_frontend::parser::Expression::Name)
            || inputs
                .references
                .get(&(condition_span.start(), condition_span.end()))
                != Some(&flag)
            || inputs.typed.expression_type(condition)
                != inputs
                    .typed
                    .types()
                    .builtin(lang_frontend::type_checking::BuiltinType::Boolean)
            || !matches!(point, UnitDropPoint::BranchExit { control, branch: 1 }
                if control.source_unit() == inputs.source_unit)
            || release.point() != *point
            || release.target() != UnitDropTarget::Named(ys)
        {
            return Err(missing());
        }
        let flag_slot = *builder.borrowed.get(&flag).ok_or_else(missing)?;
        let boolean = builder.ssa_type(
            inputs
                .typed
                .expression_type(condition)
                .ok_or_else(missing)?,
            condition_span,
        )?;
        let condition = builder.value(
            ROp::ReadLoan { loan: flag_slot },
            EntityType::Value(boolean),
            condition_span,
        )?;
        let [entered, skipped] = [builder.body.block(), builder.body.block()];
        builder.terminate(
            RTerm::Branch {
                condition,
                when_true: entered,
                when_false: skipped,
            },
            condition_span,
        )?;
        builder.enter(skipped);
        builder.push(ROp::Drop { owner: new_root }, vec![], condition_span)?;
        builder.enter(entered);
        Some(skipped)
    } else if outer.is_some() {
        return Err(missing());
    } else {
        None
    };
    let guard = builder.rotation_guarded_first(template, provider.statement())?;
    let broken = receipt.break_actions(inputs.typed, item, owner);
    let explicit_continue = receipt.continued_at(inputs.typed, item, owner);
    let explicit_jump = explicit_continue.or(broken.map(|(jump, _)| jump));
    let (delivery_point, jump_span) = if let Some(jump) = explicit_jump {
        use lang_frontend::parser::{Expression, Statement};
        let ast = inputs.parsed.ast();
        let body = ast
            .statements()
            .get(guard.source_body)
            .map_err(|_| missing())?;
        let (Statement::Block { elements } | Statement::ControlBody { elements }) = body.payload()
        else {
            return Err(missing());
        };
        let [_, terminal_jump] = elements.as_slice() else {
            return Err(missing());
        };
        let terminal_jump = ast
            .statements()
            .get(*terminal_jump)
            .map_err(|_| missing())?;
        let Statement::Expression { expression } = terminal_jump.payload() else {
            return Err(missing());
        };
        let (node, span) = builder.node(*expression)?;
        if jump != UnitExpressionId::new(inputs.source_unit, *expression)
            || !matches!(
                (node, broken.is_some()),
                (Expression::Continue { .. }, false) | (Expression::Break { .. }, true)
            )
            || outer.is_some()
            || (broken.is_some() && explicit_continue.is_some())
        {
            return Err(missing());
        }
        (UnitDropPoint::ControlTransfer(jump), Some(span))
    } else {
        (
            UnitDropPoint::AfterStatement(UnitStatementId::new(
                inputs.source_unit,
                guard.source_body,
            )),
            None,
        )
    };
    let edge_at = jump_span.unwrap_or(at);
    let (rhs, end_old) = &first[0];
    if *rhs != UnitDropPoint::AfterExpression(rhs_id)
        || !matches!(end_old, Action::EndCaptureLoan { closure, source }
        if *closure == initial && *source == lang_frontend::ownership_checking::UnitClosureCaptureSource::Symbol(xs))
        || !matches!(&first[1], (p, Action::Drop(fact)) if p == rhs && matches!(fact.target(), UnitDropTarget::Named(_)))
        || !matches!(&first[2], (p, Action::Drop(fact)) if p == rhs && fact.target() == UnitDropTarget::Named(xs))
        || element_end != &(delivery_point, Action::EndElement(provider))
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
        edge_at,
    )?;
    let exit = UnitDropPoint::LoopExit(provider);
    let terminal_point = UnitDropPoint::CallReturn(terminal);
    let (_, call_span) = builder.node(terminal.expression())?;
    let owned_holder = match &first[1].1 {
        Action::Drop(fact) => fact.target(),
        _ => return Err(missing()),
    };
    let first_zero = guard.zero;
    let protecting = guard.protecting;
    let steady_exit = if let Some((jump, teardown)) = broken {
        let point = UnitDropPoint::ControlTransfer(jump);
        if teardown
            != &[
                (point, Action::EndElement(provider)),
                (point, Action::FinishProvider(provider)),
                (point, Action::EndSource(provider)),
            ]
        {
            return Err(missing());
        }
        // Element already closed at the authenticated jump. End the real
        // protecting loan here, then pass the actual first ys pair onward.
        builder.push(ROp::BorrowEnd { loan: protecting }, vec![], edge_at)?;
        let terminal_block = builder.body.block();
        builder.body.blocks[terminal_block.0].preserve_header = true;
        builder.body.blocks[terminal_block.0]
            .pinned
            .extend([first_holder, first_child, new_root]);
        builder.goto(terminal_block, edge_at)?;
        builder.enter(terminal_block);
        emit_direct_terminal(
            &mut builder,
            nonzero,
            first_fresh,
            new_root,
            ys,
            fresh,
            owned_holder,
            terminal_point,
            call_span,
        )?;
        None
    } else {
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
        let steady = builder.rotation_guarded_second(
            guard,
            [new_root, current_holder, current_child],
            jump_span,
        )?;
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
            edge_at,
        )?;
        builder.advance_rotation_cursor(steady.cursor, steady.cursor, steady.int_ty, at)?;
        builder.goto(steady.header, edge_at)?;

        Some((
            steady.zero,
            steady.protecting,
            nonzero,
            current,
            new_root,
            ys,
            fresh,
            None,
        ))
    };
    for (block, source_loan, rows, pair, root, symbol, form, skip) in std::iter::once((
        first_zero,
        protecting,
        zero,
        initial_pair,
        old_root,
        xs,
        initial,
        Some(new_root),
    ))
    .chain(steady_exit)
    {
        let [finish, end, other @ ..] = rows else {
            return Err(missing());
        };
        if *finish != (exit, Action::FinishProvider(provider))
            || *end != (exit, Action::EndSource(provider))
        {
            return Err(missing());
        }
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
        emit_direct_terminal(
            &mut builder,
            rest,
            pair,
            root,
            symbol,
            form,
            owned_holder,
            terminal_point,
            call_span,
        )?;
        if block == first_zero
            && let Some(skipped) = skipped_block
        {
            builder.enter(skipped);
            emit_direct_terminal(
                &mut builder,
                rest,
                pair,
                root,
                symbol,
                form,
                owned_holder,
                terminal_point,
                call_span,
            )?;
        }
    }
    let entry = function.entry_block().ok_or_else(missing)?;
    let entities = function
        .block(entry)
        .ok_or_else(missing)?
        .parameters
        .clone();
    use crate::ssa::model::EntityId::{Loan, Value};
    if !matches!(
        (entities.as_slice(), outer.is_some()),
        ([Value(_), Value(_), Loan(_)], false) | ([Value(_), Value(_), Loan(_), Loan(_)], true)
    ) {
        return Err(missing());
    }
    crate::ssa::refine::emit::emit(&builder.body, function, entry, &entities, at)
}

// Both exhaustion and explicit Break enter here with an already-ended provider.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_direct_terminal(
    builder: &mut NamedBuilder<'_>,
    rows: &[(UnitDropPoint, Action)],
    pair: HolderChild,
    root: Slot,
    symbol: UnitSymbolId,
    form: UnitExpressionId,
    owned_holder: UnitDropTarget,
    terminal_point: UnitDropPoint,
    call_span: Span,
) -> Result<(), LoweringError> {
    let [
        child,
        (holder_at, Action::Drop(holder_drop)),
        (root_at, Action::Drop(root_drop)),
    ] = rows
    else {
        return Err(error(LoweringErrorKind::MissingFact, call_span));
    };
    if *child
        != (
            terminal_point,
            Action::EndCaptureLoan {
                closure: form,
                source: lang_frontend::ownership_checking::UnitClosureCaptureSource::Symbol(symbol),
            },
        )
        || *holder_at != terminal_point
        || *root_at != terminal_point
        || holder_drop.target() != owned_holder
        || root_drop.target() != UnitDropTarget::Named(symbol)
    {
        return Err(error(LoweringErrorKind::MissingFact, call_span));
    }

    let [holder, _child] = pair.slots();
    builder.push(
        ROp::CallableInvoke {
            callable: holder,
            arguments: vec![],
        },
        vec![],
        call_span,
    )?;
    // The contained capture is retired by the same selected holder drop.
    builder.push(ROp::Drop { owner: holder }, vec![], call_span)?;
    builder.push(ROp::Drop { owner: root }, vec![], call_span)?;
    builder.terminate(RTerm::Return(None), call_span)
}

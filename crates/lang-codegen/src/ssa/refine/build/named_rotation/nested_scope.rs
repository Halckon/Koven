//! Scoped driver for a single authenticated nested Shared child and one provider.
use super::*;
use crate::ssa::{
    model::{EntityId, LoanKind, ScalarConstant},
    refine::body::holder_child::HolderChild,
};
use lang_frontend::{
    name_resolution::DeclarationId,
    ownership_checking::{
        ScopedNestedCallableReceipt, UnitDropTarget, UnitIterationCleanupAction as Action,
    },
    parser::{AssignmentOperator, LiteralKind},
    type_checking::{BuiltinType, UnitItemId, UnitTypeKind},
};

pub(in crate::ssa) fn emit(
    inputs: &NamedInputs<'_>,
    types: &RefineTypes<'_>,
    receipt: &ScopedNestedCallableReceipt,
    owner: DeclarationId,
    item: UnitItemId,
    function: &mut crate::ssa::model::Function,
) -> Result<(), LoweringError> {
    let at = inputs.span;
    let missing = || error(LoweringErrorKind::MissingFact, at);
    let (thin, [marker, moved], shared, _, _, _) = receipt
        .authenticated(inputs.typed, owner, item)
        .ok_or_else(missing)?;
    let physical = receipt
        .physical(inputs.typed, owner, item)
        .ok_or_else(missing)?;
    let (template, marker_init, assignment, terminal, [backing, flags, holder]) = physical.source();
    let (first_drop, element_end, zero, selected, zero_holder) = physical.actions();
    let provider = template.descriptor().statement();
    let source = &inputs.typed;
    let rhs = moved.lambda();
    let leaf = shared.lambda();
    let assign = source.assignment(assignment).ok_or_else(missing)?;
    if inputs.parameters != [backing, flags]
        || assign.value() != rhs
        || !assign.falls_through()
        || assign.operator() != AssignmentOperator::Assign
        || first_drop.point() != UnitDropPoint::AfterExpression(rhs)
        || first_drop.target() != UnitDropTarget::Named(holder)
        || first_drop.is_conditional_temporary()
        || zero_holder.point() != UnitDropPoint::CallReturn(terminal)
        || zero_holder.target() != UnitDropTarget::Named(holder)
    {
        return Err(missing());
    }
    let (marker_name, g_name) = match (marker.source(), moved.source()) {
        (
            lang_frontend::ownership_checking::UnitClosureCaptureSource::Symbol(m),
            lang_frontend::ownership_checking::UnitClosureCaptureSource::Symbol(g),
        ) => (m, g),
        _ => return Err(missing()),
    };
    let (Expression::Literal(LiteralKind::Integer(kind)), marker_at) = ({
        let b = NamedBuilder::new(inputs, types);
        b.node(marker_init.expression())?
    }) else {
        return Err(missing());
    };
    if source.expression_type(marker_init) != Some(marker.ty())
        || source.types().get(marker.ty()) != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
    {
        return Err(missing());
    }
    let value = lang_frontend::type_checking::integer_literal_magnitude(
        inputs.sources.slice(marker_at).map_err(|_| missing())?,
        kind,
    )
    .and_then(|value| i128::try_from(value).ok())
    .ok_or_else(missing)?;
    let mut builder = NamedBuilder::new(inputs, types);
    let root_ty = builder.ssa_type(source.symbol_type(backing).ok_or_else(missing)?, at)?;
    let flags_ty = builder.ssa_type(source.symbol_type(flags).ok_or_else(missing)?, at)?;
    let marker_ty = builder.ssa_type(marker.ty(), at)?;
    let root = builder.body.slot(EntityType::Value(root_ty));
    let formal = builder.body.slot(EntityType::Loan {
        kind: LoanKind::Shared,
        target: flags_ty,
    });
    builder.body.parameters.extend([root, formal]);
    builder.bindings.insert(backing, root);
    builder.borrowed.insert(flags, formal);
    let (_, thin_at) = builder.node(thin.expression())?;
    let seed = builder.form_callable(thin.expression(), thin_at)?;
    if builder.temporaries.remove(&thin) != Some(seed) {
        return Err(missing());
    }

    // Check actual ordered operands, not just equal semantic types or the child
    // lambda's source ID. The moved g Value must disappear from local custody.
    let form = |b: &mut NamedBuilder<'_>| -> Result<HolderChild, LoweringError> {
        let g_layout = inputs.callables.get(&leaf).ok_or_else(missing)?;
        let f_layout = inputs.callables.get(&rhs).ok_or_else(missing)?;
        let [marker_field, g_field] = f_layout.captures.as_slice() else {
            return Err(missing());
        };
        let [xs_field] = g_layout.captures.as_slice() else {
            return Err(missing());
        };
        if marker_field.symbol != marker_name
            || marker_field.ty != marker_ty
            || g_field.symbol != g_name
            || g_field.ty != g_layout.callable
            || xs_field.symbol != backing
            || xs_field.ty != root_ty
        {
            return Err(missing());
        }
        let marker_slot = b.value(
            ROp::Constant(ScalarConstant::Integer(value)),
            EntityType::Value(marker_ty),
            marker_at,
        )?;
        if b.bindings.insert(marker_name, marker_slot).is_some() {
            return Err(missing());
        }
        let block = b.current(at)?;
        let start = b.body.blocks[block.0].statements.len();
        let g = b.form_callable(leaf.expression(), b.node(leaf.expression())?.1)?;
        let end = b.body.blocks[block.0].statements.len();
        let [_, child] = HolderChild::from_direct_formation(
            &b.body.blocks[block.0].statements[start..end],
            root,
            g,
            (g_layout.callable, g_layout.thunk),
        )
        .ok_or_else(missing)?
        .slots();
        if b.temporaries.remove(&leaf) != Some(g) || b.bindings.insert(g_name, g).is_some() {
            return Err(missing());
        }
        let f = b.form_declared_callable_with_copy(
            rhs.expression(),
            f_layout,
            b.node(rhs.expression())?.1,
            Some(marker_name),
        )?;
        let [actual] = &b.body.blocks[block.0].statements[end..] else {
            return Err(missing());
        };
        if !matches!(&actual.op, ROp::ClosureConstruct { closure, thunk, captures }
            if (*closure, *thunk) == (f_layout.callable, f_layout.thunk) && captures == &[marker_slot, g])
            || actual.results != [f]
            || b.temporaries.remove(&rhs) != Some(f)
            || b.bindings.contains_key(&g_name)
            || b.bindings.remove(&marker_name) != Some(marker_slot)
        {
            return Err(missing());
        }
        Ok(HolderChild::new(f, child))
    };

    let guard = builder.rotation_guarded_first(template, provider.statement())?;
    let body_at = inputs
        .parsed
        .ast()
        .statements()
        .get(guard.source_body)
        .map_err(|_| missing())?
        .span();
    if element_end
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
    let rhs_at = builder.node(rhs.expression())?.1;
    let first = form(&mut builder)?;
    let [first_holder, first_child] = first.slots();
    if first_holder == seed || [guard.element, guard.protecting].contains(&first_child) {
        return Err(missing());
    }
    let true_block = builder.current(body_at)?;
    builder.body.blocks[guard.header.0].preserve_header = true;
    for block in [guard.header, true_block, guard.zero] {
        builder.body.blocks[block.0]
            .pinned
            .extend([root, seed, guard.protecting]);
    }
    builder.push(ROp::Drop { owner: seed }, vec![], rhs_at)?;
    builder.push(
        ROp::BorrowEnd {
            loan: guard.element,
        },
        vec![],
        body_at,
    )?;
    let current = first.reserve_like(&mut builder.body).ok_or_else(missing)?;
    let [current_holder, current_child] = current.slots();
    let install = |b: &mut NamedBuilder<'_>, pair: HolderChild| {
        for (source, dest) in pair.aliases_to(current, &b.body).ok_or_else(missing)? {
            b.push(ROp::Alias { source }, vec![dest], rhs_at)?;
        }
        Ok::<(), LoweringError>(())
    };
    install(&mut builder, first)?;
    let zero_block = guard.zero;
    let zero_protecting = guard.protecting;
    let steady =
        builder.rotation_guarded_second(guard, [root, current_holder, current_child], None)?;
    let fresh = form(&mut builder)?;
    let [fresh_holder, fresh_child] = fresh.slots();
    if [first_holder, current_holder].contains(&fresh_holder)
        || [
            first_child,
            current_child,
            steady.element,
            steady.protecting,
        ]
        .contains(&fresh_child)
    {
        return Err(missing());
    }
    builder.push(
        ROp::Drop {
            owner: current_holder,
        },
        vec![],
        rhs_at,
    )?;
    install(&mut builder, fresh)?;
    builder.push(
        ROp::BorrowEnd {
            loan: steady.element,
        },
        vec![],
        body_at,
    )?;
    builder.advance_rotation_cursor(steady.cursor, steady.cursor, steady.int_ty, body_at)?;
    builder.goto(steady.header, body_at)?;

    let exit = UnitDropPoint::LoopExit(provider);
    let terminal_point = UnitDropPoint::CallReturn(terminal);
    let call_at = builder.node(terminal.expression())?.1;
    let provider_rows = [
        (exit, Action::FinishProvider(provider)),
        (exit, Action::EndSource(provider)),
    ];
    if zero[..2] != provider_rows
        || selected[..2] != provider_rows
        || !matches!(&zero[2], (point, Action::Drop(row)) if *point == exit && row.target() == UnitDropTarget::Named(backing))
        || !matches!(&selected[2..], [(p, Action::Drop(g)), (q, Action::Drop(f)), (r, Action::Drop(xs))]
            if [*p,*q,*r] == [terminal_point; 3]
                && g.target() == (UnitDropTarget::Captured { closure: rhs, source: moved.source() })
                && f.target() == UnitDropTarget::Named(holder) && xs.target() == UnitDropTarget::Named(backing))
    {
        return Err(missing());
    }
    for (block, source_loan, chosen, entered) in [
        (zero_block, zero_protecting, seed, false),
        (steady.zero, steady.protecting, current_holder, true),
    ] {
        builder.enter(block);
        builder.push(ROp::BorrowEnd { loan: source_loan }, vec![], body_at)?;
        if !entered {
            builder.push(ROp::Drop { owner: root }, vec![], body_at)?;
        }
        builder.push(
            ROp::CallableInvoke {
                callable: chosen,
                arguments: vec![],
            },
            vec![],
            call_at,
        )?;
        builder.push(ROp::Drop { owner: chosen }, vec![], call_at)?;
        if entered {
            builder.push(ROp::Drop { owner: root }, vec![], call_at)?;
        }
        builder.terminate(RTerm::Return(None), call_at)?;
    }
    let entry = function.entry_block().ok_or_else(missing)?;
    let params = function
        .block(entry)
        .ok_or_else(missing)?
        .parameters
        .clone();
    if !matches!(params.as_slice(), [EntityId::Value(_), EntityId::Loan(_)]) {
        return Err(missing());
    }
    crate::ssa::refine::emit::emit(&builder.body, function, entry, &params, at)
}

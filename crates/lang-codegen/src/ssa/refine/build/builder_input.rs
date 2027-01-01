//! Initialize a Refine builder and enforce complete receipt consumption.
use super::*;

pub(super) fn build_inner<'a>(
    inputs: &RefineInputs<'a>,
    entities: &[crate::ssa::model::EntityId],
    types: &RefineTypes<'a>,
    selected_list: Option<super::super::OwnedNestedSite>,
    pending_owned_formals: &[(UnitSymbolId, SsaTypeId)],
    scoped_rhs: Option<(UnitSymbolId, crate::ssa::unit_plan::scoped_owned::Rhs)>,
    mixed_loop_cleanup: Option<partial_resource::mixed_loop_input::MixedLoopInput<'a>>,
) -> Result<RefinedBody, LoweringError> {
    if inputs.nullable_lexical_resource.is_some()
        && (selected_list.is_some()
            || !pending_owned_formals.is_empty()
            || scoped_rhs.is_some()
            || mixed_loop_cleanup.is_some())
    {
        return Err(error(LoweringErrorKind::InvalidModel, inputs.span));
    }
    if inputs
        .partial_resource
        .is_some_and(|proof| proof.guarded.is_some())
        && (selected_list.is_some()
            || !pending_owned_formals.is_empty()
            || scoped_rhs.is_some()
            || mixed_loop_cleanup.is_some()
            || !crate::ssa::refine::guarded_complementary::authenticates(inputs))
    {
        return Err(error(LoweringErrorKind::InvalidModel, inputs.span));
    }
    let vpl_call = super::super::inline_projection_authority::source_gate::select(inputs)
        .map(|proof| proof.site().call);
    let mut builder = Builder {
        inputs,
        owner_plan: owner_consumer::OwnerPlan::new(inputs)?,
        open_return_plan: open_loop_return::Plan::new(inputs)?,
        header_return_plan: normal_header_return::Plan::new(inputs)?,
        control_bridge_plan: control_bridge::Plan::new(inputs)?,
        control_chain_bodies: control_bridge::BodyGroup::new(inputs)?,
        nested_owner_body: control_bridge::NestedBody::new(inputs)?,
        counter_tail_plan: counter_tail_receipt::Plans::new(inputs)?,
        multi_root_plan: multi_root_receipt::Plan::new(inputs)?,
        checked_expression_edges: 0,
        checked_edge_receipts: Vec::new(),
        types,
        nullable_lexical_phase: partial_resource::nullable_lexical::Phase::Idle,
        guarded_partial_phase: partial_resource::guarded_complementary::Phase::Idle,
        partial_resource_carrier: None,
        partial_resource_reinit: None,
        partial_resource_consumed: false,
        partial_resource_early: None,
        loop_resource: partial_resource::LoopResourcePhase::Idle,
        mixed_loop_cleanup: mixed_loop_cleanup
            .map(partial_resource::mixed_loop_emission::State::new),
        body: RefinedBody {
            loan_plans: super::super::loan_receipt::Plans::new(inputs)?,
            receiver_plans: super::super::receiver_receipt::Plans::new(inputs)?,
            named_plans: super::super::named_receipt::Plans::new(inputs, types)?,
            temporary_plans: super::super::temporary_receipt::Plans::new(inputs)?,
            binding_plans: super::super::binding_receipt::Plans::new(inputs)?,
            aux_binding_plans: super::super::aux_binding_receipt::Plans::new(inputs)?,
            distinct_aux_plans: super::super::distinct_aux_receipt::Plans::new(inputs)?,
            later_aux_plans: super::super::later_aux_receipt::Plans::new(inputs)?,
            auxiliary_sequence_plans: super::super::auxiliary_sequence_receipt::Plans::new(inputs)?,
            interleaved_aux_plans: super::super::interleaved_aux_receipt::Plans::new(inputs)?,
            multi_binding_plans: super::super::multi_binding_receipt::Plans::new(inputs)?,
            forward_plans: super::super::forward_receipt::Plans::new(inputs)?,
            branch_plans: super::super::branch_receipt::Plans::new(inputs)?,
            nested_plans: super::super::nested_receipt::Plans::new(inputs)?,
            bounded_plans: super::super::bounded_receipt::Plans::new(inputs)?,
            loop_plans: super::super::loop_receipt::Plans::new(inputs)?,
            fresh_loop_plans: super::super::fresh_loop_receipt::Plans::new(inputs, types)?,
            arm_loop_plans: super::super::arm_loop_receipt::Plans::new(inputs)?,
            arm_loop_required: super::super::arm_loop_receipt::Plans::required(inputs),
            arm_composed_prefix_required:
                super::super::arm_loop_receipt::Plans::required_composed_prefixes(inputs),
            arm_prefix_required: super::super::arm_loop_receipt::Plans::required_prefixes(inputs),
            arm_break_required: super::super::arm_loop_receipt::Plans::required_breaks(inputs),
            arm_counter_break_required:
                super::super::arm_loop_receipt::Plans::required_counter_breaks(inputs),
            arm_counter_required: super::super::arm_loop_receipt::Plans::required_counters(inputs),
            single_plans: super::super::single_receipt::Plans::new(inputs)?,
            multi_plans: super::super::multi_receipt::Plans::new(inputs)?,
            child_plans: super::super::child_receipt::Plans::new(inputs)?,
            ..RefinedBody::default()
        },
        block: None,
        bindings: BTreeMap::new(),
        conditional_owners: BTreeMap::new(),
        initialized_int_vals: BTreeSet::new(),
        scoped_snapshots: scoped_snapshot_origin::Plans::new(inputs)?,
        storage_free_nulls: BTreeSet::new(),
        borrowed: BTreeMap::new(),
        cursors: borrow_cursor::CursorRoots::default(),
        borrowed_cases: Vec::new(),
        borrowed_if_guards: BTreeMap::new(),
        capture_loans: Vec::new(),
        direct_capture_worker: None,
        view_parents: BTreeMap::new(),
        receiver: None,
        narrowed: BTreeMap::new(),
        narrow_slots: BTreeMap::new(),
        temporaries: BTreeMap::new(),
        taken_arguments: BTreeSet::new(),
        conditional_temporary_ids: inputs.conditional_temporary_ids(),
        consumed_drops: BTreeSet::new(),
        consumed_finite_provider: None,
        if_entry_drops: condition::index_if_entry_drops(inputs),
        unreachable_drop_scopes: Vec::new(),
        unreachable_drop_points: Vec::new(),
        pending_views: Vec::new(),
        active_views: Vec::new(),
        loops: Vec::new(),
        dead: BTreeSet::new(),
        this_dead: false,
        dead_block: None,
        entry_dead: BTreeMap::new(),
        break_views: BTreeMap::new(),
        iteration_parents: BTreeMap::new(),
        held_containers: Vec::new(),
        opened_values: Vec::new(),
        opened_lent: Vec::new(),
        lends_exclusive: false,
        entry_this_dead: BTreeSet::new(),
        exit_this_dead: BTreeSet::new(),
        pending_call_loans: Vec::new(),
        interpolation_owners: Vec::new(),
        index_receiver_loans: Vec::new(),
        index_receiver_paths: BTreeMap::new(),
        index_receivers: Vec::new(),
        result_source_loans: BTreeMap::new(),
        range_views: BTreeMap::new(),
        short_ranges: ShortRanges::default(),
        expected_nullable: None,
        nested_borrowed_rebind: first_borrowed_rebind::State::new(inputs),
        selected_list,
        scoped_rhs,
        vpl_call,
    };
    if inputs.when_resource.is_some()
        && (inputs.partial_resource.is_some()
            || inputs.loop_resource.is_some()
            || inputs.direct_capture_worker.is_some()
            || !matches!(inputs.body, RefineBody::Block(_)))
    {
        return Err(error(LoweringErrorKind::InvalidModel, inputs.span));
    }
    if inputs.nullable_lexical_resource.is_some()
        && !crate::ssa::refine::nullable_lexical::authenticates(inputs)
    {
        return Err(error(LoweringErrorKind::InvalidModel, inputs.span));
    }
    builder.check_multi_root_plan_exclusivity()?;
    let entry = builder.body.block();
    builder.block = Some(entry);
    let unit_return = builder.is_unit(inputs.return_type);
    if let RefineBody::Lambda(thunk) = &inputs.body {
        if inputs.partial_resource.is_some() || inputs.loop_resource.is_some() {
            return Err(error(LoweringErrorKind::InvalidModel, inputs.span));
        }
        if inputs.direct_capture_worker.is_some() {
            builder.bind_direct_worker_parameters(entities)?;
            builder.drops(UnitDropPoint::LambdaEntry(thunk.expression))?;
        } else {
            builder.bind_thunk_entry(thunk, entities)?;
        }
        builder.lower_thunk_body(thunk, unit_return)?;
        builder.check_direct_worker_uses()?;
        builder.check_all_drops_consumed()?;
        builder.finish_owner_plan()?;
        builder.finish_checked_edge_receipts()?;
        builder.finish_counter_tail_receipt()?;
        builder.finish_control_bridge()?;
        return Ok(builder.body);
    }
    let receivers = usize::from(inputs.receiver.is_some());
    if inputs.direct_capture_worker.is_some() && receivers != 0 {
        return Err(error(LoweringErrorKind::InvalidModel, inputs.span));
    }
    if inputs.direct_capture_worker.is_none()
        && entities.len() != inputs.parameters.len() + receivers
    {
        return Err(error(LoweringErrorKind::InvalidModel, inputs.span));
    }
    let (receiver_entities, entities) = entities.split_at(receivers);
    if let (Some(receiver), [entity]) = (inputs.receiver, receiver_entities) {
        let ty = builder.ssa_type(receiver.ty, inputs.span)?;
        let slot = match (entity, loan_kind(receiver.mode)) {
            (crate::ssa::model::EntityId::Value(_), None) => {
                builder.body.slot(EntityType::Value(ty))
            }
            (crate::ssa::model::EntityId::Loan(_), Some(kind)) => {
                builder.body.slot(EntityType::Loan { kind, target: ty })
            }
            _ => return Err(error(LoweringErrorKind::InvalidModel, inputs.span)),
        };
        builder.body.parameters.push(slot);
        builder.receiver = Some(slot);
    }
    if inputs.direct_capture_worker.is_some() {
        if !pending_owned_formals.is_empty() {
            return Err(error(LoweringErrorKind::InvalidModel, inputs.span));
        }
        builder.bind_direct_worker_parameters(entities)?;
    } else {
        builder.bind_parameters(entities, pending_owned_formals)?;
    }
    builder.fresh_loop_parameters(inputs.span)?;
    let function_item = inputs
        .function_item
        .ok_or_else(|| error(LoweringErrorKind::MissingFact, inputs.span))?;
    builder.drops(UnitDropPoint::FunctionEntry(UnitItemId::new(
        inputs.source_unit,
        function_item,
    )))?;
    match &inputs.body {
        RefineBody::Expression(expression) => {
            if inputs.borrow_return.is_some() {
                builder.lower_borrow_return(*expression, *expression, inputs.span)?;
            } else if inputs.carrier_return.is_some() {
                builder.lower_carrier_return(*expression, *expression, inputs.span)?;
            } else {
                let result =
                    match builder.expression_for_storage(*expression, inputs.return_type)? {
                        Lowered::Diverged => None,
                        Lowered::Unit => Some(None),
                        Lowered::Value(value) => Some(Some(builder.adapt(
                            value,
                            *expression,
                            inputs.return_type,
                        )?)),
                    };
                if let Some(result) = result {
                    builder.deliver(*expression);
                    builder.drops(UnitDropPoint::ControlTransfer(builder.unit(*expression)))?;
                    builder.finish_return(result, unit_return, inputs.span)?;
                }
            }
        }
        RefineBody::Block(statement) => {
            if builder.statement(*statement)? != Lowered::Diverged {
                if inputs.nullable_lexical_resource.is_some()
                    && (!builder.nullable_lexical_complete()
                        || builder.partial_resource_carrier.is_some()
                        || !builder.partial_resource_consumed)
                {
                    return Err(error(LoweringErrorKind::InvalidModel, inputs.span));
                }
                builder.finish_return(None, unit_return, inputs.span)?;
            }
        }
        RefineBody::Lambda(_) => unreachable!(),
    }
    let valid_loop = match builder.loop_resource {
        partial_resource::LoopResourcePhase::Idle => inputs.loop_resource.is_none(),
        partial_resource::LoopResourcePhase::Closed => inputs.loop_resource.is_some(),
        _ => false,
    };
    if !valid_loop
        || !builder.nullable_lexical_complete()
        || !builder.guarded_partial_complete()
        || builder.partial_resource_early.is_some()
        || builder.partial_resource_carrier.is_some()
        || builder.partial_resource_reinit.is_some()
        || (inputs.partial_resource.is_some()
            || inputs.when_resource.is_some()
            || inputs.nullable_lexical_resource.is_some())
            != builder.partial_resource_consumed
    {
        return Err(error(LoweringErrorKind::InvalidModel, inputs.span));
    }
    builder.check_direct_worker_uses()?;
    if let Some(mixed) = &builder.mixed_loop_cleanup {
        mixed.finish(&builder.body, inputs.span)?;
    }
    builder.check_all_drops_consumed()?;
    builder.settle_receiver_joins()?;
    if inputs.thin_owned_worker().is_some_and(|worker| {
        matches!(worker.exit, crate::ssa::unit_plan::ThinOwnedExit::Terminal { drop_ordinal, .. }
            if !builder.consumed_drops.contains(&drop_ordinal))
    }) {
        return Err(error(LoweringErrorKind::MissingFact, inputs.span));
    }
    builder.finish_owner_plan()?;
    builder.finish_loan_receipts()?;
    builder.finish_checked_edge_receipts()?;
    builder.finish_counter_tail_receipt()?;
    builder.finish_control_bridge()?;
    if !builder.nested_borrowed_rebind.complete() {
        return Err(error(LoweringErrorKind::MissingFact, inputs.span));
    }
    if builder.selected_list.is_some() {
        return Err(error(LoweringErrorKind::MissingFact, inputs.span));
    }
    if vpl_call.is_some()
        && (builder.vpl_call.is_some()
            || builder.body.vpl_formations.len() != 1
            || builder.body.vpl_issued.len() != 1)
    {
        return Err(error(LoweringErrorKind::InvalidModel, inputs.span));
    }
    Ok(builder.body)
}

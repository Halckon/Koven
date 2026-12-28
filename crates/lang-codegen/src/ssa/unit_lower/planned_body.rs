//! One ordinary planned body, preserving refine routing and all entry/cleanup gates.
//! This is internal orchestration, not an experimental ownership capability.
use super::*;
use crate::ssa::refine::CallableRoute;
use lang_frontend::ownership_checking::UnitLoweringFacts;
mod guarded_route;
pub(super) struct PlannedBodyContext<'a> {
    pub(super) indexed_route:
        Option<&'a crate::ssa::unit_plan::indexed_borrow_route::IndexedBorrowRoute<'a>>,
    pub(super) mixed_loop: Option<super::orchestrate::mixed_loop::Selection<'a>>,
    pub(super) sources: &'a SourceMap,
    pub(super) nullable_lexical_resource:
        Option<&'a lang_frontend::ownership_checking::PreparedNullableLexicalResource>,
    pub(super) when_resource: Option<&'a lang_frontend::ownership_checking::PreparedWhenResource>,
    pub(super) partial_resource: Option<
        &'a BTreeMap<UnitItemId, &'a lang_frontend::ownership_checking::PreparedPartialResource>,
    >,
    pub(super) loop_resource: Option<
        &'a BTreeMap<UnitItemId, &'a lang_frontend::ownership_checking::PreparedLoopResource>,
    >,
    pub(super) non_null_use_spans: &'a BTreeMap<(UnitSymbolId, usize), Span>,
    pub(super) parsed_by_source: &'a [&'a ParsedFile],
    pub(super) while_scopes: &'a [crate::ssa::refine::WhileScopes],
    pub(super) names: &'a ValidatedCompilationUnitNames,
    pub(super) typed: &'a CompilationUnitTypes,
    pub(super) owned: &'a dyn UnitLoweringFacts,
    pub(super) owned_receiver_sequence_facts: crate::ssa::refine::OwnedReceiverSequenceFacts,
    pub(super) single_receiver_receipts: crate::ssa::refine::SingleReceiverReceiptIndex,
    pub(super) single_receiver_facts: crate::ssa::refine::SingleReceiverFacts,
    pub(super) drop_index: Option<crate::ssa::refine::RefineDropIndex>,
    pub(super) constant_owned: Option<&'a ConstEnabledOwnedUnit>,
    pub(super) function_ids: &'a BTreeMap<UnitFunctionInstanceKey, FunctionId>,
    pub(super) callable_returns: &'a BTreeMap<FunctionId, SsaTypeId>,
    pub(super) known_functions: &'a BTreeMap<UnitCallableTarget, (FunctionId, SsaTypeId)>,
    pub(super) source_plan: &'a super::super::unit_plan::UnitCallablePlan,
    pub(super) direct_capture_calls: &'a crate::ssa::refine::DirectCaptureCalls,
    pub(super) callable_abi: &'a callable_abi::CallableAbi,
    pub(super) rotating: &'a closure::rotating_outer::Plans,
    pub(super) mixed_owned_breaks: &'a closure::mixed_owned_wrapper::BreakPairs,
    pub(super) mixed_owned_wrappers: &'a closure::mixed_owned_wrapper::Pairs,
    pub(super) alternative_owned: &'a closure::alternative_owned::Choices,
    pub(super) previous_choices: &'a closure::previous_choice_preflight::CallerIndex,
    pub(super) guarded_captures: &'a closure::guarded_layout::RefineGuardedIndex,
    pub(super) callable_plans: &'a BTreeMap<closure::CallablePlanKey, closure::CallablePlan>,
}
impl PlannedBodyContext<'_> {
    pub(super) fn emit(
        &self,
        module: &mut crate::ssa::model::Module,
        types: &mut type_lower::UnitTypeLowering,
        plan: FunctionPlan,
        fold_companion: Option<&closure::direct_borrowed::FoldCompanion<'_>>,
    ) -> Result<(), LoweringError> {
        #[cfg(feature = "project-route-observation-test-support")]
        super::generated_source_identity::project::planned(self, &plan);
        let scoped = self.source_plan.scoped_worker(plan.instance.key());
        let scoped_owner_type = module.scoped_owning_callable_type();
        let item = UnitItemId::new(plan.instance.source_unit(), plan.function_item);
        let indexed = self.indexed_route.filter(|route| {
            (route.caller == plan.instance.source_token() && route.prepared.caller() == item)
                || (route.callee == plan.instance.source_token()
                    && route.prepared.producer() == item)
        });
        if indexed.is_some() && scoped.is_some() {
            return Err(lowering_error(
                LoweringErrorKind::InvalidModel,
                plan.instance.span(),
            ));
        }
        let partial_resource = self
            .partial_resource
            .and_then(|rows| rows.get(&item).copied());
        let loop_resource = self.loop_resource.and_then(|rows| rows.get(&item).copied());
        let mixed_loop = self.mixed_loop.filter(|selection| selection.caller == item);
        let prepared_mixed = mixed_loop.is_some();
        let when_resource = self.when_resource.filter(|row| row.callable() == item);
        let nullable_lexical_resource = self
            .nullable_lexical_resource
            .filter(|row| row.callable() == item);
        let (guarded_partial, prepared_resource) = guarded_route::prepared_exclusivity(
            self,
            &plan,
            partial_resource,
            [
                nullable_lexical_resource.is_some(),
                when_resource.is_some(),
                loop_resource.is_some(),
                prepared_mixed,
                indexed.is_some(),
                scoped.is_some(),
            ],
        )?;
        let fold_iteration = guarded_route::fold_exclusivity(
            fold_companion,
            &plan,
            prepared_resource || indexed.is_some() || scoped.is_some(),
        )?;
        guarded_route::prepared_worker_exclusivity(
            self,
            &plan,
            item,
            prepared_resource,
            scoped.is_some(),
        )?;
        if let Some(receipt) = self.owned.nullable_owned_loop(self.typed, item) {
            return closure::local_nullable::lower(self, module, types, &plan, receipt);
        }
        let sources = self.sources;
        let parsed_by_source = self.parsed_by_source;
        let while_scopes = self.while_scopes;
        let names = self.names;
        let typed = self.typed;
        let owned = self.owned;
        let constant_owned = self.constant_owned;
        let function_ids = self.function_ids;
        let callable_returns = self.callable_returns;
        let known_functions = self.known_functions;
        let source_plan = self.source_plan;
        let callable_abi = self.callable_abi;
        let callable_plans = self.callable_plans;
        let parsed = parsed_by_source[plan.instance.source_unit().index()];
        if let Some(scoped) = owned.scoped_nested_callable(UnitItemId::new(
            plan.instance.source_unit(),
            plan.function_item,
        )) {
            return closure::nested_planned::lower(self, module, types, plan, scoped);
        }
        if let Some(facts) = owned.conditional_break(
            typed,
            UnitItemId::new(plan.instance.source_unit(), plan.function_item),
        ) {
            return closure::rotating_outer::checked_shared::conditional_break::lower(
                self, module, types, plan, &facts,
            );
        }
        if let Some(readiness) =
            closure::rotating_outer::checked_shared::selected(owned, typed, &plan.instance)
        {
            // The residue intentionally lacks this scope's provider/drop rows.
            // A named failure is terminal; there is no compatibility fallback.
            return closure::rotating_outer::checked_shared::lower(
                self, module, types, plan, readiness,
            );
        }
        if let lang_frontend::type_checking::UnitCallableTarget::Declaration(owner) =
            plan.instance.key().target()
            && let Some(receipt) = owned.direct_shared(
                typed,
                owner,
                UnitItemId::new(plan.instance.source_unit(), plan.function_item),
            )
        {
            if prepared_resource {
                return Err(lowering_error(
                    LoweringErrorKind::InvalidModel,
                    plan.instance.span(),
                ));
            }
            return closure::rotating_outer::checked_shared::direct::lower(
                self, module, types, plan, receipt,
            );
        }
        let references = symbol_references(names, plan.instance.source_unit(), Namespace::Value);
        if owned.requires_named_owned_body(UnitItemId::new(
            plan.instance.source_unit(),
            plan.function_item,
        )) {
            return Err(lowering_error(
                LoweringErrorKind::MissingFact,
                plan.instance.span(),
            ));
        }
        // ADR-0032: a function wholly inside the migrated subset uses the refinement layer.
        let finite = owned.selected_owned_function(UnitItemId::new(
            plan.instance.source_unit(),
            plan.function_item,
        ));
        let same_backing = owned
            .same_backing_range(UnitItemId::new(
                plan.instance.source_unit(),
                plan.function_item,
            ))
            .is_some();
        let refine_entry = {
            let function = &module.functions[plan.id.index()];
            let entry = function
                .entry_block()
                .expect("planned unit function has an entry block");
            let entities = function
                .block(entry)
                .expect("entry block exists")
                .parameters
                .clone();
            let receiver = plan.receiver.as_ref();
            (entities.len() == plan.parameter_symbols.len() + usize::from(receiver.is_some())
                && entities
                    .iter()
                    .all(|entity| matches!(entity, EntityId::Value(_) | EntityId::Loan(_))))
            .then(|| {
                let modes = entities
                    .iter()
                    .skip(usize::from(receiver.is_some()))
                    .map(
                        |entity| match function.entity(*entity).map(|data| data.ty) {
                            Some(EntityType::Loan {
                                kind: LoanKind::Exclusive,
                                ..
                            }) => ParameterMode::Inout,
                            Some(EntityType::Loan { .. }) => ParameterMode::Borrow,
                            _ => ParameterMode::Value,
                        },
                    )
                    .collect::<Vec<_>>();
                (
                    entry,
                    entities,
                    modes,
                    function.borrow_return,
                    function.carrier_return,
                )
            })
        };
        #[cfg(test)]
        crate::ssa::refine::n09_scalar_probe::entry(
            sources,
            plan.instance.span(),
            plan.instance.source_unit(),
            refine_entry.is_some(),
        );
        #[cfg(test)]
        crate::ssa::refine::route_gate_trace::entry(plan.instance.span(), refine_entry.is_some());
        let refine_callables = closure::refine_callables(callable_plans, plan.id);
        let guarded_captures = self.guarded_captures.get(&plan.id);
        if same_backing && refine_entry.is_none() {
            return Err(lowering_error(
                LoweringErrorKind::UnsupportedNode,
                plan.instance.span(),
            ));
        }
        if (guarded_captures.is_some() || finite.is_some()) && refine_entry.is_none() {
            return Err(lowering_error(
                LoweringErrorKind::UnsupportedNode,
                plan.instance.span(),
            ));
        }
        let direct_calls = self.direct_capture_calls.get(&plan.instance.source_token());
        let scoped_caller =
            source_plan.has_scoped_calls(plan.instance.source_token()) || direct_calls.is_some();
        let pending_owned_callee = source_plan.is_pending_owned_instance(plan.instance.key());
        let pending_owned_body = pending_owned_callee
            || source_plan.has_pending_owned_calls(plan.instance.source_token());
        let thin_owned_body = source_plan.requires_thin_owned(plan.instance.source_token());
        guarded_route::guarded_caller_exclusivity(
            guarded_partial,
            plan.instance.span(),
            [
                scoped_caller,
                pending_owned_body,
                thin_owned_body,
                guarded_captures.is_some(),
                finite.is_some(),
                !refine_callables.is_empty(),
                same_backing,
            ],
        )?;
        if thin_owned_body
            && (pending_owned_body
                || scoped_caller
                || scoped.is_some()
                || mixed_loop.is_some()
                || finite.is_some()
                || guarded_captures.is_some())
        {
            return Err(lowering_error(
                LoweringErrorKind::UnsupportedNode,
                plan.instance.span(),
            ));
        }
        let identity_body = self
            .source_plan
            .requires_identity_refine(plan.instance.source_token());
        if (pending_owned_body
            || scoped_caller
            || scoped.is_some()
            || thin_owned_body
            || identity_body)
            && refine_entry.is_none()
        {
            return Err(lowering_error(
                LoweringErrorKind::UnsupportedNode,
                plan.instance.span(),
            ));
        }
        if pending_owned_callee {
            let missing = || lowering_error(LoweringErrorKind::MissingFact, plan.instance.span());
            let [(0, token)] = plan.instance.key().callable_arguments() else {
                return Err(missing());
            };
            let expected = callable_abi.token_type(source_plan, *token, plan.instance.span())?;
            let Some((_, parameters, modes, _, _)) = refine_entry.as_ref() else {
                return Err(missing());
            };
            let [first, _] = parameters.as_slice() else {
                return Err(missing());
            };
            if modes != &[ParameterMode::Value, ParameterMode::Borrow]
                || module
                    .function(plan.id)
                    .and_then(|func| func.entity(*first))
                    .map(|value| value.ty)
                    != Some(EntityType::Value(expected))
            {
                return Err(missing());
            }
        }
        if indexed.is_some() && refine_entry.is_none() {
            return Err(lowering_error(
                LoweringErrorKind::UnsupportedNode,
                plan.instance.span(),
            ));
        }
        let drop_index =
            if indexed.is_some_and(|route| route.caller == plan.instance.source_token()) {
                None
            } else {
                self.drop_index.as_ref()
            };
        if fold_iteration.is_some()
            && !refine_entry
                .as_ref()
                .is_some_and(|(_, _, modes, borrow_return, carrier_return)| {
                    modes
                        == &[
                            ParameterMode::Borrow,
                            ParameterMode::Value,
                            ParameterMode::Borrow,
                        ]
                        && borrow_return.is_none()
                        && carrier_return.is_none()
                })
        {
            return Err(lowering_error(
                LoweringErrorKind::InvalidModel,
                plan.instance.span(),
            ));
        }
        let mut compatibility = false;
        if let Some((entry, entities, modes, borrow_return, carrier_return)) = refine_entry {
            let refine_body = match &plan.body {
                FunctionPlanBody::Expression(expression) => {
                    crate::ssa::refine::RefineBody::Expression(*expression)
                }
                FunctionPlanBody::Block(statement) => {
                    crate::ssa::refine::RefineBody::Block(*statement)
                }
            };
            let inputs = crate::ssa::refine::RefineInputs {
                indexed_borrow_preparation: indexed.map(|route| route.prepared),
                direct_capture_worker: None,
                direct_capture_calls: direct_calls,
                nullable_lexical_resource: nullable_lexical_resource.map(|proof| super::nullable_lexical::prepare(proof, &plan, parsed, typed, (source_plan, function_ids), (module, types))).transpose()?,
                when_resource: when_resource.map(|proof| {
                    let span = plan.instance.span();
                    let fail = || lowering_error(LoweringErrorKind::InvalidModel, span);
                    let inner = types.intern(module, typed, proof.resource(), span)?;
                    if !matches!(module.type_kind(inner), Some(crate::ssa::model::SsaTypeKind::TaggedUnion {
                        ownership: crate::ssa::model::Ownership::MoveOnly, ..
                    })) { return Err(fail()); }
                    let nullable = module.add_inline_nullable_type(inner).map_err(|_| fail())?;
                    Ok((proof, nullable))
                }).transpose()?,
                partial_resource: partial_resource.map(|proof| {
                    let fail = || lowering_error(LoweringErrorKind::InvalidModel, plan.instance.span());
                    let key = source_plan.call_site(plan.instance.source_token(), proof.call())
                        .and_then(|call| call.dispatch_key()).ok_or_else(fail)?;
                    if key.target() != proof.callee() {
                        return Err(fail());
                    }
                    let callee = function_ids.get(key).copied().ok_or_else(fail)?;
                    let call_span = parsed.ast().expressions().get(proof.call().expression())
                        .map_err(|_| fail())?.span();
                    let ordinary = proof.ordinary();
                    let inner = types.intern(module, typed, proof.resource(), call_span)?;
                    // Peers must come from the verified acquisition/reverse
                    // order contract, not merely from a compatible owner layout.
                    let paired_peer = proof.second_close_error_drop().is_some();
                    let single_peer = ordinary.is_some() && proof.carrier_before_ordinary();
                    let inline_carrier = match module.type_kind(inner) {
                        Some(crate::ssa::model::SsaTypeKind::HeapOwner { .. }) => None,
                        Some(crate::ssa::model::SsaTypeKind::Aggregate {
                            ownership: crate::ssa::model::Ownership::MoveOnly, ..
                        }) if proof.propagation().is_some()
                            && (ordinary.is_none() || single_peer || paired_peer)
                            && (proof.additional_column().is_none() || paired_peer)
                            && proof.nested_reinit().is_none() && proof.early_exit().is_none()
                            && matches!(proof.callee(), UnitCallableTarget::Symbol(_)) =>
                        {
                            Some(module.add_inline_nullable_type(inner).map_err(|_| fail())?)
                        }
                        _ => return Err(fail()),
                    };
                    let named_ordinary = ordinary.map(|row| {
                        let lang_frontend::ownership_checking::UnitDropTarget::Named(other) = row.target()
                            else { return Err(fail()); };
                        Ok((other, row.value_origin()))
                    }).transpose()?;
                    let propagation = proof.propagation().map(|id| {
                        if id.source_unit() != item.source_unit() { return Err(fail()); }
                        Ok((id, parsed.ast().expressions().get(id.expression())
                            .map_err(|_| fail())?.span()))
                    }).transpose()?;
                        let reinit = proof.nested_reinit().map(|(control, replacement_arm, assignment, formation)| {
                            let arena = parsed.ast().expressions();
                            if ![control, assignment, formation].into_iter().all(|id| id.source_unit() == item.source_unit()) {
                                return Err(fail());
                            }
                            Ok(crate::ssa::refine::build::partial_resource::ReinitResourceInput {
                                control, replacement_arm,
                                assignment: arena.get(assignment.expression()).map_err(|_| fail())?.span(),
                                formation: arena.get(formation.expression()).map_err(|_| fail())?.span(),
                            })
                        }).transpose()?;
                    let early = proof.early_exit().map(|(control, drop)| {
                        let ordinary = ordinary.ok_or_else(fail)?;
                        if control.source_unit() != item.source_unit()
                            || reinit.is_some_and(|nested| nested.control == control)
                            || drop.target() != ordinary.target()
                            || drop.value_origin() != ordinary.value_origin() {
                            return Err(fail());
                        }
                        Ok(crate::ssa::refine::build::partial_resource::PartialResourceEarlyInput {
                            control, point: drop.point(),
                        })
                    }).transpose()?;
                    let additional_control = proof.additional_column().and_then(|column| column.separate_split().map(|(control, _)| control));
                    let additional = proof.additional_column().map(|column| {
                        let propagation = column.propagation().map(|id| {
                            if id.source_unit()!=item.source_unit() || additional_control.is_none()
                                || ordinary.is_some() != proof.second_close_error_drop().is_some()
                                || column.resource()!=proof.resource() || inline_carrier.is_none() { return Err(fail()); }
                            Ok((id,parsed.ast().expressions().get(id.expression()).map_err(|_| fail())?.span()))
                        }).transpose()?;
                        let point = if propagation.is_some() || proof.complementary_peer_drops().is_some() {
                            lang_frontend::ownership_checking::UnitDropPoint::ControlTransfer(proof.returned())
                        } else { ordinary.ok_or_else(fail)?.point() };
                        let key = source_plan.call_site(plan.instance.source_token(), column.call())
                            .and_then(|row| row.dispatch_key()).ok_or_else(fail)?;
                        if column.rank() != 0 || column.root() == proof.root()
                            || column.call().source_unit() != item.source_unit()
                            || key.target() != column.callee() {
                            return Err(fail());
                        }
                        let callee = function_ids.get(key).copied().ok_or_else(fail)?;
                        let call_span = parsed.ast().expressions().get(column.call().expression())
                            .map_err(|_| fail())?.span();
                        Ok((column.resource(), crate::ssa::refine::build::partial_resource::PartialResourceEdgeContract {
                            root: column.root(),
                            absent_arm: column.separate_split().map_or_else(
                                || if column.consumes_on_opposite_arm() { 1 - proof.absent_arm() } else { proof.absent_arm() },
                                |(_, arm)| arm,
                            ),
                            callee, call_span,
                            consumes_receiver: propagation.is_some(),
                            propagation, point, inline_carrier, ordinary: named_ordinary,
                        }))
                    }).transpose()?;
                    Ok(crate::ssa::refine::PartialResourceInput {
                        guarded: proof.guarded_complementary().map(|_|(item,proof)),
                        late_peer_errors: proof.late_peer_errors(),
                        three_owner_normal_drops: proof.three_owner_normal_drops(),
                        complementary_peer_drops: proof.complementary_peer_drops(),
                        propagation_drops: proof.propagation_drops(),
                        carrier_first: proof.carrier_before_ordinary(),
                        second_close_error_drop: proof.second_close_error_drop().copied(),
                        suffix_errors: proof.suffix_errors().map(|rows| rows.map(|row| row.point())),
                        control: proof.control(), additional, additional_control,
                        resource: proof.resource(),
                            reinit,
                        early,
                        edge: crate::ssa::refine::build::partial_resource::PartialResourceEdgeContract {
                            root: proof.root(), absent_arm: proof.absent_arm(), callee, call_span,
                            consumes_receiver: matches!(proof.callee(), UnitCallableTarget::Symbol(_)),
                            propagation,
                            point: lang_frontend::ownership_checking::UnitDropPoint::ControlTransfer(proof.returned()),
                            inline_carrier, ordinary: named_ordinary,
                        },
                    })
                }).transpose()?,
                loop_resource: loop_resource.map(|proof| {
                    use crate::ssa::refine::build::partial_resource::{LoopResourceInput, ResourceMoveEdge};
                    let fail = || lowering_error(LoweringErrorKind::InvalidModel, plan.instance.span());
                    let key = source_plan.call_site(plan.instance.source_token(), proof.call())
                        .and_then(|row| row.dispatch_key()).ok_or_else(fail)?;
                    if proof.callable() != item || key.target() != UnitCallableTarget::Declaration(proof.callee()) {
                        return Err(fail());
                    }
                    let callee = function_ids.get(key).copied().ok_or_else(fail)?;
                    let span = |id: lang_frontend::type_checking::UnitExpressionId| {
                        if id.source_unit() != item.source_unit() { return Err(fail()); }
                        Ok(parsed.ast().expressions().get(id.expression()).map_err(|_| fail())?.span())
                    };
                    Ok(LoopResourceInput {
                        statement: proof.loop_statement(), body: proof.body(),
                        cleanup: proof.cleanup(), condition: proof.condition(),
                        control: proof.control(), formed: proof.formed(), original: proof.original(),
                        formation_span: span(proof.formed())?, resource: proof.resource(),
                        edge: ResourceMoveEdge {
                            root: proof.root(), absent_arm: proof.absent_arm(), callee, call_span: span(proof.call())?,
                            consumes_receiver: false,
                            propagation: None,
                        },
                    })
                }).transpose()?,
                sources,
                parsed,
                while_scopes: &while_scopes[plan.instance.source_unit().index()],
                source_unit: plan.instance.source_unit(),
                names,
                typed,
                owned: fold_iteration.unwrap_or(owned),
                owned_receiver_sequence_facts: Some(&self.owned_receiver_sequence_facts),
                single_receiver_receipts: Some(&self.single_receiver_receipts),
                single_receiver_facts: Some(&self.single_receiver_facts),
                drop_index,
                constant_owned,
                function_ids,
                callable_returns,
                known_functions,
                source_plan,
                source_token: plan.instance.source_token(),
                references: &references,
                function_item: Some(plan.function_item),
                function_owner: plan.instance.owner(),
                body: refine_body,
                return_type: plan.return_type,
                receiver: plan.receiver.as_ref().map(|receiver| {
                    crate::ssa::refine::RefineReceiver {
                        owner: receiver.owner,
                        ty: receiver.ty,
                        mode: receiver.mode,
                    }
                }),
                parameters: plan.parameter_symbols.clone(),
                modes,
                span: plan.instance.span(),
                substitutions: plan.instance.substitutions(),
                static_self: plan.instance.key().static_self(),
                callables: &refine_callables,
                guarded_captures,
                previous_choices: self.previous_choices.get(&plan.id),
                mixed_owned_break: self.mixed_owned_breaks.get(&plan.instance.source_token()),
                mixed_owned_wrapper: self.mixed_owned_wrappers.get(&plan.instance.source_token()),
                alternative_owned: self.alternative_owned.get(&plan.instance.source_token()),
                rotating: self.rotating.get(&plan.instance.source_token()),
                views: callable_abi.views(),
                stored_callables: callable_abi.stored(),
                borrow_return,
                carrier_return,
            };
            if let Some(receipt) = scoped {
                crate::ssa::refine::prepare_types(&inputs, types, module)?;
                let refine_types = crate::ssa::refine::RefineTypes {
                    type_ids: types.type_ids(),
                    heap_payloads: types.heap_payloads(),
                    field_indices: types.field_indices(),
                    enum_payloads: types.enum_payloads(),
                    map_results: &module.map_results,
                    nullable_maps: &module.nullable_maps,
                    ssa_types: &module.types,
                    scoped_owner_type,
                };
                let function = module.functions.get_mut(plan.id.index()).ok_or_else(|| {
                    lowering_error(LoweringErrorKind::MissingFact, plan.instance.span())
                })?;
                let result = crate::ssa::refine::lower_scoped_worker(
                    &inputs,
                    function,
                    entry,
                    &entities,
                    &refine_types,
                    receipt,
                );
                #[cfg(test)]
                if result.is_ok() {
                    super::compatibility_census::completed("scoped-worker", function);
                }
                #[cfg(feature = "project-route-observation-test-support")]
                if result.is_ok() {
                    super::generated_source_identity::project::refined(
                        function,
                        Some(crate::project_route_observation::ProjectSourceRole::ScopedWorker),
                    );
                }
                return result;
            }
            if let Some(mixed) = mixed_loop {
                return super::orchestrate::mixed_loop::emit(
                    mixed,
                    inputs,
                    types,
                    module,
                    plan.id,
                    entry,
                    &entities,
                    scoped_owner_type,
                );
            }
            let route = crate::ssa::refine::route(&inputs);
            #[cfg(test)]
            crate::ssa::refine::n09_scalar_probe::route(&inputs, &route);
            #[cfg(test)]
            crate::ssa::refine::route_gate_trace::chosen(inputs.span, &route);
            #[cfg(test)]
            if crate::ssa::refine::map_replacement_probe::original(&inputs) {
                let decision = match &route {
                    CallableRoute::Refine => "refine",
                    CallableRoute::Compatibility => "compatibility",
                    CallableRoute::OwnedNested(_) => "owned-nested",
                    CallableRoute::ForcedPerFamily => "forced-per-family",
                };
                eprintln!(
                    "map-replacement-planned-body span={:?} chosen={decision}",
                    inputs.span
                );
            }
            if fold_iteration.is_some() && !matches!(route, CallableRoute::Refine) {
                return Err(lowering_error(
                    LoweringErrorKind::UnsupportedNode,
                    inputs.span,
                ));
            }
            if indexed.is_some() && !matches!(route, CallableRoute::Refine) {
                return Err(lowering_error(
                    LoweringErrorKind::UnsupportedNode,
                    inputs.span,
                ));
            }
            if (pending_owned_body
                || scoped_caller
                || prepared_resource
                || thin_owned_body
                || identity_body)
                && !matches!(route, CallableRoute::Refine)
            {
                return Err(lowering_error(
                    LoweringErrorKind::UnsupportedNode,
                    inputs.span,
                ));
            }
            compatibility = matches!(route, CallableRoute::Compatibility);
            if same_backing && !matches!(route, CallableRoute::Refine) {
                return Err(lowering_error(
                    LoweringErrorKind::UnsupportedNode,
                    inputs.span,
                ));
            }
            let comma_when = matches!(inputs.body, crate::ssa::refine::RefineBody::Block(body)
                if inputs.owned.comma_when_cleanup(lang_frontend::type_checking::UnitStatementId::new(
                    inputs.source_unit, body)).is_some());
            if finite.is_some() && !matches!(route, CallableRoute::Refine) {
                return Err(lowering_error(
                    LoweringErrorKind::UnsupportedNode,
                    inputs.span,
                ));
            }
            if compatibility
                && (guarded_captures.is_some()
                    || inputs.previous_choices.is_some()
                    || inputs.mixed_owned_break.is_some()
                    || inputs.mixed_owned_wrapper.is_some()
                    || inputs.alternative_owned.is_some()
                    || inputs.rotating.is_some()
                    || inputs.single_receiver_facts.is_some_and(|facts| {
                        facts.requires_member_entry_scalar(inputs.owned, &inputs.parameters)
                    })
                    || comma_when)
            {
                return Err(lowering_error(
                    LoweringErrorKind::UnsupportedNode,
                    inputs.span,
                ));
            }
            #[cfg(test)]
            if compatibility && crate::ssa::refine::initializer_probe::requested(inputs.span) {
                crate::ssa::refine::prepare_types(&inputs, types, module)?;
                let refine_types = crate::ssa::refine::RefineTypes {
                    type_ids: types.type_ids(),
                    heap_payloads: types.heap_payloads(),
                    field_indices: types.field_indices(),
                    enum_payloads: types.enum_payloads(),
                    map_results: &module.map_results,
                    nullable_maps: &module.nullable_maps,
                    ssa_types: &module.types,
                    scoped_owner_type,
                };
                crate::ssa::refine::initializer_probe::inspect(&inputs, &entities, &refine_types);
            }
            if let CallableRoute::Refine | CallableRoute::OwnedNested(_) = route {
                let selected = match route {
                    CallableRoute::OwnedNested(site) => Some(site),
                    _ => None,
                };
                crate::ssa::refine::prepare_types(&inputs, types, module)?;
                let function = module
                    .functions
                    .get_mut(plan.id.index())
                    .expect("planned unit function must exist");
                let refine_types = crate::ssa::refine::RefineTypes {
                    type_ids: types.type_ids(),
                    heap_payloads: types.heap_payloads(),
                    field_indices: types.field_indices(),
                    enum_payloads: types.enum_payloads(),
                    map_results: &module.map_results,
                    nullable_maps: &module.nullable_maps,
                    ssa_types: &module.types,
                    scoped_owner_type,
                };
                #[cfg(test)]
                if crate::ssa::refine::initializer_probe::requested(inputs.span) {
                    crate::ssa::refine::initializer_probe::inspect(
                        &inputs,
                        &entities,
                        &refine_types,
                    );
                }
                #[cfg(any(test, feature = "project-route-observation-test-support"))]
                let owned_nested = selected.is_some();
                crate::ssa::refine::lower_routed(
                    &inputs,
                    function,
                    entry,
                    &entities,
                    &refine_types,
                    selected,
                )?;
                #[cfg(test)]
                super::compatibility_census::completed(
                    if owned_nested {
                        "owned-nested"
                    } else {
                        "refine"
                    },
                    function,
                );
                #[cfg(feature = "project-route-observation-test-support")]
                super::generated_source_identity::project::refined(
                    function,
                    owned_nested.then_some(
                        crate::project_route_observation::ProjectSourceRole::OwnedNested,
                    ),
                );
                return Ok(());
            }
        }
        if scoped.is_some() || scoped_caller || prepared_resource {
            return Err(lowering_error(
                LoweringErrorKind::UnsupportedNode,
                plan.instance.span(),
            ));
        }
        let function = module
            .functions
            .get_mut(plan.id.index())
            .expect("planned unit function must exist");
        let block = function
            .entry_block()
            .expect("planned unit function has an entry block");
        let parameters = function
            .block(block)
            .expect("entry block exists")
            .parameters
            .clone();
        if parameters.len() != plan.parameter_symbols.len() + usize::from(plan.receiver.is_some()) {
            return Err(lowering_error(
                LoweringErrorKind::InvalidModel,
                plan.instance.span(),
            ));
        }
        // Inout parameters and Inout receivers are lowered only by the refinement layer (SPEC-0358).
        if let Some(parameter) = plan.inout_parameter {
            return Err(lowering_error(
                LoweringErrorKind::UnsupportedNode,
                parameter,
            ));
        }
        if let Some(receiver) = plan
            .receiver
            .filter(|receiver| receiver.mode == ParameterMode::Inout)
        {
            return Err(lowering_error(
                LoweringErrorKind::UnsupportedNode,
                receiver.origin,
            ));
        }
        let (current_receiver, parameters) = match (plan.receiver, parameters.split_first()) {
            (Some(receiver), Some((entity, parameters)))
                if receiver.entity_type
                    == function
                        .entity(*entity)
                        .map(|data| data.ty)
                        .ok_or_else(|| {
                            lowering_error(LoweringErrorKind::InvalidModel, plan.instance.span())
                        })? =>
            {
                (
                    Some(ReceiverBinding {
                        owner: receiver.owner,
                        mode: receiver.mode,
                        template_ty: receiver.template_ty,
                        ty: receiver.ty,
                        entity: *entity,
                        origin: receiver.origin,
                    }),
                    parameters,
                )
            }
            (None, _) => (None, parameters.as_slice()),
            _ => {
                return Err(lowering_error(
                    LoweringErrorKind::InvalidModel,
                    plan.instance.span(),
                ));
            }
        };
        let mut bindings = BTreeMap::new();
        let mut borrow_bindings = BTreeMap::new();
        let mut entry_boolean_roots = std::collections::BTreeSet::new();
        for (param_index, (symbol, entity)) in plan
            .parameter_symbols
            .into_iter()
            .zip(parameters.iter().copied())
            .enumerate()
        {
            let arg_no = u32::try_from(param_index + 1).ok();
            if let Some((name, param_span)) =
                crate::ssa::debug_locals::symbol_debug_info(names, symbol)
            {
                function.add_debug_local_for_symbol(
                    symbol,
                    name,
                    entity,
                    arg_no,
                    Origin::Source(param_span),
                );
            }
            match entity {
                EntityId::Value(value) => {
                    bindings.insert(symbol, LoweredValue::Value(value));
                }
                EntityId::Loan(loan) => {
                    if matches!(function.entity(entity).map(|data| data.ty),
                        Some(EntityType::Loan { kind: LoanKind::Shared, target })
                            if matches!(module.types.get(target.index()),
                                Some(crate::ssa::model::SsaTypeKind::Boolean)))
                    {
                        entry_boolean_roots.insert(symbol);
                    }
                    borrow_bindings.insert(symbol, loan);
                }
                EntityId::Place(_) => {
                    return Err(lowering_error(
                        LoweringErrorKind::InvalidModel,
                        plan.instance.span(),
                    ));
                }
            }
        }
        let mut lowerer = UnitExpressionLowerer {
            migrated_family_compatibility: compatibility,
            sources,
            parsed,
            source_unit: plan.instance.source_unit(),
            names,
            typed,
            owned,
            constant_owned,
            function_ids,
            source_plan,
            callable_abi,
            source_token: plan.instance.source_token(),
            type_ids: types.type_ids(),
            heap_payloads: types.heap_payloads(),
            map_results: &module.map_results,
            nullable_maps: &module.nullable_maps,
            ssa_types: &module.types,
            field_indices: types.field_indices(),
            substitutions: plan.instance.substitutions(),
            static_self: plan.instance.key().static_self(),
            references: &references,
            function,
            block,
            bindings,
            borrow_bindings,
            entry_boolean_roots,
            nullable_proofs: BTreeMap::new(),
            non_null_use_spans: self.non_null_use_spans,
            current_receiver,
            consumed_receiver: None,
            closure_binding_context: false,
            callable_plans,
            temporaries: BTreeMap::new(),
            pending_operands: Vec::new(),
            pending_call_frames: Vec::new(),
            loops: Vec::new(),
            return_type: plan.return_type,
        };
        lowerer.emit_drops(UnitDropPoint::FunctionEntry(UnitItemId::new(
            plan.instance.source_unit(),
            plan.function_item,
        )))?;
        // `borrow_return` and `carrier_return` functions lower through `ssa::refine` (SPEC-0393).
        if lowerer.function.borrow_return.is_some() || lowerer.function.carrier_return.is_some() {
            return Err(lowering_error(
                LoweringErrorKind::UnsupportedNode,
                plan.instance.span(),
            ));
        }
        let (mut result, result_expression) = match plan.body {
            FunctionPlanBody::Expression(expression) => {
                (lowerer.lower(expression)?, Some(expression))
            }
            FunctionPlanBody::Block(statement) => (lowerer.lower_statement(statement)?, None),
        };
        if result == LoweredValue::Diverged {
            #[cfg(any(test, feature = "project-route-observation-test-support"))]
            record_completed_legacy(compatibility, lowerer.function);
            return Ok(());
        }
        if let (Some(expression), LoweredValue::Value(value)) = (result_expression, result) {
            let (value, transferred) = lowerer.adapt_owned_value_to_expected(
                expression,
                value,
                plan.return_type,
                plan.instance.span(),
            )?;
            if !transferred {
                lowerer.transfer_owned_expression(expression, value, plan.instance.span())?;
            }
            result = LoweredValue::Value(value);
        }
        if let Some(expression) = result_expression {
            lowerer.emit_drops(UnitDropPoint::ControlTransfer(UnitExpressionId::new(
                plan.instance.source_unit(),
                expression,
            )))?;
        }
        let values = lowerer.return_values(result, plan.instance.span())?;
        lowerer
            .function
            .set_terminator(
                lowerer.block,
                TerminatorKind::Return { values },
                Origin::Source(plan.instance.span()),
            )
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, plan.instance.span()))?;

        #[cfg(any(test, feature = "project-route-observation-test-support"))]
        record_completed_legacy(compatibility, lowerer.function);
        Ok(())
    }
}
#[cfg(any(test, feature = "project-route-observation-test-support"))]
fn record_completed_legacy(explicit_compatibility: bool, function: &crate::ssa::model::Function) {
    #[cfg(feature = "project-route-observation-test-support")]
    super::generated_source_identity::project::legacy(function, explicit_compatibility);
    #[cfg(test)]
    super::compatibility_census::completed(
        if explicit_compatibility {
            "compatibility"
        } else {
            "legacy-no-refine-entry"
        },
        function,
    );
}

/// Index original typed narrowed uses for both ordinary and experimental body routes.
pub(super) fn non_null_use_spans(
    typed: &CompilationUnitTypes,
    parsed_by_source: &[&ParsedFile],
) -> Result<BTreeMap<(UnitSymbolId, usize), Span>, LoweringError> {
    let mut non_null_use_spans = BTreeMap::new();
    for fact in typed.non_null_uses() {
        let expression = fact.expression();
        let root = fact.symbol();
        if expression.source_unit() == root.source_unit() {
            let span = parsed_by_source
                .get(expression.source_unit().index())
                .and_then(|parsed| parsed.ast().expressions().get(expression.expression()).ok())
                .ok_or(LoweringError {
                    kind: LoweringErrorKind::MissingFact,
                    span: None,
                })?
                .span();
            non_null_use_spans.insert((root, span.start()), span);
        }
    }

    Ok(non_null_use_spans)
}

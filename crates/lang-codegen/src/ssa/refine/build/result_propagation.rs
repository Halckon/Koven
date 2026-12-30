//! Builtin Result propagation using the exact frontend carrier and payload identities.
use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action, UnitIterationExitKind,
        UnitIterationExitPlan, UnitLoanTarget,
    },
    source::Span,
    type_checking::{
        IterationProvider, UnitExpressionId, UnitResultPropagationDescriptor, UnitTypeId,
    },
};

use super::{Builder, IndexReceiver, Lowered};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, ScalarConstant},
    refine::body::{RAbort, ROp, RTerm, Slot},
};

impl Builder<'_, '_> {
    pub(super) fn result_propagation(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .result_propagation(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let operand_carrier = self.c(descriptor.operand_carrier());
        let return_carrier = self.c(descriptor.return_carrier());
        let operand = descriptor.operand();
        if operand.source_unit() != self.inputs.source_unit
            || return_carrier != self.inputs.return_type
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let Some(owner) = self.required(operand.expression())? else {
            self.unreachable_drop_points
                .push(UnitDropPoint::ControlTransfer(id));
            return Ok(Lowered::Diverged);
        };
        // Both successors consume the moved carrier, independently of their exit cleanup.
        self.deliver(operand.expression());
        let exit = UnitDropPoint::ControlTransfer(id);
        let mut checked_drops = Vec::new();
        if let Some(proof) = self.inputs.partial_resource.filter(|proof| {
            proof
                .edge
                .propagation
                .is_some_and(|(propagation, _)| propagation == id)
        }) {
            let actual = self.collect_drops(exit);
            if !checked_drops.is_empty() || actual.len() != proof.propagation_drops.len() {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            for (expected, (_, target, origin)) in proof.propagation_drops.iter().zip(actual) {
                let UnitDropTarget::Named(symbol) = target else {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                };
                if expected.point() != exit
                    || expected.is_conditional_temporary()
                    || expected.target() != target
                    || expected.value_origin() != origin
                {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                }
                let slot = *self
                    .bindings
                    .get(&symbol)
                    .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
                checked_drops.push((slot, origin));
            }
        }
        let late_carrier = if let Some((_, expected)) = self
            .inputs
            .partial_resource
            .and_then(|proof| proof.late_peer_errors)
            .and_then(|rows| rows.into_iter().find(|(at, _)| *at == id))
        {
            let invalid = || error(LoweringErrorKind::InvalidModel, span);
            let slot = self.late_peer_error_carrier(exit, span)?;
            let actual = self.collect_drops(exit);
            if !checked_drops.is_empty() || actual.len() != usize::from(expected.is_some()) {
                return Err(invalid());
            }
            if let Some(row) = expected {
                let [(_, UnitDropTarget::Named(symbol), origin)] = actual.as_slice() else {
                    return Err(invalid());
                };
                let peer = *self.bindings.get(symbol).ok_or_else(invalid)?;
                if peer == slot
                    || peer == owner
                    || row.is_conditional_temporary()
                    || row.point() != exit
                    || row.target() != UnitDropTarget::Named(*symbol)
                    || row.value_origin() != *origin
                {
                    return Err(invalid());
                }
                checked_drops.push((peer, *origin));
            }
            if owner == slot {
                return Err(invalid());
            }
            Some(slot)
        } else {
            None
        };
        let pending_receiver_state =
            !self.temporaries.is_empty() || !self.index_receiver_loans.is_empty();
        #[cfg(test)]
        super::v1_1501_observation::guard(self, id, span, || {
            [
                self.result_exit_covers_iterations(id),
                !pending_receiver_state
                    || self.get_or_null_exit_covers_receivers(exit)
                    || self.exit_covers_pending_temporaries(exit),
                self.propagation_closes_place_bindings(exit),
            ]
        });
        if !self.result_exit_covers_iterations(id)
            || (pending_receiver_state
                && !self.get_or_null_exit_covers_receivers(exit)
                && !self.exit_covers_pending_temporaries(exit))
            || !self.propagation_closes_place_bindings(exit)
        {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        let (_, variant, _) = self.variant(operand_carrier, descriptor.success_case(), span)?;
        let is_success = self.variant_test(owner, variant, false, span)?;
        let success = self.body.block();
        let failure = self.body.block();
        self.terminate(
            RTerm::Branch {
                condition: is_success,
                when_true: success,
                when_false: failure,
            },
            span,
        )?;

        // 失败边与 `return` 一样结束外层调用的待定实参借用和全部活动视图；成功边继续
        // 持有它们，所以在失败边消费前快照、返回后恢复（同 if/when 分支的视图恢复）。
        let continuing_views = self.active_views.clone();
        let continuing_call_loans = self.pending_call_loans.clone();
        self.enter(failure);
        let returned = if operand_carrier == return_carrier {
            owner
        } else {
            self.transfer_result_error(owner, descriptor, operand_carrier, return_carrier, span)?
        };
        self.end_enclosing_index_receiver_loans(span)?;
        let drop_start = self.body.blocks[failure.0].statements.len();
        self.finish_return_drops(exit, span)?;
        if let Some(slot) = late_carrier {
            self.push(ROp::Drop { owner: slot }, Vec::new(), span)?;
            checked_drops.push((slot, span));
        }
        if !checked_drops.is_empty() {
            if self.current(span)? != failure {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            let drops = self.body.blocks[failure.0].statements[drop_start..]
                .iter()
                .filter_map(|stmt| match stmt.op {
                    ROp::Drop { owner } => Some((owner, stmt.span)),
                    _ => None,
                });
            if !drops.eq(checked_drops) {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
        }
        // return 只在失败边逆序清理插值前缀，成功边仍用原有前缀继续拼接。
        self.owner_return(expression, Some(returned), false, span)?;
        self.active_views = continuing_views;
        self.pending_call_loans = continuing_call_loans;

        self.enter(success);
        self.result_payload_value(
            owner,
            operand_carrier,
            descriptor.success_case(),
            descriptor.success_field(),
            self.c(descriptor.success_type()),
            span,
        )
        .map(Lowered::Value)
    }

    /// Only ordinary place bindings with an explicit Err edge end can be
    /// retired by finish_return_drops without consuming the Ok path state.
    fn propagation_closes_place_bindings(&self, exit: UnitDropPoint) -> bool {
        let facts = self.inputs.owned.borrow_results();
        self.result_source_loans.keys().all(|symbol| {
            self.borrowed.contains_key(symbol)
                && !self.range_views.contains_key(symbol)
                && facts.bindings().iter().any(|fact| {
                    fact.binding() == *symbol
                        && fact.source_loan().is_none()
                        && matches!(fact.origin(), UnitLoanTarget::Place(_))
                })
                && facts
                    .ends()
                    .iter()
                    .any(|end| end.binding() == *symbol && end.point() == exit)
        })
    }

    /// Ok retains the iteration loans. On Err, `finish_return_drops` consumes
    /// the checked return plan exactly once, even across nested providers.
    fn result_exit_covers_iterations(&self, id: UnitExpressionId) -> bool {
        // 来源借自判空视图时，返回清理先归还来源再归还该视图。
        let covers = |source: Option<&UnitLoanTarget>,
                      source_view: Option<Slot>,
                      exits: &[UnitIterationExitPlan],
                      finish: &[Action]| {
            let simple_source = match source {
                Some(UnitLoanTarget::Place(place)) => self.active_view(place.root()) == source_view,
                Some(UnitLoanTarget::Temporary(_)) => true,
                _ => false,
            };
            simple_source
                && exits.iter().any(|exit| {
                    exit.kind() == UnitIterationExitKind::Return(id)
                        && exit.point() == UnitDropPoint::ControlTransfer(id)
                        && exit
                            .actions()
                            .windows(finish.len())
                            .any(|part| part == finish)
                })
        };
        self.loops.iter().all(|frame| {
            let statement = frame.statement;
            if let Some(map) = frame.map_for {
                let Some(plan) = self.inputs.owned.map_iteration(statement) else {
                    return false;
                };
                // Map has two independent component loans and no element loan.
                let finish = [
                    Action::EndBinding {
                        statement,
                        symbol: map.value_binding,
                    },
                    Action::EndBinding {
                        statement,
                        symbol: map.key_binding,
                    },
                    Action::FinishProvider(statement),
                    Action::EndSource(statement),
                ];
                return self.borrowed.get(&map.key_binding) == Some(&map.key_loan)
                    && self.borrowed.get(&map.value_binding) == Some(&map.value_loan)
                    && covers(plan.source(), map.source_view, plan.exits(), &finish);
            }
            let Some(seq) = frame.seq_for else {
                return true;
            };
            let Some(plan) = self.inputs.ordinary_iteration(statement) else {
                return false;
            };
            let finish = [
                Action::EndElement(statement),
                Action::FinishProvider(statement),
                Action::EndSource(statement),
            ];
            matches!(
                plan.descriptor().provider(),
                IterationProvider::Sequential(_)
            ) && covers(plan.source(), seq.source_view, plan.exits(), &finish)
        })
    }

    /// SPEC-0968 H4：失败边上每个待定的 MoveOnly 临时值（例如已形成、尚未交付给调用的
    /// `Pair` 实参或接收者）都恰有一条该出口的 Temporary drop 事实，由出口清理逐个析构；
    /// 没有索引接收者状态时，这与 `return` 跳出待定调用的清理相同。
    fn exit_covers_pending_temporaries(&self, exit: UnitDropPoint) -> bool {
        if !self.index_receivers.is_empty() || !self.index_receiver_loans.is_empty() {
            return false;
        }
        let mut pending = self.temporaries.values().copied().collect::<BTreeSet<_>>();
        let mut covered = BTreeSet::new();
        for (_, target, _) in self.collect_drops(exit) {
            if let UnitDropTarget::Temporary(temporary) = target
                && let Some(owner) = self.temporaries.get(&temporary)
                && !covered.insert(*owner)
            {
                return false;
            }
        }
        pending.retain(|owner| !covered.contains(owner));
        pending.is_empty()
    }

    fn get_or_null_exit_covers_receivers(&self, exit: UnitDropPoint) -> bool {
        if !self.loops.is_empty() || self.index_receivers.is_empty() {
            return false;
        }
        let mut receiver_owners = BTreeSet::new();
        for receiver in &self.index_receivers {
            let IndexReceiver::GetOrNull { temporary } = receiver else {
                return false;
            };
            receiver_owners.extend(*temporary);
        }
        // Grouped expressions may register several identities for the same owner slot.
        if self.temporaries.values().copied().collect::<BTreeSet<_>>() != receiver_owners {
            return false;
        }
        self.collect_drops(exit)
            .into_iter()
            .filter_map(|(_, target, _)| match target {
                UnitDropTarget::Temporary(temporary) => self.temporaries.get(&temporary),
                _ => None,
            })
            .all(|owner| receiver_owners.remove(owner))
            && receiver_owners.is_empty()
    }

    fn transfer_result_error(
        &mut self,
        owner: Slot,
        descriptor: UnitResultPropagationDescriptor,
        operand_carrier: UnitTypeId,
        return_carrier: UnitTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let error_case = descriptor.error_case();
        let error_field = descriptor.error_field();
        let (_, operand_variant, _) = self.variant(operand_carrier, error_case, span)?;
        let (tagged, variant, aggregate) = self.variant(return_carrier, error_case, span)?;
        if self.types.field_indices.get(&(return_carrier, error_field)) != Some(&0) {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }

        // TaggedTake requires positive evidence for the exact active variant and owner.
        // Since the trusted Result declares only Ok and Err, the other edge cannot occur.
        let is_error = self.variant_test(owner, operand_variant, false, span)?;
        let active = self.body.block();
        let invalid = self.body.block();
        self.terminate(
            RTerm::Branch {
                condition: is_error,
                when_true: active,
                when_false: invalid,
            },
            span,
        )?;
        self.enter(invalid);
        self.terminate(RTerm::Abort(RAbort::UnmatchedWhen), span)?;
        self.enter(active);

        let field = self.result_payload_value(
            owner,
            operand_carrier,
            error_case,
            error_field,
            self.c(descriptor.error_type()),
            span,
        )?;
        let payload = self.value(
            ROp::AggregateConstruct {
                aggregate,
                fields: vec![field],
            },
            EntityType::Value(aggregate),
            span,
        )?;
        self.value(
            ROp::TaggedConstruct {
                tagged,
                variant,
                payload,
            },
            EntityType::Value(tagged),
            span,
        )
    }

    fn result_payload_value(
        &mut self,
        owner: Slot,
        carrier: UnitTypeId,
        case: UnitSymbolId,
        field: UnitSymbolId,
        field_type: UnitTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let (_, variant, payload) = self.variant(carrier, case, span)?;
        let field = *self
            .types
            .field_indices
            .get(&(carrier, field))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let ty = self.payload_ssa_type(field_type, span)?;
        let aggregate = if self.move_only(carrier) {
            if field != 0 {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
            Some(self.value(
                ROp::TaggedTake { owner, variant },
                EntityType::Value(payload),
                span,
            )?)
        } else {
            None
        };
        // Unit has no payload bits, but its tagged owner is still consumed above.
        if self.is_unit(field_type) {
            return self.value(
                ROp::Constant(ScalarConstant::Unit),
                EntityType::Value(ty),
                span,
            );
        }
        if let Some(aggregate) = aggregate {
            let access = if self.move_only(field_type) {
                ROp::AggregateExplode { aggregate }
            } else {
                ROp::AggregateCopyExplode { aggregate }
            };
            return self.value(access, EntityType::Value(ty), span);
        }
        let payload = self.value(
            ROp::TaggedPayloadPlace { owner, variant },
            EntityType::Place(payload),
            span,
        )?;
        let field = self.value(
            ROp::FieldPlace {
                base: payload,
                field,
            },
            EntityType::Place(ty),
            span,
        )?;
        self.value(ROp::ReadPlace { place: field }, EntityType::Value(ty), span)
    }
}

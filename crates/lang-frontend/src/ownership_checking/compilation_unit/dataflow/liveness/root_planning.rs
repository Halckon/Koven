//! Source-order root validation and drop-planner publication.

use super::{Checker, OwnershipCheckingError, build};

impl Checker<'_> {
    #[cfg(test)]
    pub(in super::super) fn run(
        &mut self,
    ) -> Result<super::super::drop_planner::Analysis, OwnershipCheckingError> {
        self.run_with_type_validity(self.typed.has_valid_type_facts())
    }

    pub(in super::super) fn run_with_type_validity(
        &mut self,
        type_facts_valid: bool,
    ) -> Result<super::super::drop_planner::Analysis, OwnershipCheckingError> {
        // The per-source delivery suffix is finalized by this traversal.
        self.relay_deliveries.take();
        for (item, _) in self.parsed.ast().items().iter() {
            self.collect_mutability(item)?;
        }
        if !self.constant_control {
            self.same_backing_ranges = self.same_backing_candidates();
        }
        let liveness = build(self, false)?;
        self.expression_live_after = liveness.expression_after;
        self.if_branch_live_in = liveness.if_branch_live_in;
        self.when_entry_live_in = liveness.when_entry_live_in;
        self.statement_live_after = liveness.statement_after;
        if let Err(error) = self.check_roots_before_drop_planning() {
            self.receiver_activations.clear();
            return Err(error);
        }
        self.plan_checked_roots(type_facts_valid)
    }

    // Do not keep Planner result/receipt slots live during recursive
    // ownership traversal. This is the original source-order root loop.
    #[inline(never)]
    fn check_roots_before_drop_planning(&mut self) -> Result<(), OwnershipCheckingError> {
        for &root in self.parsed.roots() {
            self.active_same_backing_item = Some(crate::type_checking::UnitItemId::new(
                self.source_unit,
                root,
            ));
            let checked = self.check_item(root, super::super::State::default());
            self.active_same_backing_item = None;
            checked?;
        }
        Ok(())
    }

    #[inline(never)]
    fn plan_checked_roots(
        &mut self,
        type_facts_valid: bool,
    ) -> Result<super::super::drop_planner::Analysis, OwnershipCheckingError> {
        let marker_obstruction = self.hold_nested_shared_obstruction();
        let (mut obstruction, mut rotating, mut direct_obstruction) = (None, None, None);
        let result = (|| {
            let named = if self.test_state.conditional_break_requested {
                super::super::conditional_break::plan(self)?
            } else {
                None
            };
            if named.is_none() {
                obstruction = super::super::finite_mode::hold_obstruction(self);
                if obstruction.is_none() {
                    rotating = super::super::rotation_candidate::begin_named_plan(self);
                }
            }
            let direct_site = if named.is_none() && obstruction.is_none() && rotating.is_none() {
                let (watch, held) = super::super::named_direct::begin(self);
                direct_obstruction = held;
                watch
            } else {
                None
            };
            if self.diagnostics.is_empty() && type_facts_valid {
                let plan = match (named, direct_site) {
                    (Some(plan), None) => plan,
                    (None, Some(site)) => super::super::drop_planner::plan_direct(self, site)?,
                    (None, None) => super::super::drop_planner::plan(self)?,
                    (Some(_), Some(_)) => unreachable!("exclusive named body"),
                };
                if self.veto_nested_borrow_returns(&plan.nested_return_seals)? {
                    return Ok(super::super::drop_planner::Analysis::default());
                }
                if let Some(missing) =
                    self.conditional_family_mismatch(&plan.conditional_range_seals)
                {
                    let span = self
                        .parsed
                        .ast()
                        .expressions()
                        .get(missing.expression())?
                        .span();
                    self.emit_borrow_binding_diagnostic(
                        crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                        "conditional Range custody is not proven on both exits",
                        span,
                    )?;
                    return Ok(super::super::drop_planner::Analysis::default());
                }
                if plan.deferred.is_empty() && !self.normal_member_receivers.is_empty() {
                    let mut proved = std::collections::BTreeMap::new();
                    for transaction in &plan.borrow_call_transports {
                        if let Some(receiver) = transaction.member_receiver() {
                            let [child, _] = transaction.ended_loans();
                            proved
                                .entry((child.call(), child.argument()))
                                .and_modify(|prior| *prior = None)
                                .or_insert(Some(receiver));
                        }
                    }
                    let missing =
                        self.normal_member_receivers
                            .iter()
                            .find_map(|(key, expected)| {
                                (expected.as_ref().is_none_or(|row| {
                                    proved.get(key).copied().flatten() != Some(row)
                                }))
                                .then_some(key.1)
                            });
                    if let Some(argument) = missing {
                        let span = self
                            .parsed
                            .ast()
                            .expressions()
                            .get(argument.expression())?
                            .span();
                        self.emit_borrow_binding_diagnostic(
                            crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                            "member borrow result normal retirement is not proven",
                            span,
                        )?;
                        return Ok(super::super::drop_planner::Analysis::default());
                    }
                }
                if let Some(missing) =
                    self.mismatched_paired_range_retirement(&plan.paired_range_retirements)
                {
                    let span = self
                        .parsed
                        .ast()
                        .expressions()
                        .get(missing.expression())?
                        .span();
                    self.emit_borrow_binding_diagnostic(
                        crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                        "paired Range continuation is not proven on both exits",
                        span,
                    )?;
                    return Ok(super::super::drop_planner::Analysis::default());
                }
                if plan.deferred.is_empty()
                    && plan.return_borrow_retirements.len() != self.return_borrow_candidates.len()
                {
                    let proved = plan
                        .return_borrow_retirements
                        .iter()
                        .map(|fact| (fact.consumer.call(), fact.consumer.argument()))
                        .collect::<std::collections::BTreeSet<_>>();
                    let missing: Vec<_> = self
                        .return_borrow_candidates
                        .keys()
                        .copied()
                        .filter(|key| !proved.contains(key))
                        .collect();
                    for (_, argument) in missing {
                        let span = self
                            .parsed
                            .ast()
                            .expressions()
                            .get(argument.expression())?
                            .span();
                        self.emit_borrow_binding_diagnostic(
                            crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                            "caller borrow result return retirement is not proven",
                            span,
                        )?;
                    }
                    Ok(super::super::drop_planner::Analysis::default())
                } else {
                    Ok(plan)
                }
            } else {
                Ok(super::super::drop_planner::Analysis::default())
            }
        })();
        // These witnesses belong only to this checker/planner pass, including
        // error/deferred results. No raw parallel activation table escapes it.
        if let Some(obstruction) = obstruction {
            let valid = self.diagnostics.is_empty()
                && result
                    .as_ref()
                    .is_ok_and(|plan| plan.deferred.is_empty() && plan.finite_loop.is_some());
            super::super::finite_mode::finish_obstruction(self, obstruction, valid);
        }
        let result = if let Some(pending) = rotating {
            pending.finish(self, result)
        } else {
            result
        };
        let result = super::super::named_direct::finish(self, direct_obstruction, result);

        let result = if let Some(exact) = marker_obstruction {
            if let Ok(plan) = &result {
                self.audit_marker_dense_residual(plan);
                self.escrow_marker_reader(
                    &plan.drops,
                    &plan.loan_action_observations,
                    plan.deferred.is_empty(),
                );
            }

            if let Some(request) = &self.nested_shared {
                let mut watch = request.borrow_mut();
                if watch.can_hold_residual() && self.diagnostics.is_empty() && result.is_ok() {
                    watch.hold_residual_diagnostic(exact);
                    self.receiver_activations.clear();
                    return result;
                }
            }
            // No observation-only plan can be published by the ordinary driver.
            self.diagnostics.insert(0, exact);
            result.map(|_| super::super::drop_planner::Analysis::default())
        } else {
            result
        };
        self.receiver_activations.clear();
        result
    }
}

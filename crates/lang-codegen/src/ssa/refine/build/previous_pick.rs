//! Exact single-prior selection, without a heterogeneous callable join.
use super::*;
use crate::ssa::{model::FunctionId, refine::conditional_alias::alias_if};
use lang_frontend::ownership_checking::UnitPreviousPickCleanup;

impl Builder<'_, '_> {
    pub(super) fn lower_previous_choice(
        &mut self,
        scope: UnitStatementId,
        statements: &[StatementId],
        candidate: &crate::ssa::unit_lower::closure::previous_choice_preflight::Caller,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let proof = &candidate.proof;
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let [flag, pick] = proof.controls();
        let call = proof.call();
        if scope != proof.scope()
            || !statements
                .iter()
                .copied()
                .eq(proof.statements().map(UnitStatementId::statement))
            || [flag, pick, call]
                .into_iter()
                .chain(proof.arms())
                .any(|id| id.source_unit() != self.inputs.source_unit)
            || !self.loops.is_empty()
            || !self.active_views.is_empty()
            || !self.pending_views.is_empty()
            || !self.pending_call_loans.is_empty()
            || self.shared_wrapper_parent.is_some()
        {
            return Err(missing());
        }
        let (flag_node, flag_span) = self.node(flag.expression())?;
        let (pick_node, pick_span) = self.node(pick.expression())?;
        let (flag_value, _) = alias_if(&flag_node).ok_or_else(missing)?;
        let (pick_value, _) = alias_if(&pick_node).ok_or_else(missing)?;
        let call_span = self.node(call.expression())?.1;
        let single_row = |point, fact| {
            let rows = self.collect_drops(point);
            let ordinal = self.inputs.exact_drop_ordinal(&fact).ok_or_else(missing)?;
            if fact.point() != point
                || !matches!(rows.as_slice(), [(index, _, _)] if *index == ordinal)
            {
                return Err(missing());
            }
            Ok(rows)
        };
        if proof.pick().target() != UnitDropTarget::Named(proof.prior())
            || !self
                .collect_drops(UnitDropPoint::BranchExit {
                    control: pick,
                    branch: 1,
                })
                .is_empty()
            || [flag, pick].into_iter().any(|control| {
                (0..2).any(|branch| {
                    !self
                        .collect_drops(UnitDropPoint::BranchEntry { control, branch })
                        .is_empty()
                })
            })
        {
            return Err(missing());
        }
        let pick_row = single_row(
            UnitDropPoint::BranchExit {
                control: pick,
                branch: 0,
            },
            proof.pick(),
        )?;
        let terminal = single_row(UnitDropPoint::CallReturn(call), proof.terminal())?;
        let first_rows = |index: usize| {
            let point = UnitDropPoint::BranchExit {
                control: flag,
                branch: index,
            };
            let rows = self.collect_drops(point);
            let deferred = proof.backing()[index];
            let immediate = proof.unselected()[index];
            let selected_index = self
                .inputs
                .exact_drop_ordinal(&deferred)
                .ok_or_else(missing)?;
            let unselected_index = self
                .inputs
                .exact_drop_ordinal(&immediate)
                .ok_or_else(missing)?;
            if deferred.point() != point
                || immediate.point() != point
                || selected_index == unselected_index
                || !matches!(rows.as_slice(), [a,b] if
                    (a.0 == selected_index && b.0 == unselected_index)
                    || (b.0 == selected_index && a.0 == unselected_index))
            {
                return Err(missing());
            }
            let selected = *rows
                .iter()
                .find(|row| row.0 == selected_index)
                .ok_or_else(missing)?;
            let unselected = *rows
                .iter()
                .find(|row| row.0 == unselected_index)
                .ok_or_else(missing)?;
            Ok((selected, unselected))
        };
        let rows = [first_rows(0)?, first_rows(1)?];
        let prior = proof.arms();
        let outer = [self.body.block(), self.body.block()];
        let joined = self.body.block();
        self.condition_for_control(flag_value, outer[0], outer[1], flag_span)?;
        for (index, branch) in outer.into_iter().enumerate() {
            let mark = self.enter(branch);
            let prior_plan = self
                .inputs
                .callables
                .get(&prior[index])
                .cloned()
                .ok_or_else(missing)?;
            let [field] = prior_plan.captures.as_slice() else {
                return Err(missing());
            };
            let (deferred, immediate) = rows[index];
            if deferred.1 != UnitDropTarget::Named(field.symbol)
                || immediate.1 == deferred.1
                || field.mode != lang_frontend::ownership_checking::ClosureCaptureMode::Shared
                || field.effect != lang_frontend::ownership_checking::ClosureCaptureEffect::Borrow
            {
                return Err(missing());
            }
            let formation = prior[index].expression();
            let formed = self.form_callable(formation, self.node(formation)?.1)?;
            self.temporaries.remove(&prior[index]);
            self.emit_drops(&[immediate])?;
            self.finish_drops(&[immediate]);
            self.leave(mark, flag_span)?;
            let inner = [self.body.block(), self.body.block()];
            self.condition_for_control(pick_value, inner[0], inner[1], pick_span)?;
            for (pick_arm, branch) in inner.into_iter().enumerate() {
                let mark = self.enter(branch);
                let wrapper = (pick_arm == 0).then(|| {
                    let (ty, thunk, view) = candidate.wrappers[index];
                    (ty, thunk, view, pick_span)
                });
                self.finish_physical_previous_pick(
                    formed,
                    prior_plan.callable,
                    wrapper,
                    call_span,
                )?;
                self.emit_drops(&[deferred])?;
                self.leave(mark, call_span)?;
                self.goto(joined, call_span)?;
            }
            // Deferred source and ordinary pick receipt authorize multiple CFG copies
            // but the source rows themselves are accounted for exactly once.
            self.finish_drops(&[deferred]);
        }
        self.finish_drops(&pick_row);
        self.finish_drops(&terminal);
        let mark = self.enter(joined);
        self.leave_unclaimed(mark, span)?;
        Ok(Lowered::Unit)
    }

    pub(super) fn lower_previous_pick(
        &mut self,
        scope: UnitStatementId,
        statements: &[StatementId],
        receipt: &UnitPreviousPickCleanup,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let (prior, wrapper) = receipt.formations();
        let (split, call) = receipt.points();
        let [root, previous, _, final_owner] = receipt.symbols();
        if receipt.scope() != scope
            || !statements
                .iter()
                .copied()
                .eq(receipt.statements().map(UnitStatementId::statement))
            || [prior, wrapper, split, call]
                .iter()
                .any(|id| id.source_unit() != self.inputs.source_unit)
            || !self.loops.is_empty()
            || !self.active_views.is_empty()
            || !self.pending_views.is_empty()
            || !self.pending_call_loans.is_empty()
            || self.shared_wrapper_parent.is_some()
        {
            return Err(missing());
        }
        let (split_node, split_span) = self.node(split.expression())?;
        let (condition, _) = alias_if(&split_node).ok_or_else(missing)?;
        let call_span = self.node(call.expression())?.1;
        let (early, terminal) = receipt.drops();
        let terminal_point = UnitDropPoint::CallReturn(call);
        let terminal_rows = self.collect_drops(terminal_point);
        let terminal_ordinal = self
            .inputs
            .exact_drop_ordinal(&terminal)
            .ok_or_else(missing)?;
        if terminal.point() != terminal_point
            || terminal.target() != UnitDropTarget::Named(final_owner)
            || !matches!(terminal_rows.as_slice(), [(id, _, _)] if *id == terminal_ordinal)
        {
            return Err(missing());
        }
        let drops = |index: usize| {
            let point = UnitDropPoint::BranchExit {
                control: split,
                branch: index,
            };
            let rows = self.collect_drops(point);
            let expected = if index == 0 {
                vec![previous, root]
            } else {
                vec![root]
            };
            if !self
                .collect_drops(UnitDropPoint::BranchEntry {
                    control: split,
                    branch: index,
                })
                .is_empty()
                || rows.len() != expected.len()
                || early[index].len() != expected.len()
                || !early[index].iter().zip(&rows).zip(expected).all(
                    |((fact, (actual, _, _)), expected)| {
                        fact.point() == point
                            && fact.target() == UnitDropTarget::Named(expected)
                            && self.inputs.exact_drop_ordinal(fact) == Some(*actual)
                    },
                )
            {
                return Err(missing());
            }
            Ok(rows)
        };
        let early = [drops(0)?, drops(1)?];
        let prior_plan = self
            .inputs
            .callables
            .get(&prior)
            .cloned()
            .ok_or_else(missing)?;
        let wrapper_plan = self
            .inputs
            .callables
            .get(&wrapper)
            .cloned()
            .ok_or_else(missing)?;
        let [parent] = prior_plan.captures.as_slice() else {
            return Err(missing());
        };
        let [captured] = wrapper_plan.captures.as_slice() else {
            return Err(missing());
        };
        if parent.symbol != root
            || captured.symbol != previous
            || captured.ty != prior_plan.callable
            || captured.mode != lang_frontend::ownership_checking::ClosureCaptureMode::Shared
            || captured.effect != lang_frontend::ownership_checking::ClosureCaptureEffect::Borrow
        {
            return Err(missing());
        }
        let view_type = captured.captured_view.ok_or_else(missing)?;
        let backing = *self.bindings.get(&root).ok_or_else(missing)?;
        let actual_prior =
            self.form_callable(prior.expression(), self.node(prior.expression())?.1)?;
        self.temporaries.remove(&prior);
        let [matched, missed] = [self.body.block(), self.body.block()];
        let joined = self.body.block();
        self.condition_for_control(condition, matched, missed, split_span)?;
        for (i, block) in [matched, missed].into_iter().enumerate() {
            let mark = self.enter(block);
            let wrapper = if i == 0 {
                Some((
                    wrapper_plan.callable,
                    wrapper_plan.thunk,
                    view_type,
                    self.node(wrapper.expression())?.1,
                ))
            } else {
                None
            };
            self.finish_physical_previous_pick(
                actual_prior,
                prior_plan.callable,
                wrapper,
                call_span,
            )?;
            self.push(ROp::Drop { owner: backing }, Vec::new(), call_span)?;
            self.sync_dead();
            self.dead.insert(root);
            self.finish_drops(&early[i]);
            self.leave(mark, span)?;
            self.goto(joined, span)?;
        }
        self.finish_drops(&terminal_rows);
        let mark = self.enter(joined);
        self.leave_unclaimed(mark, span)?;
        Ok(Lowered::Unit)
    }
    /// Consumes the actual prior environment on this continuation. A selected
    /// borrowing wrapper never escapes the block or shares another plan's prior.
    fn finish_physical_previous_pick(
        &mut self,
        prior: Slot,
        prior_type: SsaTypeId,
        wrapper: Option<(SsaTypeId, FunctionId, SsaTypeId, Span)>,
        call_span: Span,
    ) -> Result<(), LoweringError> {
        if let Some((wrapper_type, thunk, view_type, site)) = wrapper {
            let (view, parent_loan) =
                self.lend_callable_owner(prior, prior_type, view_type, site, site)?;
            let env = self.value(
                ROp::ClosureConstruct {
                    closure: wrapper_type,
                    thunk,
                    captures: vec![view],
                },
                EntityType::Value(wrapper_type),
                site,
            )?;
            self.invoke_previous_pick(env, call_span)?;
            self.push(ROp::Drop { owner: env }, Vec::new(), call_span)?;
            self.push(ROp::BorrowEnd { loan: parent_loan }, Vec::new(), call_span)?;
        } else {
            self.invoke_previous_pick(prior, call_span)?;
        }
        self.push(ROp::Drop { owner: prior }, Vec::new(), call_span)?;
        Ok(())
    }

    fn invoke_previous_pick(&mut self, callable: Slot, span: Span) -> Result<(), LoweringError> {
        self.push(
            ROp::CallableInvoke {
                callable,
                arguments: Vec::new(),
            },
            Vec::new(),
            span,
        )
    }
}

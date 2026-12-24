//! Two already formed concrete environments; the captured roots survive both arms.
use super::*;
use lang_frontend::ownership_checking::UnitRetainedConditionalAliasCleanup;

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn lower_retained_alias(
        &mut self,
        scope: UnitStatementId,
        statements: &[StatementId],
        receipt: &UnitRetainedConditionalAliasCleanup,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let shape = crate::ssa::refine::conditional_alias::retained_shape(
            self.inputs,
            scope,
            statements,
            receipt,
        )
        .ok_or_else(missing)?;
        let (split, call) = receipt.points();
        let chosen = receipt.bindings().1;
        let holders = receipt.preformed();
        let arms = receipt.arms();
        let roots = arms.map(|(_, root)| root);
        let holder_symbols = holders.map(|(_, holder)| holder);
        let call_span = self.span(call.expression());
        let split_span = self.span(split.expression());
        if self.unit(self.alias_initializer(receipt.split_statement().statement(), span)?) != split
            || !self.loops.is_empty()
            || !self.active_views.is_empty()
            || !self.pending_views.is_empty()
            || !self.pending_call_loans.is_empty()
            || !self.interpolation_owners.is_empty()
            || roots[0] == roots[1]
            || holder_symbols[0] == holder_symbols[1]
            || self.reference(self.span(shape.callback))? != chosen
        {
            return Err(missing());
        }
        for statement in receipt.prelude() {
            if self.statement(statement.statement())? != Lowered::Unit {
                return Err(missing());
            }
        }
        for (index, ((statement, holder), (formation, root))) in
            holders.into_iter().zip(arms).enumerate()
        {
            let instance = self.inputs.callables.get(&formation).ok_or_else(missing)?;
            if self.unit(self.alias_initializer(statement.statement(), span)?) != formation
                || !matches!(instance.captures.as_slice(), [capture]
                    if capture.mode == ClosureCaptureMode::Shared && capture.effect == ClosureCaptureEffect::Borrow && capture.symbol == root)
                || !self.bindings.contains_key(&root)
                || self.bindings.get(&holder).is_none_or(|slot| {
                    self.body.slots[slot.0] != EntityType::Value(instance.callable)
                })
                || receipt.root_drops()[index].target() != UnitDropTarget::Named(root)
                || self
                    .inputs
                    .exact_drop_ordinal(&receipt.root_drops()[index])
                    .is_none()
            {
                return Err(missing());
            }
        }
        let descriptor = self.inputs.typed.call(call).ok_or_else(missing)?;
        let [first, second] = descriptor.arguments() else {
            return Err(missing());
        };
        let (scalar, callback) = match receipt.callback_slot() {
            0 => (second, first),
            1 => (first, second),
            _ => return Err(missing()),
        };
        let callback_first = receipt.callback_slot() == 0;
        let scalar_type = scalar.parameter_type();
        let view = *self
            .inputs
            .views
            .get(&self.c(callback.parameter_type()))
            .ok_or_else(missing)?;
        let callee = *self
            .inputs
            .source_plan
            .call_site(self.inputs.source_token, call)
            .and_then(|site| site.dispatch_key())
            .and_then(|key| self.inputs.function_ids.get(key))
            .ok_or_else(missing)?;
        let scalar_root = self.reference(self.span(shape.scalar))?;
        // An incoming Inout loan is not the proven ordinary Shared formal,
        // even though the general reborrow helper can read through either.
        let incoming = *self.borrowed.get(&scalar_root).ok_or_else(missing)?;
        let scalar_target = self.ssa_type(self.c(scalar_type), self.span(shape.scalar))?;
        if self.body.slots.get(incoming.0)
            != Some(&EntityType::Loan {
                kind: crate::ssa::model::LoanKind::Shared,
                target: scalar_target,
            })
            || !matches!(receipt.scalar_loan().target(), UnitLoanTarget::Place(place) if place.root() == scalar_root && place.is_root())
        {
            return Err(missing());
        }
        let flat = receipt.flat_chosen();
        let point = UnitDropPoint::CallReturn(call);
        let terminal_rows = self.collect_drops(point);
        let [(terminal_ordinal, _, _)] = terminal_rows.as_slice() else {
            return Err(missing());
        };
        if flat.point() != point
            || flat.target() != UnitDropTarget::Named(chosen)
            || self.inputs.exact_drop_ordinal(&flat) != Some(*terminal_ordinal)
            || !self
                .collect_drops(UnitDropPoint::AfterStatement(receipt.split_statement()))
                .is_empty()
            || !self
                .collect_drops(UnitDropPoint::AfterExpression(split))
                .is_empty()
            || !self
                .collect_drops(UnitDropPoint::AfterStatement(receipt.call_statement()))
                .is_empty()
            || !self
                .collect_drops(UnitDropPoint::AfterExpression(call))
                .is_empty()
        {
            return Err(missing());
        }
        let branches = [self.body.block(), self.body.block()];
        let join = self.body.block();
        self.condition_for_control(shape.condition, branches[0], branches[1], split_span)?;
        let before = self.consumed_drops.clone();
        let bindings_before = self.bindings.clone();
        let temporaries_before = self.temporaries.clone();
        let mut merged = before.clone();
        let mut common = None;
        for (index, branch) in branches.into_iter().enumerate() {
            self.consumed_drops.clone_from(&before);
            let mark = self.enter(branch);
            let entry = UnitDropPoint::BranchEntry {
                control: split,
                branch: index,
            };
            let exit = UnitDropPoint::BranchExit {
                control: split,
                branch: index,
            };
            let leaf = self.single_control_tail(shape.bodies[index], span)?;
            let (Expression::Name, leaf_span) = self.node(leaf)? else {
                return Err(missing());
            };
            let holder = holder_symbols[index];
            let skipped = holder_symbols[1 - index];
            let skip = &receipt.skipped_holders()[index];
            let entry_rows = self.collect_drops(entry);
            let [(skip_ordinal, _, _)] = entry_rows.as_slice() else {
                return Err(missing());
            };
            if self.reference(leaf_span)? != holder
                || skip.point() != entry
                || skip.target() != UnitDropTarget::Named(skipped)
                || self.inputs.exact_drop_ordinal(skip) != Some(*skip_ordinal)
                || !self.collect_drops(exit).is_empty()
            {
                return Err(missing());
            }
            self.drops(entry)?;
            for statement in receipt.between() {
                if self.statement(statement.statement())? != Lowered::Unit {
                    return Err(missing());
                }
            }
            if self.bindings != bindings_before
                || self.temporaries != temporaries_before
                || !self.active_views.is_empty()
                || !self.pending_views.is_empty()
                || !self.pending_call_loans.is_empty()
                || !self.interpolation_owners.is_empty()
            {
                return Err(missing());
            }
            let owner = *self.bindings.get(&holder).ok_or_else(missing)?;
            let physical = self
                .inputs
                .callables
                .get(&arms[index].0)
                .ok_or_else(missing)?
                .callable;
            // Form the two real Shared loans in authenticated lexical order.
            // The scalar is reborrowed from its actual incoming formal.
            let scalar_loan = |builder: &mut Self| {
                let loan = builder
                    .reborrow_call_argument(call.expression(), shape.scalar, scalar_type)?
                    .ok_or_else(missing)?;
                if builder.body.slots.get(loan.0)
                    != Some(&EntityType::Loan {
                        kind: crate::ssa::model::LoanKind::Shared,
                        target: scalar_target,
                    })
                {
                    return Err(missing());
                }
                Ok(loan)
            };
            let callback_span = self.span(shape.callback);
            let view_loan = |builder: &mut Self| {
                builder.lend_callable_owner(owner, physical, view, callback_span, call_span)
            };
            let (scalar_loan, (view_loan, environment_loan)) = if callback_first {
                let view = view_loan(self)?;
                (scalar_loan(self)?, view)
            } else {
                (scalar_loan(self)?, view_loan(self)?)
            };
            self.push(
                ROp::DirectCall {
                    callee,
                    receiver: None,
                    arguments: if callback_first {
                        vec![view_loan, scalar_loan]
                    } else {
                        vec![scalar_loan, view_loan]
                    },
                },
                Vec::new(),
                call_span,
            )?;
            // End in reverse lexical order, preserving view-before-parent and
            // both loan ends before the existing selected-holder drop.
            if callback_first {
                self.end_short_call_loan(scalar_loan, call_span)?;
            }
            self.end_short_call_loan(view_loan, call_span)?;
            self.end_short_call_loan(environment_loan, call_span)?;
            if !callback_first {
                self.end_short_call_loan(scalar_loan, call_span)?;
            }
            self.sync_dead();
            if !self.dead.insert(holder)
                || !self.dead.contains(&skipped)
                || roots.iter().any(|root| self.dead.contains(root))
            {
                return Err(missing());
            }
            // The original concrete environment Drop ends its shared capture.
            // The ordinary source root rows remain untouched for the suffix.
            self.push(ROp::Drop { owner }, Vec::new(), call_span)?;
            self.finish_drops(&terminal_rows);
            let consumed: BTreeSet<_> = self
                .consumed_drops
                .difference(&before)
                .copied()
                .filter(|ordinal| ordinal != skip_ordinal)
                .collect();
            if common.as_ref().is_some_and(|first| *first != consumed) {
                return Err(missing());
            }
            common = Some(consumed);
            merged.extend(self.consumed_drops.iter().copied());
            self.leave(mark, span)?;
            self.goto(join, span)?;
        }
        self.consumed_drops = merged;
        let mark = self.enter(join);
        self.sync_dead();
        if roots.iter().any(|root| self.dead.contains(root))
            || holder_symbols
                .iter()
                .any(|holder| !self.dead.contains(holder))
        {
            return Err(missing());
        }
        if receipt.root_drops().iter().any(|drop| {
            self.inputs
                .exact_drop_ordinal(drop)
                .is_none_or(|ordinal| self.consumed_drops.contains(&ordinal))
        }) {
            return Err(missing());
        }
        // No cloned callback, joined callable, or fabricated cleanup reaches here.
        for statement in receipt.suffix() {
            if self.statement(statement.statement())? != Lowered::Unit {
                return Err(missing());
            }
        }
        if !receipt.root_drops().iter().all(|drop| {
            self.inputs
                .exact_drop_ordinal(drop)
                .is_some_and(|ordinal| self.consumed_drops.contains(&ordinal))
        }) {
            return Err(missing());
        }
        self.leave_unclaimed(mark, span)?;
        Ok(Lowered::Unit)
    }
}

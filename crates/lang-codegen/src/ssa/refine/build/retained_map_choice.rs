//! SPEC-1492: select two already-formed Shared captures without joining a callable.
//! Only a sealed three-site receipt can select a physical holder in each branch.
use super::callable::LentArgument;
use super::*;
use crate::ssa::model::LoanKind;
use lang_frontend::ownership_checking::{
    UnitDropFact, UnitRetainedMapChoiceReceipt, UnitRetainedMapSite,
};

#[derive(Clone, Copy)]
pub(super) struct RetainedMapAction {
    holder: UnitSymbolId,
    owner: Slot,
    physical: SsaTypeId,
    selected: UnitSymbolId,
    call: UnitExpressionId,
    read: UnitExpressionId,
    terminal: Option<UnitDropFact>,
}

impl Builder<'_, '_> {
    pub(super) fn lower_retained_map_scope(
        &mut self,
        scope: UnitStatementId,
        elements: &[StatementId],
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let inputs = self.inputs;
        let plan = inputs
            .source_plan
            .retained_map_choice(inputs.source_token, scope)
            .ok_or_else(missing)?;
        let receipt = plan.receipt();
        let (condition, _) = super::super::conditional_alias::retained_map_shape(
            inputs,
            scope,
            elements,
            receipt,
            plan.tokens(),
        )
        .ok_or_else(missing)?;
        let (_, (split_statement, split, selected)) = receipt.selection();
        let split_span = self.span(split.expression());
        let holders = receipt
            .holders()
            .each_ref()
            .map(|holder| holder.identities().1);
        let roots = receipt.roots().each_ref().map(|root| root.identities().0);
        let (skips, terminal, root_drops) = receipt.drops();
        if !self.retained_map_quiescent()
            || self.bindings.contains_key(&selected)
            || self.borrowed.contains_key(&selected)
            || !self.borrowed.contains_key(&receipt.receiver())
            || !self
                .collect_drops(UnitDropPoint::AfterExpression(split))
                .is_empty()
            || !self
                .collect_drops(UnitDropPoint::AfterStatement(split_statement))
                .is_empty()
            || terminal.point() != UnitDropPoint::CallReturn(receipt.sites()[2].call().1)
            || terminal.target() != UnitDropTarget::Named(selected)
        {
            return Err(missing());
        }
        for (root, drop) in receipt.roots().iter().zip(root_drops) {
            let (root, _, call, _) = root.identities();
            if drop.point() != UnitDropPoint::CallReturn(call)
                || drop.target() != UnitDropTarget::Named(root)
                || inputs.exact_drop_ordinal(drop).is_none()
                || !self.bindings.contains_key(&root)
            {
                return Err(missing());
            }
        }
        // Ordinary local statements build both concrete environments exactly once,
        // before evaluating the selector, in authored (not branch) order.
        for statement in receipt.ordered_statements().take(2) {
            if self.statement(statement.statement())? != Lowered::Unit {
                return Err(missing());
            }
        }
        self.sync_dead();
        let mut owners = Vec::with_capacity(2);
        for holder in receipt.holders() {
            let (_, symbol, formation, root, _, _) = holder.identities();
            let physical = inputs
                .callables
                .get(&formation)
                .ok_or_else(missing)?
                .callable;
            let owner = *self.bindings.get(&symbol).ok_or_else(missing)?;
            if self.body.slots.get(owner.0) != Some(&EntityType::Value(physical))
                || !self.bindings.contains_key(&root)
                || self.dead.contains(&symbol)
                || self.dead.contains(&root)
            {
                return Err(missing());
            }
            owners.push((owner, physical));
        }
        if !self.retained_map_quiescent() || owners[0].0 == owners[1].0 {
            return Err(missing());
        }
        // The arms never produce a selected alias or transport a callable through
        // the join. Each path retains one original physical owner until call 2 ends.
        let branches = [self.body.block(), self.body.block()];
        let join = self.body.block();
        self.condition_for_control(condition, branches[0], branches[1], split_span)?;
        let before = self.consumed_drops.clone();
        let bindings = self.bindings.clone();
        let temporaries = self.temporaries.clone();
        let borrowed = self.borrowed.clone();
        let mut merged = before.clone();
        let mut common = None;
        for (index, branch) in branches.into_iter().enumerate() {
            self.consumed_drops.clone_from(&before);
            let mark = self.enter(branch);
            let selected_holder = holders[index];
            let skipped_holder = holders[1 - index];
            let entry = UnitDropPoint::BranchEntry {
                control: split,
                branch: index,
            };
            let exit = UnitDropPoint::BranchExit {
                control: split,
                branch: index,
            };
            let rows = self.collect_drops(entry);
            let [(skip_ordinal, _, _)] = rows.as_slice() else {
                return Err(missing());
            };
            if skips[index].point() != entry
                || skips[index].target() != UnitDropTarget::Named(skipped_holder)
                || inputs.exact_drop_ordinal(&skips[index]) != Some(*skip_ordinal)
                || !self.collect_drops(exit).is_empty()
            {
                return Err(missing());
            }
            self.drops(entry)?;
            self.sync_dead();
            if !self.dead.contains(&skipped_holder)
                || self.dead.contains(&selected_holder)
                || roots.iter().any(|root| self.dead.contains(root))
            {
                return Err(missing());
            }
            let (owner, physical) = owners[index];
            for (ordinal, site) in receipt.sites().iter().enumerate() {
                let final_site = ordinal == 2;
                let action = RetainedMapAction {
                    holder: selected_holder,
                    owner,
                    physical,
                    selected,
                    call: site.call().1,
                    read: site.operands()[2],
                    terminal: final_site.then_some(terminal),
                };
                self.emit_retained_map_site(site, action, span)?;
                self.sync_dead();
                if !self.retained_map_quiescent()
                    || self.bindings != bindings
                    || self.temporaries != temporaries
                    || self.borrowed != borrowed
                    || !self.dead.contains(&skipped_holder)
                    || self.dead.contains(&selected_holder) != final_site
                    || roots.iter().any(|root| self.dead.contains(root))
                {
                    return Err(missing());
                }
            }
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
            || holders.iter().any(|holder| !self.dead.contains(holder))
            || self.borrowed != borrowed
            || self.bindings != bindings
            || self.temporaries != temporaries
            || root_drops.iter().any(|drop| {
                inputs
                    .exact_drop_ordinal(drop)
                    .is_none_or(|ordinal| self.consumed_drops.contains(&ordinal))
            })
        {
            return Err(missing());
        }
        self.emit_retained_map_roots(receipt, span)?;
        self.leave_unclaimed(mark, span)?;
        Ok(Lowered::Unit)
    }

    fn retained_map_quiescent(&self) -> bool {
        self.loops.is_empty()
            && self.active_views.is_empty()
            && self.pending_views.is_empty()
            && self.pending_call_loans.is_empty()
            && self.interpolation_owners.is_empty()
    }

    fn emit_retained_map_site(
        &mut self,
        site: &UnitRetainedMapSite,
        action: RetainedMapAction,
        span: Span,
    ) -> Result<(), LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let (statement, call) = site.call();
        let (result, (guard, _, _), _) = site.continuation();
        if self.bindings.contains_key(&result)
            || self.borrowed.contains_key(&result)
            || !self
                .collect_drops(UnitDropPoint::AfterStatement(statement))
                .is_empty()
            || !self
                .collect_drops(UnitDropPoint::AfterExpression(call))
                .is_empty()
            || site.operands().into_iter().any(|id| {
                !self
                    .collect_drops(UnitDropPoint::AfterExpression(id))
                    .is_empty()
            })
        {
            return Err(missing());
        }
        let call_span = self.span(call.expression());
        let lowered = self.map_with_value_for_holder(call.expression(), call_span, Some(action))?;
        let Lowered::Value(value) = self.finish_expression(call.expression(), lowered)? else {
            return Err(missing());
        };
        let boolean = self
            .inputs
            .typed
            .types()
            .builtin(lang_frontend::type_checking::BuiltinType::Boolean)
            .ok_or_else(missing)?;
        let physical = self.ssa_type(boolean, call_span)?;
        if self.body.slots.get(value.0) != Some(&EntityType::Value(physical)) {
            return Err(missing());
        }
        let statement_span = self.statement_span(statement.statement())?;
        self.deliver(call.expression());
        // As in ordinary val lowering, result storage has a distinct scalar
        // alias. The source-proof shape permits its only read in the exact guard.
        let binding = self.value(
            ROp::Alias { source: value },
            EntityType::Value(physical),
            statement_span,
        )?;
        if self.bindings.insert(result, binding).is_some() {
            return Err(missing());
        }
        self.drops(UnitDropPoint::AfterStatement(statement))?;
        if self.statement(guard.statement())? != Lowered::Unit
            || self.bindings.remove(&result) != Some(binding)
        {
            return Err(missing());
        }
        Ok(())
    }

    fn emit_retained_map_roots(
        &mut self,
        receipt: &UnitRetainedMapChoiceReceipt,
        span: Span,
    ) -> Result<(), LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let (_, _, drops) = receipt.drops();
        for (root, drop) in receipt.roots().iter().zip(drops) {
            let (symbol, statement, _, _) = root.identities();
            if self.statement(statement.statement())? != Lowered::Unit {
                return Err(missing());
            }
            self.sync_dead();
            if !self.dead.contains(&symbol)
                || self
                    .inputs
                    .exact_drop_ordinal(drop)
                    .is_none_or(|ordinal| !self.consumed_drops.contains(&ordinal))
            {
                return Err(missing());
            }
        }
        Ok(())
    }

    pub(super) fn retained_map_action_loan(
        &mut self,
        action: RetainedMapAction,
        expression: ExpressionId,
        span: Span,
    ) -> Result<LentArgument, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        self.sync_dead();
        if self.unit(expression) != action.read
            || self.reference(span)? != action.selected
            || self.bindings.contains_key(&action.selected)
            || self.borrowed.contains_key(&action.selected)
            || self.bindings.get(&action.holder) != Some(&action.owner)
            || self.dead.contains(&action.holder)
            || self.body.slots.get(action.owner.0) != Some(&EntityType::Value(action.physical))
        {
            return Err(missing());
        }
        let place = self.value(
            ROp::RootPlace {
                owner: action.owner,
            },
            EntityType::Place(action.physical),
            span,
        )?;
        let loan = self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: action.physical,
            },
            span,
        )?;
        Ok((loan, vec![loan], Some(expression)))
    }

    pub(super) fn finish_retained_map_call(
        &mut self,
        action: RetainedMapAction,
        call: UnitExpressionId,
        span: Span,
    ) -> Result<(), LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        self.sync_dead();
        if call != action.call
            || !self.pending_call_loans.is_empty()
            || self.dead.contains(&action.holder)
        {
            return Err(missing());
        }
        let point = UnitDropPoint::CallReturn(call);
        let rows = self.collect_drops(point);
        let Some(drop) = action.terminal else {
            return if rows.is_empty() {
                self.drops(point)
            } else {
                Err(missing())
            };
        };
        let [(ordinal, _, _)] = rows.as_slice() else {
            return Err(missing());
        };
        if drop.point() != point
            || drop.target() != UnitDropTarget::Named(action.selected)
            || self.inputs.exact_drop_ordinal(&drop) != Some(*ordinal)
            || self.bindings.get(&action.holder) != Some(&action.owner)
            || !self.dead.insert(action.holder)
        {
            return Err(missing());
        }
        // The normal Map core has ended the concrete action and key loans.
        // Retire that path's real environment, not a hypothetical joined owner.
        self.push(
            ROp::Drop {
                owner: action.owner,
            },
            Vec::new(),
            span,
        )?;
        self.finish_drops(&rows);
        Ok(())
    }
}

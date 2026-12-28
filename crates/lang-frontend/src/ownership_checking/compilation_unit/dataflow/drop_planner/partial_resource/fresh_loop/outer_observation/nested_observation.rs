//! Actual one inner normal exit; the outer Watch remains strictly scoped.
use super::*;
use crate::ownership_checking::MixedLoopNestedBreak;

pub(super) struct Observation {
    site: super::super::nested_break::Site,
    entered: bool,
    broke: bool,
    body_done: bool,
    exited: bool,
}

impl Observation {
    pub(super) fn new(site: super::super::nested_break::Site) -> Self {
        Self {
            site,
            entered: false,
            broke: false,
            body_done: false,
            exited: false,
        }
    }
}

impl Probe {
    pub(in super::super) fn begin_inner(
        &mut self,
        statement: StatementId,
        condition: ExpressionId,
        body: StatementId,
        boundaries: &[usize],
        state: &ValueState,
    ) -> bool {
        let Some(inner) = self.nested.as_ref() else {
            return false;
        };
        if inner.site.statement != statement {
            return false;
        }
        if self.refused
            || inner.entered
            || self.split.is_none()
            || self.transfer_seen
            || inner.site.body != body
            || inner.site.condition.expression() != condition
            || self
                .entry
                .as_ref()
                .is_none_or(|outer| boundaries != [outer.scope_depth])
            || !self.outer_only(state)
        {
            self.refused = true;
            return false;
        }
        self.nested.as_mut().unwrap().entered = true;
        true
    }

    pub(super) fn observe_inner_transfer(
        &mut self,
        checker: &Checker<'_>,
        scope: Option<UnitStatementId>,
        (role, jump): (TransferExit, ExpressionId),
        boundaries: &[usize],
        state: &ValueState,
        raw: &[PlannerDropFact],
    ) -> bool {
        let Some(inner) = self.nested.as_ref() else {
            return false;
        };
        if scope
            != Some(UnitStatementId::new(
                checker.source_unit,
                inner.site.statement,
            ))
        {
            return false;
        }
        if self.refused
            || !inner.entered
            || inner.broke
            || inner.body_done
            || role != TransferExit::Break
            || inner.site.jump != checker.unit_expression(jump)
            || self
                .entry
                .as_ref()
                .is_none_or(|outer| boundaries != [outer.scope_depth, outer.scope_depth + 1])
            || !self.outer_only(state)
            || !raw.is_empty()
        {
            self.refused = true;
            return true;
        }
        self.nested.as_mut().unwrap().broke = true;
        true
    }

    pub(in super::super) fn finish_inner_body(
        &mut self,
        statement: StatementId,
        reached: bool,
        state: &ValueState,
        raw: &[PlannerDropFact],
    ) {
        let Some(inner) = self.nested.as_ref() else {
            return;
        };
        if self.refused
            || inner.site.statement != statement
            || !inner.entered
            || !inner.broke
            || inner.body_done
            || reached
            || !self.outer_only(state)
            || !inner.site.matches_body_rows(raw)
        {
            self.refused = true;
            return;
        }
        self.nested.as_mut().unwrap().body_done = true;
    }

    pub(in super::super) fn finish_inner_exit(
        &mut self,
        statement: StatementId,
        boundaries: &[usize],
        state: &ValueState,
        raw: &[PlannerDropFact],
    ) {
        let Some(inner) = self.nested.as_ref() else {
            return;
        };
        if inner.site.statement != statement {
            return;
        }
        if self.refused
            || !inner.body_done
            || inner.exited
            || self
                .entry
                .as_ref()
                .is_none_or(|outer| boundaries != [outer.scope_depth])
            || !self.outer_only(state)
            || !raw.is_empty()
        {
            self.refused = true;
            return;
        }
        self.nested.as_mut().unwrap().exited = true;
    }

    pub(super) fn nested_ready(&self) -> bool {
        self.nested
            .as_ref()
            .is_none_or(|inner| inner.entered && inner.broke && inner.body_done && inner.exited)
    }

    pub(in super::super) fn nested_receipt(&self) -> Option<MixedLoopNestedBreak> {
        let inner = self.nested.as_ref()?;
        (!self.refused
            && self.nested_ready()
            && self.natural
            && self.transfer_seen
            && self.guard.role == TransferExit::Continue
            && self.second_entry.is_some()
            && self.common.is_none())
        .then(|| inner.site.receipt(self.outer.0.source_unit()))
    }
}

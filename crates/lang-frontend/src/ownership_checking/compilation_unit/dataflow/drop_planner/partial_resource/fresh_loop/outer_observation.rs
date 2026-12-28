//! A narrow outer-local invariant observed on real planner edges.
//! No cleanup authority until a complete original lexical row is sealed.
use super::*;
use crate::ownership_checking::{MixedLoopOuterBorrow, mixed_loop_cleanup::MixedLoopOuterPending};

pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) mod common_borrow;

#[cfg(test)]
mod break_diagnostic;
mod nested_observation;

// Reuse the existing exact typed Borrow site validator for the adjacent
// post-loop read in the separate composite lane; no common-tail receipt.
pub(super) fn checked_post_borrow(
    checker: &Checker<'_>,
    root: UnitSymbolId,
    expression: ExpressionId,
) -> Option<Span> {
    Some(common_borrow::Site::find(checker, root, &[expression])?.argument_span)
}

pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct Probe {
    outer: ResourceBirth,
    second_outer: Option<ResourceBirth>,
    carrier: ResourceBirth,
    function_body: StatementId,
    statement: StatementId,
    body: StatementId,
    condition: UnitExpressionId,
    control: UnitExpressionId,
    guard: GuardedTransfer,
    entry: Option<OwnedValue>,
    second_entry: Option<OwnedValue>,
    split: Option<PartialResourceEdges>,
    transfer_seen: bool,
    return_before: bool,
    return_rows: Option<[PlannerDropFact; 2]>,
    natural: bool,
    refused: bool,
    common: Option<common_borrow::Site>,
    nested: Option<nested_observation::Observation>,
    common_seen: bool,
    common_receipt: Option<MixedLoopOuterBorrow>,
    #[cfg(test)]
    break_diagnostic: Option<break_diagnostic::Evidence>,
}

impl Probe {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn checked(
        checker: &Checker<'_>,
        outer: UnitSymbolId,
        second_outer: Option<UnitSymbolId>,
        carrier: UnitSymbolId,
    ) -> Option<Self> {
        Self::checked_with_nested(checker, outer, second_outer, carrier, None)
    }

    pub(super) fn checked_with_nested(
        checker: &Checker<'_>,
        outer: UnitSymbolId,
        second_outer: Option<UnitSymbolId>,
        carrier: UnitSymbolId,
        nested: Option<super::nested_break::Site>,
    ) -> Option<Self> {
        let ast = checker.parsed.ast();
        let mut candidates = checker.parsed.roots().iter().filter_map(|item| {
            let Item::Function {
                form:
                    FunctionForm::Explicit {
                        body: FunctionBody::Block(scope),
                        ..
                    },
                extension_receiver: None,
                type_parameters,
                ..
            } = ast.items().get(*item).ok()?.payload()
            else {
                return None;
            };
            if !type_parameters.is_empty() {
                return None;
            }
            let Statement::Block { elements } = ast.statements().get(*scope).ok()?.payload() else {
                return None;
            };
            let mut births = elements.iter().filter_map(|stmt| {
                let birth = typed_resource_birth(checker, *stmt)?;
                (birth.0 == outer).then_some(birth)
            });
            let original = births.next()?;
            if births.next().is_some() {
                return None;
            }
            let second = if let Some(symbol) = second_outer {
                let mut births = elements.iter().filter_map(|stmt| {
                    let birth = typed_resource_birth(checker, *stmt)?;
                    (birth.0 == symbol).then_some(birth)
                });
                let birth = births.next()?;
                if births.next().is_some() || !ordered_resource_births([original, birth]) {
                    return None;
                }
                Some(birth)
            } else {
                None
            };
            let mut loops = elements.iter().filter_map(|stmt| {
                let Statement::While {
                    condition, body, ..
                } = ast.statements().get(*stmt).ok()?.payload()
                else {
                    return None;
                };
                Some((*stmt, *condition, *body))
            });
            let (statement, condition, body) = loops.next()?;
            if loops.next().is_some() {
                return None;
            }
            let row = ast.statements().get(statement).ok()?;
            if original.3.source_id() != row.span().source_id()
                || original.3.end() >= row.span().start()
                || second.is_some_and(|birth| birth.3.end() >= row.span().start())
                || checker.ordinary_condition_outcomes(condition) != (true, true)
            {
                return None;
            }
            let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
                return None;
            };
            let [first, split_statement, rest @ ..] = elements.as_slice() else {
                return None;
            };
            let fresh = typed_resource_birth(checker, *first)?;
            if fresh.0 != carrier
                || carrier == outer
                || !ordered_resource_births([original, fresh])
                || second.is_some_and(|birth| !ordered_resource_births([original, birth, fresh]))
            {
                return None;
            }
            let expression = |stmt| {
                let Statement::Expression { expression } =
                    ast.statements().get(stmt).ok()?.payload()
                else {
                    return None;
                };
                Some(*expression)
            };
            let control = checker.unit_expression(expression(*split_statement)?);
            if nested.is_some_and(|site| !rest.contains(&site.statement) || second.is_none()) {
                return None;
            }
            let tail = rest
                .iter()
                .copied()
                .filter(|stmt| nested.is_none_or(|site| site.statement != *stmt))
                .map(expression)
                .collect::<Option<Vec<_>>>()?;
            let older_common = common_borrow::Site::find(checker, outer, &tail);
            let younger_common =
                second.and_then(|birth| common_borrow::Site::find(checker, birth.0, &tail));
            let common = match (older_common, younger_common) {
                (Some(_), Some(_)) => return None,
                (older, younger) => older.or(younger),
            };
            for root in std::iter::once(outer).chain(second.map(|birth| birth.0)) {
                let mut references = checker
                    .references_by_span
                    .range((row.span().start(), 0)..=(row.span().end(), usize::MAX))
                    .filter_map(|(&(start, end), symbol)| {
                        (end <= row.span().end() && *symbol == root).then_some((start, end))
                    });
                if common.filter(|site| site.root == root).is_some_and(|site| {
                    references.next()
                        != Some((site.argument_span.start(), site.argument_span.end()))
                }) || references.next().is_some()
                {
                    return None;
                }
            }
            let guard = guard::expected_with_common_borrow(
                checker,
                &tail,
                carrier,
                common.map(|site| site.call),
            )?;
            if nested.is_some_and(|site| common.is_some() || !site.matches_guard(checker, guard)) {
                return None;
            }
            let rejected = match guard.role {
                TransferExit::Continue => false,
                TransferExit::Break => {
                    common.is_some_and(|site| second.is_none() || site.root != outer)
                }
                TransferExit::Return => common.is_some() || second.is_none(),
            };
            #[cfg(test)]
            super::super::super::lp01_return_observation::guard(
                checker,
                (outer, second_outer, carrier),
                super::super::super::lp01_return_observation::GuardIdentity {
                    loop_condition: checker.unit_expression(condition),
                    split: control,
                    transfer: guard.control,
                    condition: guard.condition,
                    arm: guard.arm,
                    jump: guard.jump,
                },
                guard.role,
                rejected,
            );
            if rejected {
                return None;
            }
            Some(Self {
                outer: original,
                second_outer: second,
                carrier: fresh,
                function_body: *scope,
                statement,
                body,
                condition: checker.unit_expression(condition),
                control,
                guard,
                entry: None,
                second_entry: None,
                split: None,
                transfer_seen: false,
                return_before: false,
                return_rows: None,
                natural: false,
                refused: false,
                common,
                nested: nested.map(nested_observation::Observation::new),
                common_seen: false,
                common_receipt: None,
                #[cfg(test)]
                break_diagnostic: None,
            })
        });
        let probe = candidates.next()?;
        candidates.next().is_none().then_some(probe)
    }

    pub(super) fn guard(&self) -> GuardedTransfer {
        self.guard
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn begin(
        &mut self,
        statement: StatementId,
        body: StatementId,
        scope: usize,
        state: &ValueState,
    ) {
        if statement != self.statement {
            return;
        }
        let (outer, second) = match (state.values.as_slice(), self.second_outer) {
            ([outer], None) => (outer, None),
            ([outer, second], Some(birth))
                if second.symbol == birth.0
                    && second.origin == birth.3
                    && second.declaration == birth.3
                    && second.scope_depth == scope =>
            {
                (outer, Some(second.clone()))
            }
            _ => {
                self.refused = true;
                return;
            }
        };
        if self.entry.is_some()
            || body != self.body
            || !settled(state)
            || outer.symbol != self.outer.0
            || outer.origin != self.outer.3
            || outer.declaration != self.outer.3
            || outer.scope_depth != scope
        {
            self.refused = true;
            return;
        }
        self.entry = Some(outer.clone());
        self.second_entry = second;
    }

    fn same_outer(&self, actual: &OwnedValue) -> bool {
        self.entry
            .as_ref()
            .is_some_and(|expected| retained_callback::same_live_value(actual, expected))
    }

    fn same_outers(&self, actual: &[OwnedValue]) -> bool {
        match (actual, self.second_entry.as_ref(), self.second_outer) {
            ([outer], None, None) => self.same_outer(outer),
            ([outer, second], Some(expected), Some(_)) => {
                self.same_outer(outer) && retained_callback::same_live_value(second, expected)
            }
            _ => false,
        }
    }

    fn outer_only(&self, state: &ValueState) -> bool {
        settled(state) && self.same_outers(&state.values)
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn split(
        &mut self,
        checker: &Checker<'_>,
        control: UnitExpressionId,
        arms: [StatementId; 2],
        incoming: &ValueState,
        states: &[ValueState],
    ) {
        if control != self.control {
            return;
        }
        let checked = (|| {
            if self.split.is_some() {
                return None;
            }
            let (current, outers) = incoming.values.split_last()?;
            let outer = outers.first()?;
            if !self.same_outers(outers)
                || current.symbol != self.carrier.0
                || current.declaration != self.carrier.3
                || current.origin != self.carrier.3
                || current.scope_depth != outer.scope_depth + 1
            {
                return None;
            }
            let [then, otherwise] = states else {
                return None;
            };
            let moving = match (
                then.position(self.carrier.0),
                otherwise.position(self.carrier.0),
            ) {
                (None, Some(_)) => 0,
                (Some(_), None) => 1,
                _ => return None,
            };
            let call = arm_expression(checker, arms[moving])?;
            let kept = arm_expression(checker, arms[1 - moving])?;
            static_output(checker, kept.expression())?;
            let edge = partial_edges(
                checker,
                control,
                (arms, incoming, states),
                call,
                self.carrier.0,
                None,
            )?;
            let (retained_carrier, retained_outers) = states[1 - moving].values.split_last()?;
            if edge.original_rank != outers.len()
                || edge.absent_arm != moving
                || !self.outer_only(&states[moving])
                || !self.same_outers(retained_outers)
                || !retained_callback::same_live_value(current, retained_carrier)
                || !self.same_outers(&edge.unaffected)
                || !retained_callback::same_live_value(&edge.retained, current)
            {
                return None;
            }
            Some(edge)
        })();
        if checked.is_none() {
            self.refused = true;
        }
        self.split = checked;
    }

    // Actual pre-drop_all state; no replay or inferred generation from the
    // now-empty Return successor. The carrier is already intersected away.
    pub(super) fn before_return(
        &mut self,
        checker: &Checker<'_>,
        scope: Option<UnitStatementId>,
        jump: ExpressionId,
        boundaries: &[usize],
        state: &ValueState,
    ) {
        if self.guard.role != TransferExit::Return {
            return;
        }
        if self.return_before
            || self.transfer_seen
            || self.refused
            || self.second_entry.is_none()
            || self.split.is_none()
            || self.common.is_some()
            || scope != Some(UnitStatementId::new(checker.source_unit, self.statement))
            || self.guard.jump != checker.unit_expression(jump)
            || self
                .entry
                .as_ref()
                .is_none_or(|outer| boundaries != [outer.scope_depth])
            || !self.outer_only(state)
        {
            self.refused = true;
            return;
        }
        self.return_before = true;
    }

    pub(super) fn return_rows(&self) -> Option<[PlannerDropFact; 2]> {
        if self.refused || self.guard.role != TransferExit::Return || !self.transfer_seen {
            return None;
        }
        self.return_rows
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn transfer(
        &mut self,
        checker: &Checker<'_>,
        scope: Option<UnitStatementId>,
        (role, jump): (TransferExit, ExpressionId),
        boundaries: &[usize],
        state: &ValueState,
        raw: &[PlannerDropFact],
    ) {
        if self.observe_inner_transfer(checker, scope, (role, jump), boundaries, state, raw) {
            return;
        }
        if scope != Some(UnitStatementId::new(checker.source_unit, self.statement)) {
            return;
        }
        if role == TransferExit::Return && self.guard.role == TransferExit::Return {
            let checked = (|| {
                if self.transfer_seen
                    || self.refused
                    || !self.return_before
                    || self.split.is_none()
                    || self.return_rows.is_some()
                    || self.guard.jump != checker.unit_expression(jump)
                    || self
                        .entry
                        .as_ref()
                        .is_none_or(|outer| boundaries != [outer.scope_depth])
                    || !settled(state)
                    || !state.values.is_empty()
                {
                    return None;
                }
                let older = self.entry.as_ref()?;
                let younger = self.second_entry.as_ref()?;
                super::mixed_cleanup::checked_peer_retirements(
                    PlannerDropPoint::ControlTransfer(jump),
                    raw,
                    [
                        (younger.symbol, younger.origin),
                        (older.symbol, older.origin),
                    ],
                )
            })();
            if let Some(rows) = checked {
                self.return_rows = Some(rows);
                self.transfer_seen = true;
            } else {
                self.refused = true;
            }
            return;
        }
        if self.transfer_seen
            || !self.nested_ready()
            || !self.common_ready()
            || self.split.is_none()
            || role != self.guard.role
            || !matches!(role, TransferExit::Continue | TransferExit::Break)
            || self.guard.jump != checker.unit_expression(jump)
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
        self.transfer_seen = true;
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn natural(
        &mut self,
        statement: StatementId,
        reached: bool,
        state: &ValueState,
        raw: &[PlannerDropFact],
    ) {
        if statement != self.statement {
            return;
        }
        if self.natural
            || !self.nested_ready()
            || !self.common_ready()
            || self.split.is_none()
            || !self.transfer_seen
            || !reached
            || !self.outer_only(state)
            || (self.guard.role == TransferExit::Return && self.return_rows().is_none())
            || raw.iter().any(|row| {
                // Only the already observed exact Return rows are permitted
                // in this body-fact stream; do not accept another transfer.
                if self.return_rows().is_some_and(|rows| rows.contains(row)) {
                    return false;
                }
                row.target() == PlannerDropTarget::Named(self.outer.0)
                    || self
                        .second_outer
                        .is_some_and(|birth| row.target() == PlannerDropTarget::Named(birth.0))
                    || row.target() == PlannerDropTarget::Named(self.carrier.0)
                    || matches!(row.point(), PlannerDropPoint::ControlTransfer(_))
                    || row.point() == PlannerDropPoint::AfterStatement(self.body)
            })
        {
            self.refused = true;
            return;
        }
        self.natural = true;
    }

    pub(super) fn ready(&self) -> bool {
        self.entry.is_some() && !self.refused
    }

    pub(super) fn split_edge(&self) -> Option<&PartialResourceEdges> {
        (!self.refused).then_some(self.split.as_ref()).flatten()
    }

    pub(super) fn matches_natural(&self, state: &ValueState, unaffected: &[OwnedValue]) -> bool {
        self.natural && !self.refused && self.outer_only(state) && self.same_outers(unaffected)
    }

    // This matches the original condition-state outer owner only at the
    // actual ordinary while exit, not a synthetic merge or a different loop.
    pub(super) fn matches_header_exit(
        &self,
        statement: UnitStatementId,
        condition: UnitExpressionId,
        depth: usize,
        boundaries: &[usize],
        state: &ValueState,
    ) -> bool {
        self.guard.role == TransferExit::Break
            && !self.refused
            && self.transfer_seen
            && self.natural
            && self.split.is_some()
            && statement == UnitStatementId::new(self.outer.0.source_unit(), self.statement)
            && condition == self.condition
            && self
                .entry
                .as_ref()
                .is_some_and(|outer| outer.scope_depth == depth)
            && boundaries.is_empty()
            && self.outer_only(state)
    }

    pub(super) fn pending(&self) -> Option<Vec<MixedLoopOuterPending>> {
        if self.refused
            || !self.nested_ready()
            || !self.common_ready()
            || !self.natural
            || !self.transfer_seen
            || self.split.is_none()
        {
            return None;
        }
        let make = |(symbol, formation, resource, declaration): ResourceBirth,
                    entry: &OwnedValue,
                    common| {
            MixedLoopOuterPending::new(
                symbol,
                formation,
                declaration,
                resource,
                UnitStatementId::new(symbol.source_unit(), self.function_body),
                entry.scope_depth,
                common,
            )
        };
        let mut rows = vec![make(
            self.outer,
            self.entry.as_ref()?,
            self.common
                .filter(|site| site.root == self.outer.0)
                .and(self.common_receipt.clone()),
        )];
        match (self.second_outer, self.second_entry.as_ref()) {
            (None, None) => {}
            (Some(birth), Some(entry))
                if matches!(
                    self.guard.role,
                    TransferExit::Continue | TransferExit::Break | TransferExit::Return
                ) =>
            {
                rows.push(make(
                    birth,
                    entry,
                    self.common
                        .filter(|site| site.root == birth.0)
                        .and(self.common_receipt.clone()),
                ));
            }
            _ => return None,
        }
        if self.guard.role == TransferExit::Return {
            let [younger, older] = self.return_rows()?;
            let [first, second] = rows.as_mut_slice() else {
                return None;
            };
            let source = self.outer.0.source_unit();
            first.bind_return_drop(older.into_unit(source))?;
            second.bind_return_drop(younger.into_unit(source))?;
        }
        Some(rows)
    }

    #[cfg(test)]
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn seal(
        &self,
        raw: &[PlannerDropFact],
        deferred: &[UnitOwnershipDeferredFact],
    ) -> Option<PlannerDropFact> {
        if self.refused
            || !self.natural
            || !self.transfer_seen
            || self.split.is_none()
            || deferred
                != [UnitOwnershipDeferredFact::new(
                    self.control,
                    OwnershipDeferredReason::ResourceLifetime,
                )]
        {
            return None;
        }
        let source = self.outer.0.source_unit();
        let units: Vec<_> = raw
            .iter()
            .copied()
            .map(|row| row.into_unit(source))
            .collect();
        let pending = self.pending()?;
        let [pending] = pending.as_slice() else {
            return None;
        };
        let sealed = pending.seal(&units)?;
        raw.iter()
            .copied()
            .find(|row| row.into_unit(source) == sealed.post_drop())
    }
}

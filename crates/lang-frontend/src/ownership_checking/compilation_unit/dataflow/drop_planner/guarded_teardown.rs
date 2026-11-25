//! Isolated teardown plans for two continuing concrete environments.
//! No child retirement, normal cleanup replacement or lowering admission.
use super::super::guarded_capture_incoming::Site;
use super::{DropPlanner, ExpressionId, OwnedValue, PlannerDropPoint, UnitSymbolId, ValueState};
use super::{action_source::ActionSource, owner_cleanup::OwnerTeardown};
use crate::ownership_checking::{
    ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource, UnitDropFact,
    UnitIterationCleanupAction,
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Scope {
    pending: Option<Pending>,
    pub(super) complete: BTreeMap<crate::type_checking::UnitExpressionId, Option<Plan>>,
}

struct Pending {
    site: Site,
    moved_children: [OwnedValue; 2],
    saw_move: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Receipt {
    pub(in super::super) pair: super::super::guarded_capture_incoming::Pair,
    pub(in super::super) plan: Plan,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in super::super) struct Plan {
    pub(in super::super) control: crate::type_checking::UnitExpressionId,
    pub(in super::super) arms: [Arm; 2],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in super::super) struct Arm {
    pub(in super::super) formation: crate::type_checking::UnitExpressionId,
    pub(in super::super) drops: [UnitDropFact; 2],
}

impl DropPlanner<'_, '_> {
    pub(in super::super) fn begin_guarded_teardown(
        &mut self,
        split: ExpressionId,
        arms: &[ValueState],
    ) {
        let control = self.checker.unit_expression(split);
        let Some(Some(pair)) = self.checker.guarded_capture_inputs.get(&control) else {
            return;
        };
        let prepare = || {
            let [left, right] = arms else { return None };
            let site = pair.site;
            let take = |arm: &ValueState, index: usize| {
                (arm.iterations.last()?.statement == site.provider
                    && arm.closures.get(&site.selected)
                        == Some(&site.formations[index].expression())
                    && arm.closure_asap.get(&site.selected) == Some(&true)
                    && !arm.replacements.contains(&site.selected))
                .then_some(())?;
                arm.clone().take(site.selected)
            };
            Some(Pending {
                site,
                moved_children: [take(left, 0)?, take(right, 1)?],
                saw_move: false,
            })
        };
        let duplicate = self
            .guarded_teardown
            .complete
            .insert(control, None)
            .is_some();
        if let Some(previous) = self.guarded_teardown.pending.take() {
            self.guarded_teardown
                .complete
                .insert(previous.site.control, None);
            return;
        }
        if !duplicate {
            self.guarded_teardown.pending = prepare();
        }
    }

    pub(in super::super) fn guard_capture_move(
        &mut self,
        wrapper: ExpressionId,
        symbol: UnitSymbolId,
        removed: Option<&OwnedValue>,
    ) {
        let Some(pending) = self.guarded_teardown.pending.as_mut() else {
            return;
        };
        if pending.site.wrapper.expression() != wrapper || pending.site.selected != symbol {
            return;
        }
        if !pending.saw_move
            && removed.is_some_and(|actual| {
                pending.moved_children.iter().any(|child| {
                    child.symbol == actual.symbol
                        && child.declaration == actual.declaration
                        && child.scope_depth == actual.scope_depth
                        && child.origin == actual.origin
                })
            })
        {
            pending.saw_move = true;
        } else {
            self.guarded_teardown.pending = None;
        }
    }

    pub(super) fn guard_capture_call_return(
        &mut self,
        call: ExpressionId,
        owner: UnitSymbolId,
        state: &ValueState,
    ) {
        let Some(pending) = self.guarded_teardown.pending.as_ref() else {
            return;
        };
        if pending.site.call.expression() != call || pending.site.owner != owner {
            return;
        }
        let pending = self
            .guarded_teardown
            .pending
            .take()
            .expect("checked pending scope");
        let site = pending.site;
        let complete = (|| {
            if !pending.saw_move
                || state.closures.get(&owner) != Some(&site.wrapper.expression())
                || state.iterations.last()?.statement != site.provider
                || state.replacements.contains(&owner)
                || state.capture_borrow_protects(owner)
                || state
                    .pending_borrows
                    .iter()
                    .any(|(_, symbol)| *symbol == owner)
                || self.call_return_copy_source == Some(owner)
                || self.borrow_source_protected(owner, state)
                || self.has_live_shared_capture(state, owner)
                || state
                    .iterations
                    .iter()
                    .any(|frame| frame.source_root == Some(owner))
            {
                return None;
            }
            let mut captures = self.checker.captures_of(site.wrapper.expression());
            let moved = captures.next()?;
            if captures.next().is_some()
                || moved.mode() != ClosureCaptureMode::Owned
                || moved.effect() != ClosureCaptureEffect::Move
                || moved.source() != UnitClosureCaptureSource::Symbol(site.selected)
            {
                return None;
            }
            let removed = state.clone().take(owner)?;
            let point = PlannerDropPoint::CallReturn(call);
            let scope = |formation, child: OwnedValue| {
                if child.symbol != site.selected || child.scope_depth != removed.scope_depth {
                    return None;
                }
                let mut actions = ActionSource::default();
                for (target, origin) in [
                    (
                        OwnerTeardown::Captured {
                            wrapper: site.wrapper.expression(),
                            source: moved.source(),
                        },
                        moved.reference_span(),
                    ),
                    (
                        OwnerTeardown::Named {
                            symbol: owner,
                            _closure: Some(site.wrapper.expression()),
                        },
                        removed.origin,
                    ),
                ] {
                    let drop = target
                        .fact(point, origin)
                        .into_unit(self.checker.source_unit);
                    actions.push((point, UnitIterationCleanupAction::Drop(drop)));
                }
                let mut issued = actions.iter();
                let (_, UnitIterationCleanupAction::Drop(captured)) = issued.next()? else {
                    return None;
                };
                let (_, UnitIterationCleanupAction::Drop(named)) = issued.next()? else {
                    return None;
                };
                Some(Arm {
                    formation,
                    drops: [captured.clone(), named.clone()],
                })
            };
            let [left, right] = pending.moved_children;
            Some(Plan {
                control: site.control,
                arms: [
                    scope(site.formations[0], left)?,
                    scope(site.formations[1], right)?,
                ],
            })
        })();
        self.guarded_teardown
            .complete
            .insert(site.control, complete);
    }
}

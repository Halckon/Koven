//! Own the ordinary planner's real replacement anchors without publishing unguarded edits.
use super::super::replacement_choice::Witness;
use super::*;
pub(in crate::ownership_checking::compilation_unit) mod common_backing;
use crate::ownership_checking::{
    UnitClosureCaptureSource, UnitDropFact, UnitDropTarget, UnitIterationCleanupAction as Action,
};
use crate::source::Span;
pub(super) use common_backing::CommonPlans;

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Receipt {
    pub(in crate::ownership_checking::compilation_unit) witness: Witness,
    pub(in crate::ownership_checking::compilation_unit) old: [UnitDropFact; 2],
    pub(in crate::ownership_checking::compilation_unit) exits: [[UnitDropFact; 2]; 2],
    pub(in crate::ownership_checking::compilation_unit) final_environment: UnitDropFact,
    pub(in crate::ownership_checking::compilation_unit) scoped: [[Action; 3]; 2],
}

pub(super) struct Plans<'a> {
    candidates: super::PlannerIndex<BTreeMap<usize, &'a Witness>>,
    current: Option<Box<Current<'a>>>,
    pub(super) complete: BTreeMap<UnitExpressionId, Option<Receipt>>,
}

struct Current<'a> {
    witness: &'a Witness,
    old: Option<(OwnedValue, Span)>,
    active: Option<(usize, usize)>,
    calls: [bool; 2],
    sources: [Option<[Span; 2]>; 2],
    formed: [Option<OwnedValue>; 2],
    taken: [bool; 2],
    exits: [Option<[UnitDropFact; 2]>; 2],
    old_end: bool,
    old_rows: Option<[UnitDropFact; 2]>,
    final_value: Option<OwnedValue>,
    invalid: bool,
}

impl<'a> Plans<'a> {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn fork_empty(
        &mut self,
    ) -> Self {
        Self {
            candidates: self.candidates.share(),
            current: None,
            complete: BTreeMap::new(),
        }
    }

    pub(super) fn new(checker: &'a Checker<'_>) -> Self {
        Self {
            candidates: checker
                .replacement_choice
                .complete
                .values()
                .flatten()
                // Same-source witnesses prove custody only; they cannot authorize
                // the existing distinct-source planner transaction.
                .filter(|w| !w.is_passive_backing())
                .map(|w| (w.site.statements[0].index(), w))
                .collect::<BTreeMap<_, _>>()
                .into(),
            current: None,
            complete: BTreeMap::new(),
        }
    }
    pub(super) fn begin(&mut self, stmt: StatementId) {
        let Some(witness) = self.candidates.get(&stmt.index()).copied() else {
            return;
        };
        let duplicate = self
            .complete
            .insert(witness.site.final_call, None)
            .is_some();
        if let Some(c) = self.current.as_mut() {
            c.invalid = true;
        } else if !duplicate {
            self.current = Some(Box::new(Current {
                witness,
                old: None,
                active: None,
                calls: [false; 2],
                sources: [None; 2],
                formed: [None, None],
                taken: [false; 2],
                exits: [None, None],
                old_end: false,
                old_rows: None,
                final_value: None,
                invalid: false,
            }));
        }
    }
    pub(super) fn start_arm(&mut self, id: UnitExpressionId, index: usize, base: usize) {
        let Some(c) = self
            .current
            .as_mut()
            .filter(|c| c.witness.site.rhs == id && index < 2)
        else {
            return;
        };
        c.invalid |= c.active.replace((index, base)).is_some();
    }
    pub(super) fn observe_formation(&mut self, id: UnitExpressionId, state: &ValueState) {
        let Some(c) = self.current.as_mut() else {
            return;
        };
        let Some((index, _)) = c.active else {
            return;
        };
        let site = &c.witness.site;
        if site.arms[index].replacement.formation != id {
            return;
        }
        let original = site.arms.each_ref().map(|arm| {
            state
                .position(arm.replacement.source)
                .map(|slot| state.values[slot].origin)
        });
        let [Some(left), Some(right)] = original else {
            c.invalid = true;
            return;
        };
        c.invalid |= !c.calls[index] || c.sources[index].replace([left, right]).is_some();
    }
    pub(super) fn insert(
        &mut self,
        statement: StatementId,
        symbol: UnitSymbolId,
        state: &ValueState,
    ) {
        let Some(c) = self.current.as_mut() else {
            return;
        };
        let site = &c.witness.site;
        let found = state
            .position(symbol)
            .map(|slot| state.values[slot].clone());
        if statement == site.statements[0] && symbol == site.root {
            let Some((value, backing)) = found.zip(state.position(site.old.source)) else {
                c.invalid = true;
                return;
            };
            c.invalid |= c
                .old
                .replace((value, state.values[backing].origin))
                .is_some();
        } else if let Some((index, _)) = c.active
            && symbol == site.arms[index].local
        {
            let Some(value) = found else {
                c.invalid = true;
                return;
            };
            c.invalid |= c.sources[index].is_none() || c.formed[index].replace(value).is_some();
        }
    }
    pub(super) fn watches_take(&self, id: UnitExpressionId) -> bool {
        self.current.as_ref().and_then(|current| {
            current
                .active
                .map(|(arm, _)| current.witness.site.arms[arm].result)
        }) == Some(id)
    }

    pub(super) fn take(
        &mut self,
        id: UnitExpressionId,
        closure: Option<ExpressionId>,
        value: Option<&OwnedValue>,
    ) {
        let Some(c) = self.current.as_mut() else {
            return;
        };
        let Some((index, _)) = c.active else {
            return;
        };
        let arm = &c.witness.site.arms[index];
        if arm.result != id {
            return;
        }
        c.invalid |= value.is_none()
            || c.formed[index].as_ref() != value
            || closure != Some(arm.replacement.formation.expression())
            || std::mem::replace(&mut c.taken[index], true);
    }
    pub(super) fn observe_call(&mut self, id: UnitExpressionId, state: &ValueState) {
        let Some(c) = self.current.as_mut() else {
            return;
        };
        let Some((index, _)) = c.active else {
            return;
        };
        let site = &c.witness.site;
        if site.arms[index].old_call != id {
            return;
        }
        let old = c.old.as_ref().map(|(value, _)| value);
        c.invalid |= !state.replacements.contains(&site.root)
            || state.closures.get(&site.root) != Some(&site.old.formation.expression())
            || state.position(site.root).map(|slot| &state.values[slot]) != old
            || std::mem::replace(&mut c.calls[index], true);
    }
    pub(super) fn finish_arm(
        &mut self,
        rhs: UnitExpressionId,
        index: usize,
        facts: &[PlannerDropFact],
    ) {
        let Some(c) = self
            .current
            .as_mut()
            .filter(|c| c.witness.site.rhs == rhs && index < 2)
        else {
            return;
        };
        let Some((arm, base)) = c.active.take() else {
            c.invalid = true;
            return;
        };
        let ([a, b], Some(origins)) = (&facts[base..], c.sources[index]) else {
            c.invalid = true;
            return;
        };
        let edge = PlannerDropPoint::BranchExit {
            control: rhs.expression(),
            branch: index,
        };
        let rows = [
            a.into_unit(rhs.source_unit()),
            b.into_unit(rhs.source_unit()),
        ];
        let expected = c
            .witness
            .site
            .arms
            .each_ref()
            .map(|arm| UnitDropTarget::Named(arm.replacement.source));
        c.invalid |= arm != index
            || !c.taken[index]
            || !c.calls[index]
            || a.point() != edge
            || b.point() != edge
            || !expected.into_iter().zip(origins).all(|(target, origin)| {
                rows.iter()
                    .filter(|row| row.target() == target && row.value_origin() == origin)
                    .count()
                    == 1
            })
            || c.exits[index].replace(rows).is_some();
    }
    pub(super) fn observe_old_end(
        &mut self,
        point: PlannerDropPoint,
        value: &OwnedValue,
        capture: crate::ownership_checking::UnitClosureCaptureDescriptor,
    ) {
        let Some(c) = self.current.as_mut() else {
            return;
        };
        let site = &c.witness.site;
        if point != PlannerDropPoint::AfterExpression(site.rhs.expression())
            || value.symbol != site.root
        {
            return;
        }
        c.invalid |= c.old.as_ref().is_none_or(|(old, _)| old != value)
            || capture.lambda() != site.old.formation
            || capture.source()
                != crate::ownership_checking::UnitClosureCaptureSource::Symbol(site.old.source)
            || std::mem::replace(&mut c.old_end, true);
    }
    pub(super) fn commit(
        &mut self,
        assignment: UnitExpressionId,
        state: &ValueState,
        facts: &[PlannerDropFact],
    ) {
        let Some(c) = self
            .current
            .as_mut()
            .filter(|c| c.witness.site.assignment == assignment)
        else {
            return;
        };
        let site = &c.witness.site;
        let ([a, b], Some((old, origin)), Some(pos)) =
            (facts, c.old.as_ref(), state.position(site.root))
        else {
            c.invalid = true;
            return;
        };
        let expected = PlannerDropPoint::AfterExpression(site.rhs.expression());
        let actual = [
            a.into_unit(assignment.source_unit()),
            b.into_unit(assignment.source_unit()),
        ];
        let new = &state.values[pos];
        if !c.old_end
            || c.active.is_some()
            || c.exits.iter().any(Option::is_none)
            || a.point() != expected
            || b.point() != expected
            || actual[0].target() != UnitDropTarget::Named(site.root)
            || actual[0].value_origin() != old.origin
            || actual[1].target() != UnitDropTarget::Named(site.old.source)
            || actual[1].value_origin() != *origin
            || new == old
            || state.position(site.old.source).is_some()
        {
            c.invalid = true;
            return;
        }
        c.invalid |=
            c.old_rows.replace(actual).is_some() || c.final_value.replace(new.clone()).is_some();
    }
    pub(super) fn terminal(
        &mut self,
        point: PlannerDropPoint,
        value: &OwnedValue,
        facts: &[PlannerDropFact],
    ) {
        let Some(c) = self.current.as_ref().filter(|c| {
            c.witness.site.root == value.symbol
                && point == PlannerDropPoint::CallReturn(c.witness.site.final_call.expression())
        }) else {
            return;
        };
        let site = &c.witness.site;
        let call = site.final_call;
        let Some(c) = self.current.take() else {
            return;
        };
        let ([row], [Some(left), Some(right)], Some(old)) = (facts, c.exits, c.old_rows) else {
            return;
        };
        let final_environment = row.into_unit(call.source_unit());
        if c.invalid
            || c.final_value.as_ref() != Some(value)
            || row.point() != point
            || final_environment.target() != UnitDropTarget::Named(value.symbol)
            || final_environment.value_origin() != value.origin
        {
            return;
        }
        let exits = [left, right];
        let relocation = |index: usize| {
            let arm = &site.arms[index];
            let source = arm.replacement.source;
            let anchor = exits[index]
                .iter()
                .find(|row| row.target() == UnitDropTarget::Named(source))?;
            let backing = PlannerDropFact::new(
                point,
                PlannerDropTarget::Named(source),
                anchor.value_origin(),
            )
            .into_unit(call.source_unit());
            Some([
                super::owner_transport::capture::shared_capture_end_action(
                    arm.replacement.formation,
                    UnitClosureCaptureSource::Symbol(source),
                ),
                Action::Drop(final_environment),
                Action::Drop(backing),
            ])
        };
        let (Some(left), Some(right)) = (relocation(0), relocation(1)) else {
            return;
        };
        self.complete.insert(
            call,
            Some(Receipt {
                witness: c.witness.clone(),
                old,
                exits,
                final_environment,
                scoped: [left, right],
            }),
        );
    }
}

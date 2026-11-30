//! Exact unpublished ordinary mirror. Independent worker lanes own runtime cleanup.
use super::*;
use crate::ownership_checking::{UnitDropFact, UnitIterationExitKind as Exit};

/// One actual local Planner output. Ordinals are not runtime owner IDs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit::dataflow) struct Projection {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) drops:
        Vec<(usize, UnitDropFact)>,
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) loan_ends:
        [(usize, Row); 4],
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) provider:
        UnitStatementId,
}

impl Receipt {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn inspect_mirror(
        &self,
        planner: &DropPlanner<'_, '_>,
    ) -> Option<Projection> {
        use crate::ownership_checking::compilation_unit::dataflow::named_cleanup_scope::point_in_owner;
        let checker = planner.checker;
        if !std::sync::Arc::ptr_eq(&self.token, checker.typed.analysis_owner())
            || self.site.source_unit() != checker.source_unit
        {
            return None;
        }
        let item = checker
            .parsed
            .ast()
            .items()
            .get(self.site.item())
            .ok()?
            .span();
        let source = checker.source_unit;
        let cut = |point| point_in_owner(checker, item, point);
        let mut drops = Vec::new();
        for (ordinal, fact) in planner.facts.iter().enumerate() {
            let fact = fact.into_unit(source);
            if cut(fact.point())? {
                drops.push((ordinal, fact));
            }
        }
        if planner
            .conditional_receiver_facts
            .iter()
            .any(|fact| cut(fact.into_unit(source).point()) != Some(false))
        {
            return None;
        }
        let [zero, _] = &self.exhaustion;
        // The ordinary single path has only the first commit and actual zero
        // continuation. Nonzero cleanup is never inferred from this flat mirror.
        let (before_terminal, terminal) = zero.split_at_checked(3)?;
        let expected_drops = self
            .first
            .iter()
            .chain(before_terminal)
            .chain(self.outer_skip.iter().map(|outer| &outer.release))
            .chain(terminal)
            .filter_map(|(_, action)| match action {
                Action::Drop(fact) => Some(*fact),
                _ => None,
            });
        if !drops.iter().map(|(_, fact)| *fact).eq(expected_drops) {
            return None;
        }

        let mut loan_ends = Vec::new();
        for (ordinal, (point, action)) in planner
            .iteration_actions
            .iter()
            .filter(|(_, action)| {
                matches!(
                    action,
                    Action::EndCallLoan(_)
                        | Action::EndReceiverLoan(_)
                        | Action::EndCaptureLoan { .. }
                )
            })
            .enumerate()
        {
            let point = point.into_unit(source);
            if cut(point)? {
                loan_ends.push((ordinal, (point, action.clone())));
            }
        }
        let returns = self.reader_returns.as_ref()?;
        // Exactly four distinct source-qualified ends; caller cleanup order is
        // already proven separately at the body and terminal planner cuts.
        let expected_ends = self
            .first
            .iter()
            .chain(zero)
            .filter(|(_, action)| matches!(action, Action::EndCaptureLoan { .. }))
            .chain(returns);
        if loan_ends.len() != 4
            || !expected_ends
                .into_iter()
                .all(|row| loan_ends.iter().filter(|(_, actual)| actual == row).count() == 1)
        {
            return None;
        }

        let actual = planner.iteration_plans().ok()?;
        let mut candidates = actual.iter().filter(|iteration| {
            cut(UnitDropPoint::LoopExit(iteration.descriptor().statement())) != Some(false)
        });
        let plan = candidates.next()?;
        let provider = self.provider.descriptor().statement();
        if candidates.next().is_some()
            || plan.descriptor() != self.provider.descriptor()
            || plan.source() != self.provider.source()
            || plan.source_access() != self.provider.source_access()
            || !planner.map_iteration_plans().ok()?.iter().all(|plan| {
                cut(UnitDropPoint::LoopExit(plan.descriptor().statement())) == Some(false)
            })
        {
            return None;
        }
        let [delivery, exhaustion] = plan.exits() else {
            return None;
        };
        let delivery_matches = {
            let broken = self.break_teardown.as_ref();
            if let Some(broken) = broken {
                delivery
                    .actions()
                    .iter()
                    .eq(broken.iter().map(|(_, action)| action))
            } else {
                delivery.actions() == std::slice::from_ref(&self.element_end.1)
            }
        };
        if delivery.kind() != self.completion.exit()
            || delivery.point() != self.element_end.0
            || !delivery_matches
            || exhaustion.kind() != Exit::Exhaustion
            || exhaustion.point() != UnitDropPoint::LoopExit(provider)
            || !exhaustion.actions().iter().eq(zero
                .iter()
                .filter_map(|(point, action)| (*point == exhaustion.point()).then_some(action)))
        {
            return None;
        }
        Some(Projection {
            drops,
            loan_ends: loan_ends.try_into().ok()?,
            provider,
        })
    }
}

impl Projection {
    /// Verify the unmodified exact rows again before partition, then mutate
    /// only the named function's taken mirror. No partial success is used.
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn partition(
        self,
        mut actual: super::Analysis,
    ) -> Option<super::Analysis> {
        // These sibling receipts still use source-global drop ordinals.
        // Do not publish a projection that silently shifts their anchors.
        if !actual.common_backing_choices.is_empty()
            || !actual.conditional_receiver_drops.is_empty()
        {
            return None;
        }
        if self
            .drops
            .iter()
            .any(|(ordinal, row)| actual.drops.get(*ordinal) != Some(row))
            || self
                .loan_ends
                .iter()
                .any(|(ordinal, row)| actual.iteration_loan_ends.get(*ordinal) != Some(row))
            || actual
                .iterations
                .iter()
                .filter(|p| p.descriptor().statement() == self.provider)
                .count()
                != 1
            || actual
                .iteration_conditional_scopes
                .iter()
                .any(|(_, providers)| providers.contains(&self.provider))
        {
            return None;
        }
        let mut index = 0;
        actual.drops.retain(|_| {
            let keep = self.drops.iter().all(|(ordinal, _)| *ordinal != index);
            index += 1;
            keep
        });
        index = 0;
        actual.iteration_loan_ends.retain(|_| {
            let keep = self.loan_ends.iter().all(|(ordinal, _)| *ordinal != index);
            index += 1;
            keep
        });
        actual
            .iterations
            .retain(|p| p.descriptor().statement() != self.provider);
        actual
            .iteration_required_exits
            .retain(|(id, _, _)| *id != self.provider);
        actual
            .iteration_owner_scopes
            .retain(|(id, _, _)| *id != self.provider);
        Some(actual)
    }
}

// Seal the actual independent branch before the ordinary mirror comparison.
// That comparison must then consume exactly all six measured drop identities.
impl Receipt {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn seal_scoped_skip(
        &mut self,
        outer: super::super::skipped_direct::Outer,
        skipped: super::super::skipped_direct::Skipped,
    ) -> Option<()> {
        let [_, _, (_, Action::Drop(entered_unused)), terminal @ ..] =
            self.exhaustion[0].as_slice()
        else {
            return None;
        };
        let (_, Action::Drop(skipped_unused)) = &skipped.released else {
            return None;
        };
        if self.outer_skip.is_some()
            || entered_unused.target() != skipped_unused.target()
            || entered_unused.value_origin() != skipped_unused.value_origin()
            || terminal != skipped.terminal.as_slice()
            || skipped.released.0
                != (UnitDropPoint::BranchExit {
                    control: outer.control,
                    branch: 1,
                })
        {
            return None;
        }
        self.outer_skip = Some(OuterSkip {
            condition: outer.condition,
            flag: outer.flag,
            release: skipped.released,
        });
        Some(())
    }
}

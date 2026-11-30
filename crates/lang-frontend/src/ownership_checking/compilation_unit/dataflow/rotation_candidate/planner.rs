//! Validate the complete affected projection of the actual Planner output.
//! The flat mirror describes zero exhaustion only; it is not role cleanup.
use super::{Checker, Site, UnitIterationOwnershipPlan};
mod partition;
use crate::ownership_checking::{
    UnitClosureCaptureDescriptor, UnitDropFact, UnitDropPoint, UnitDropTarget,
    UnitIterationCleanupAction as Action, UnitIterationExitKind as Exit,
};
use partition::Projection;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Receipt {
    pub(in crate::ownership_checking::compilation_unit) mirror: [(usize, UnitDropFact); 5],
    pub(in crate::ownership_checking::compilation_unit) providers: [UnitIterationOwnershipPlan; 2],
    projection: Projection,
}

impl Receipt {
    pub(super) fn seal(
        checker: &Checker<'_>,
        site: Site,
        templates: [&UnitIterationOwnershipPlan; 2],
        actual: &super::super::drop_planner::Analysis,
        reader_loan: &crate::ownership_checking::UnitLoanFact,
    ) -> Option<Self> {
        if !actual.deferred.is_empty() {
            return None;
        }
        let [_, prior, root] = site.bindings;
        let terminal = UnitDropPoint::CallReturn(site.terminal);
        let named = |symbol, point| {
            Some(UnitDropFact::new(
                point,
                UnitDropTarget::Named(symbol),
                checker.symbol_span(symbol).ok()?,
            ))
        };
        let captured = |field: UnitClosureCaptureDescriptor| {
            UnitDropFact::new(
                terminal,
                UnitDropTarget::Captured {
                    closure: site.outer,
                    source: field.source(),
                },
                field.reference_span(),
            )
        };
        let expected = [
            named(prior, UnitDropPoint::AfterExpression(site.transfer_rhs))?,
            named(root, UnitDropPoint::LoopExit(site.providers[0]))?,
            captured(site.outer_fields[1]),
            captured(site.outer_fields[0]),
            named(site.outer_holder, terminal)?,
        ];
        let mirror = match_mirror(site, &actual.drops, expected)?;
        // No hidden conditional receiver retirement at one of the same cuts.
        if actual
            .conditional_receiver_drops
            .iter()
            .any(|row| affected_point(site, row.point()))
        {
            return None;
        }
        let required = [0, 1].into_iter().flat_map(|index| {
            let provider = site.providers[index];
            [
                (
                    provider,
                    Exit::Fallthrough,
                    UnitDropPoint::AfterStatement(site.bodies[index]),
                ),
                (
                    provider,
                    Exit::Exhaustion,
                    UnitDropPoint::LoopExit(provider),
                ),
            ]
        });
        if actual
            .iteration_required_exits
            .iter()
            .copied()
            .filter(|(provider, _, point)| {
                site.providers.contains(provider) || affected_point(site, *point)
            })
            .ne(required)
        {
            return None;
        }
        let mut plans = [None, None];
        for plan in &actual.iterations {
            let provider = plan.descriptor().statement();
            let Some(index) = site.providers.iter().position(|id| *id == provider) else {
                continue;
            };
            if plans[index].is_some()
                || plan.descriptor() != templates[index].descriptor()
                || plan.source_kind() != templates[index].source_kind()
                || plan.source_access() != templates[index].source_access()
                || !plan.bindings().is_empty()
                || !templates[index].bindings().is_empty()
            {
                return None;
            }
            let [delivery, exhausted] = plan.exits() else {
                return None;
            };
            if delivery.kind() != Exit::Fallthrough
                || delivery.point() != UnitDropPoint::AfterStatement(site.bodies[index])
                || delivery.actions() != [Action::EndElement(provider)]
                || exhausted.kind() != Exit::Exhaustion
                || exhausted.point() != UnitDropPoint::LoopExit(provider)
            {
                return None;
            }
            let mut exhaustion = vec![
                Action::FinishProvider(provider),
                Action::EndSource(provider),
            ];
            if index == 0 {
                // Real zero-only mirror row, not a provider-common action.
                exhaustion.push(Action::Drop(mirror[1].1));
            }
            if exhausted.actions() != exhaustion {
                return None;
            }
            plans[index] = Some(plan.clone());
        }
        let [first, next] = plans;
        let projection = Projection::prepare(checker, site, actual, &mirror, reader_loan)?;
        Some(Self {
            projection,
            mirror,
            providers: [first?, next?],
        })
    }

    pub(super) fn partition_source(
        &self,
        actual: super::super::drop_planner::Analysis,
    ) -> Option<super::super::drop_planner::Analysis> {
        self.projection.partition(actual, &self.mirror)
    }

    #[cfg(test)]
    pub(super) fn residual_counts(&self) -> (usize, usize) {
        let (_, drops, iterations) = self.projection.counts();
        (drops, iterations)
    }

    #[cfg(test)]
    pub(super) fn assert_residual(&self, ordinary: &super::super::drop_planner::Analysis) {
        assert!(
            ordinary
                .drops
                .iter()
                .all(|row| !self.mirror.iter().any(|(_, old)| old == row))
        );
        assert!(ordinary.iterations.iter().all(|p| {
            self.providers
                .iter()
                .all(|owned| owned.descriptor().statement() != p.descriptor().statement())
        }));
    }

    #[cfg(test)]
    pub(super) fn assert_observed_rows(&self, site: Site) {
        assert_eq!(self.projection.counts().0, 5);
        assert!(self.mirror.is_sorted_by_key(|(ordinal, _)| *ordinal));
        let actual = self.mirror.map(|(_, fact)| fact);
        assert_eq!(
            self.providers
                .each_ref()
                .map(|p| p.descriptor().statement()),
            site.providers
        );
        assert!(match_mirror(site, &actual, actual).is_some());

        let mut wrong = actual;
        wrong.swap(2, 3);
        assert!(match_mirror(site, &wrong, actual).is_none());
        wrong[3] = wrong[2];
        assert!(match_mirror(site, &wrong, actual).is_none());
        assert!(match_mirror(site, &actual[..4], actual).is_none());
        let extra = actual.into_iter().chain([actual[1]]).collect::<Vec<_>>();
        assert!(match_mirror(site, &extra, actual).is_none());
    }
}

fn affected_point(site: Site, point: UnitDropPoint) -> bool {
    point == UnitDropPoint::AfterExpression(site.transfer_rhs)
        || point == UnitDropPoint::CallReturn(site.terminal)
        || site
            .bodies
            .map(UnitDropPoint::AfterStatement)
            .contains(&point)
        || site.providers.map(UnitDropPoint::LoopExit).contains(&point)
}

fn match_mirror(
    site: Site,
    drops: &[UnitDropFact],
    expected: [UnitDropFact; 5],
) -> Option<[(usize, UnitDropFact); 5]> {
    let mut actual = drops.iter().copied().enumerate().filter(|(_, row)| {
        affected_point(site, row.point())
            || matches!(row.target(), UnitDropTarget::Named(symbol)
                if symbol == site.bindings[2] || symbol == site.outer_holder)
            || matches!(row.target(), UnitDropTarget::Captured { closure, .. } if closure == site.outer)
    });
    let mut sealed = [(0, expected[0]); 5];
    for (slot, fact) in sealed.iter_mut().zip(expected) {
        let actual = actual.next()?;
        if actual.1 != fact {
            return None;
        }
        *slot = actual;
    }
    if actual.next().is_some() {
        return None;
    }
    Some(sealed)
}

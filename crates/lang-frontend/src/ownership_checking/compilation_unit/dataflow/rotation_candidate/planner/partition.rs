//! Before publication, remove only the authorized lexical owner scope.
use super::super::super::named_cleanup_scope::point_in_owner;
use super::*;
use crate::{ownership_checking::UnitLoanFact, type_checking::UnitStatementId};
type Analysis = super::super::super::drop_planner::Analysis;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Projection {
    providers: [UnitStatementId; 2],
    retired: [usize; 5],
    ordinary_drops: usize,
    ordinary_iterations: usize,
    reader_end: (usize, UnitDropPoint, UnitLoanFact),
}

impl Projection {
    pub(super) fn prepare(
        checker: &Checker<'_>,
        site: Site,
        actual: &Analysis,
        rows: &[(usize, UnitDropFact); 5],
        reader_loan: &UnitLoanFact,
    ) -> Option<Self> {
        let owner = checker
            .parsed
            .ast()
            .items()
            .get(site.function.item())
            .ok()?
            .span();
        let retired = rows.map(|(ordinal, _)| ordinal);
        // Audit the full chosen owner, not just the five expected points:
        // another drop, call/receiver/capture-end, or iteration inside this
        // exact function has no consumer in the dedicated Refine route.
        let cut = |point| point_in_owner(checker, owner, point);
        for (ordinal, row) in actual.drops.iter().enumerate() {
            if cut(row.point())? != retired.contains(&ordinal) {
                return None;
            }
        }
        for row in &actual.conditional_receiver_drops {
            if cut(row.point())? {
                return None;
            }
        }
        let mut local_loan_ends = Vec::new();
        for (ordinal, (point, action)) in actual.iteration_loan_ends.iter().enumerate() {
            if cut(*point)? {
                local_loan_ends.push((ordinal, *point, action));
            }
        }
        let reader_end = match_reader_end(&local_loan_ends, reader_loan)?;
        #[cfg(test)]
        {
            let actual = local_loan_ends[0];
            assert!(match_reader_end(&[actual, actual], reader_loan).is_none());
            assert!(
                match_reader_end(
                    &[(
                        actual.0,
                        UnitDropPoint::LoopExit(site.providers[0]),
                        actual.2
                    )],
                    reader_loan
                )
                .is_none()
            );
            assert!(match_reader_end(&[], reader_loan).is_none());
        }
        for (row, providers) in &actual.iteration_conditional_scopes {
            if cut(row.point())? || providers.iter().any(|id| site.providers.contains(id)) {
                return None;
            }
        }
        for provider in &actual.iterations {
            let id = provider.descriptor().statement();
            if cut(UnitDropPoint::LoopExit(id))? != site.providers.contains(&id) {
                return None;
            }
        }
        for provider in &actual.map_iterations {
            if cut(UnitDropPoint::LoopExit(provider.descriptor().statement()))? {
                return None;
            }
        }
        Some(Self {
            providers: site.providers,
            retired,
            ordinary_drops: actual.drops.len().checked_sub(rows.len())?,
            ordinary_iterations: actual.iterations.len().checked_sub(site.providers.len())?,
            reader_end,
        })
    }

    pub(super) fn partition(
        &self,
        mut actual: Analysis,
        rows: &[(usize, UnitDropFact); 5],
    ) -> Option<Analysis> {
        // The proof is consumed against the exact actual rows, not a derived
        // scope ID or matching span having regained ambiguous ownership.
        if rows.map(|(ordinal, _)| ordinal) != self.retired
            || rows
                .iter()
                .any(|(ordinal, row)| actual.drops.get(*ordinal) != Some(row))
        {
            return None;
        }
        let (ordinal, point, loan) = &self.reader_end;
        let (actual_point, action) = actual.iteration_loan_ends.get(*ordinal)?;
        if actual_point != point || !matches!(action, Action::EndCallLoan(actual) if actual == loan)
        {
            return None;
        }
        actual.iteration_loan_ends.remove(*ordinal);
        let mut ordinal = 0;
        actual.drops.retain(|_| {
            let keep = !self.retired.contains(&ordinal);
            ordinal += 1;
            keep
        });
        actual
            .iterations
            .retain(|p| !self.providers.contains(&p.descriptor().statement()));
        actual
            .iteration_required_exits
            .retain(|(id, _, _)| !self.providers.contains(id));
        actual
            .iteration_owner_scopes
            .retain(|(id, _, _)| !self.providers.contains(id));
        (actual.drops.len() == self.ordinary_drops
            && actual.iterations.len() == self.ordinary_iterations)
            .then_some(actual)
    }

    #[cfg(test)]
    pub(super) fn counts(&self) -> (usize, usize, usize) {
        (
            self.retired.len(),
            self.ordinary_drops,
            self.ordinary_iterations,
        )
    }
}

fn match_reader_end(
    ends: &[(usize, UnitDropPoint, &Action)],
    reader: &UnitLoanFact,
) -> Option<(usize, UnitDropPoint, UnitLoanFact)> {
    let [(ordinal, point, Action::EndCallLoan(actual))] = ends else {
        return None;
    };
    (*point == UnitDropPoint::CallReturn(reader.call()) && actual == reader)
        .then(|| (*ordinal, *point, actual.clone()))
}

//! Keep the whole-call inventory and per-point order of direct loan ends.
use super::{HashMap, RefineDropIndex, UnitDirectCallLoanEndFact, UnitDropPoint, UnitExpressionId};

#[derive(Default)]
pub(super) struct Rows {
    by_point: HashMap<UnitDropPoint, Vec<usize>>,
    counts_by_call: HashMap<UnitExpressionId, usize>,
}

impl RefineDropIndex {
    fn direct_call_end_index(&self, facts: &[UnitDirectCallLoanEndFact]) -> &Rows {
        self.direct_call_ends.get_or_init(|| {
            let mut rows = Rows::default();
            for (ordinal, fact) in facts.iter().enumerate() {
                #[cfg(test)]
                super::super::temporary_receipt::drop_lookup_work::index_one_end();
                rows.by_point.entry(fact.point()).or_default().push(ordinal);
                *rows.counts_by_call.entry(fact.loan().call()).or_default() += 1;
            }
            rows
        })
    }

    /// Keep the real direct end sequence and point-relative drop counts.
    pub(in crate::ssa::refine) fn direct_call_end_rows(
        &self,
        point: UnitDropPoint,
        facts: &[UnitDirectCallLoanEndFact],
    ) -> &[usize] {
        if facts.is_empty() {
            return &[];
        }
        self.direct_call_end_index(facts)
            .by_point
            .get(&point)
            .map_or(&[], Vec::as_slice)
    }

    /// Count even unexpected points and duplicates for this source-qualified call.
    pub(in crate::ssa::refine) fn direct_call_end_count(
        &self,
        call: UnitExpressionId,
        facts: &[UnitDirectCallLoanEndFact],
    ) -> usize {
        if facts.is_empty() {
            return 0;
        }
        self.direct_call_end_index(facts)
            .counts_by_call
            .get(&call)
            .copied()
            .unwrap_or(0)
    }
}

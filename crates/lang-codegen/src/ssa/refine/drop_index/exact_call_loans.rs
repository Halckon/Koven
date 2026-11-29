//! Qualified call loan rows for exact receipt proof; duplicates remain ambiguous.
use super::{BorrowUseKey, HashMap, RefineDropIndex, UnitExpressionId, UnitLoanFact};

pub(super) struct Rows {
    by_use: HashMap<BorrowUseKey, Option<usize>>,
    counts: HashMap<UnitExpressionId, usize>,
}

impl RefineDropIndex {
    fn call_loan_rows(&self, facts: &[UnitLoanFact]) -> &Rows {
        self.exact_call_loans.get_or_init(|| {
            let mut by_use = HashMap::with_capacity(facts.len());
            let mut counts = HashMap::new();
            for (ordinal, row) in facts.iter().enumerate() {
                #[cfg(test)]
                super::super::receiver_receipt::work_count::visit(|c| {
                    c.exact_call_loan_index_rows += 1
                });
                *counts.entry(row.call()).or_default() += 1;
                by_use
                    .entry((row.call(), row.argument()))
                    .and_modify(|prior| *prior = None)
                    .or_insert(Some(ordinal));
            }
            Rows { by_use, counts }
        })
    }

    pub(in crate::ssa::refine) fn call_loan_count(
        &self,
        call: UnitExpressionId,
        facts: &[UnitLoanFact],
    ) -> usize {
        self.call_loan_rows(facts)
            .counts
            .get(&call)
            .copied()
            .unwrap_or(0)
    }

    /// Exact identity, not the existence-only shared operand set.
    pub(in crate::ssa::refine) fn exact_call_loan<'a>(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        facts: &'a [UnitLoanFact],
    ) -> Option<&'a UnitLoanFact> {
        let rows = self.call_loan_rows(facts);
        #[cfg(test)]
        super::super::receiver_receipt::work_count::visit(|c| c.exact_call_loan_queries += 1);
        facts.get((*rows.by_use.get(&(call, argument))?)?)
    }
}

//! Qualified call loan rows for exact receipt proof; duplicates remain ambiguous.
use super::{
    BorrowUseKey, HashMap, RefineDropIndex, UnitExpressionId, UnitLoanFact, UnitLoanTarget,
};
use lang_frontend::{name_resolution::UnitSymbolId, ownership_checking::LoanKind};
use std::collections::HashSet;

pub(super) struct Rows {
    by_use: HashMap<BorrowUseKey, Option<usize>>,
    counts: HashMap<UnitExpressionId, usize>,
    temporary_shared: HashSet<BorrowUseKey>,
}

impl RefineDropIndex {
    fn call_loan_rows(&self, facts: &[UnitLoanFact]) -> &Rows {
        self.exact_call_loans.get_or_init(|| {
            let mut by_use = HashMap::with_capacity(facts.len());
            let mut counts = HashMap::new();
            let mut temporary_shared = HashSet::new();
            for (ordinal, row) in facts.iter().enumerate() {
                #[cfg(test)]
                super::super::receiver_receipt::work_count::visit(|c| {
                    c.exact_call_loan_index_rows += 1
                });
                *counts.entry(row.call()).or_default() += 1;
                if is_temporary_shared(row, row.argument()) {
                    temporary_shared.insert((row.call(), row.argument()));
                }
                by_use
                    .entry((row.call(), row.argument()))
                    .and_modify(|prior| *prior = None)
                    .or_insert(Some(ordinal));
            }
            Rows {
                by_use,
                counts,
                temporary_shared,
            }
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

fn is_temporary_shared(row: &UnitLoanFact, argument: UnitExpressionId) -> bool {
    row.kind() == LoanKind::Shared && row.target() == &UnitLoanTarget::Temporary(argument)
}

impl super::super::RefineInputs<'_> {
    /// A synchronous argument borrows a specific direct field of a known root.
    pub(in crate::ssa::refine) fn has_shared_field_argument(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        root: UnitSymbolId,
        field: UnitSymbolId,
    ) -> bool {
        let facts = self.owned.loans();
        let exact = self.drop_index.map_or_else(
            || {
                let mut rows = facts
                    .iter()
                    .filter(|row| row.call() == call && row.argument() == argument);
                let row = rows.next()?;
                rows.next().is_none().then_some(row)
            },
            |index| index.exact_call_loan(call, argument, facts),
        );
        exact.is_some_and(|loan| {
            loan.kind() == LoanKind::Shared
                && matches!(loan.target(), UnitLoanTarget::Place(place)
                    if place.root() == root && place.as_field_path() == Some(&[field]))
        })
    }

    /// Copies into nullable storage borrow the exact computed argument, not an
    /// unrelated Place, receiver loan or another source unit's local ID.
    pub(in crate::ssa::refine) fn has_shared_argument_temporary(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
    ) -> bool {
        let facts = self.owned.loans();
        self.drop_index.map_or_else(
            || {
                facts.iter().any(|row| {
                    row.call() == call
                        && row.argument() == argument
                        && is_temporary_shared(row, argument)
                })
            },
            |index| {
                #[cfg(test)]
                super::super::receiver_receipt::work_count::visit(|c| {
                    c.temporary_shared_call_loan_queries += 1
                });
                index
                    .call_loan_rows(facts)
                    .temporary_shared
                    .contains(&(call, argument))
            },
        )
    }
}

#[test]
fn nullable_borrow_results_index_temporary_arguments_once_per_unit() {
    use crate::ssa::{refine::receiver_receipt::work_count::observe, unit_lower_test_support};
    use lang_frontend::{
        name_resolution::SourceUnitInput, source::SourceMap, type_checking::standard_environments,
    };
    use std::fmt::Write as _;

    for n in [8, 16] {
        let mut text = String::from(
            "fun view(value: Int): borrow Int from value = value\nfun observe(value: Int?): Unit {}\n",
        );
        for i in 0..n {
            writeln!(
                text,
                "fun run{i}(value: Int): Unit {{ observe(view(value)) }}"
            )
            .unwrap();
        }
        text.push_str("fun entry(): Unit {\n");
        for i in 0..n {
            writeln!(text, "run{i}(7)").unwrap();
        }
        text.push_str("}\n");

        let mut sources = SourceMap::new();
        let (source, parsed) =
            unit_lower_test_support::parsed(&mut sources, "temporary-shared-count.ko", &text);
        let inputs = [SourceUnitInput::memory_document(source, &parsed)];
        let (environment, types) = standard_environments();
        let (names, typed, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let entry = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|d| d.name() == "entry")
            .unwrap()
            .id();
        let ((result, routes), counts) = observe(|| {
            crate::ssa::refine::observe_routing(|| {
                crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                    &sources, &inputs, &names, &types, &typed, &owned, entry,
                )
            })
        });
        let (program, _) = result.expect("ordinary Unit with nested nullable argument");
        crate::ssa::verify::verify_program(&program).unwrap();
        assert_eq!(
            routes.iter().filter(|name| name.contains(".run")).count(),
            n
        );
        assert_eq!(
            counts.exact_call_loan_index_rows,
            owned.ownership().loans().len()
        );
        assert_eq!(counts.temporary_shared_call_loan_queries, 2 * n);
    }
}

//! Index actual borrowed-call sources, preserving first and unique queries.
use super::{HashMap, RefineDropIndex, UnitExpressionId};
use lang_frontend::ownership_checking::BorrowSourceLoan;

type Source = BorrowSourceLoan<UnitExpressionId>;
pub(super) type Rows = HashMap<UnitExpressionId, (usize, bool)>;

impl super::super::RefineInputs<'_> {
    pub(in crate::ssa::refine) fn forwarded_source(
        &self,
        call: UnitExpressionId,
    ) -> Option<&Source> {
        let sources = self.owned.borrow_results().forwarded_source_loans();
        self.find_forwarded_source(sources, call, false)
    }

    pub(in crate::ssa::refine) fn unique_forwarded_source(
        &self,
        call: UnitExpressionId,
    ) -> Option<&Source> {
        let sources = self.owned.borrow_results().forwarded_source_loans();
        self.find_forwarded_source(sources, call, true)
    }

    fn find_forwarded_source<'a>(
        &self,
        sources: &'a [Source],
        call: UnitExpressionId,
        unique: bool,
    ) -> Option<&'a Source> {
        if sources.is_empty() {
            return None;
        }
        if let Some(index) = self.drop_index {
            return index.forwarded_source(sources, call, unique);
        }
        let mut matches = sources.iter().filter(|source| source.call() == call);
        let first = matches.next()?;
        if unique && matches.next().is_some() {
            return None;
        }
        Some(first)
    }
}

impl RefineDropIndex {
    pub(super) fn forwarded_source<'a>(
        &self,
        sources: &'a [Source],
        call: UnitExpressionId,
        unique: bool,
    ) -> Option<&'a Source> {
        #[cfg(test)]
        super::borrow_return_origins::work::visit_forwarded(Some(unique));
        let rows = self.forwarded_sources.get_or_init(|| {
            let mut rows = Rows::new();
            for (ordinal, source) in sources.iter().enumerate() {
                #[cfg(test)]
                super::borrow_return_origins::work::visit_forwarded(None);
                rows.entry(source.call())
                    .and_modify(|first| first.1 = true)
                    .or_insert((ordinal, false));
            }
            rows
        });
        let &(ordinal, duplicate) = rows.get(&call)?;
        if unique && duplicate {
            return None;
        }
        sources.get(ordinal)
    }
}

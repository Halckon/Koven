//! Share the published origin selected by ordinary return admission and lowering.
use super::{HashMap, RefineDropIndex, UnitExpressionId, UnitLoanTarget};
use lang_frontend::ownership_checking::BorrowReturnOriginFact;

pub(super) type Rows = HashMap<UnitExpressionId, usize>;
type Fact = BorrowReturnOriginFact<UnitExpressionId, UnitLoanTarget>;

impl super::super::RefineInputs<'_> {
    pub(in crate::ssa::refine) fn borrow_return_origin(
        &self,
        control: UnitExpressionId,
        value: UnitExpressionId,
    ) -> Option<&Fact> {
        let facts = self.owned.borrow_return_origins();
        if facts.is_empty() {
            return None;
        }
        match self.drop_index {
            Some(index) => index.borrow_return_origin(facts, control, value),
            None => facts
                .iter()
                .find(|fact| fact.expression() == control || fact.expression() == value),
        }
    }
}

impl RefineDropIndex {
    fn borrow_return_origin<'a>(
        &self,
        facts: &'a [Fact],
        control: UnitExpressionId,
        value: UnitExpressionId,
    ) -> Option<&'a Fact> {
        #[cfg(test)]
        work::visit(false);
        let rows = self.borrow_return_origins.get_or_init(|| {
            let mut rows = Rows::new();
            for (ordinal, fact) in facts.iter().enumerate() {
                #[cfg(test)]
                work::visit(true);
                rows.entry(fact.expression()).or_insert(ordinal);
            }
            rows
        });
        // The original OR query chooses the earliest published row, not the
        // control key in preference to the value key.
        let earliest = [rows.get(&control), rows.get(&value)]
            .into_iter()
            .flatten()
            .min()?;
        facts.get(*earliest)
    }
}

#[cfg(test)]
pub(super) mod work;

//! Exact source-qualified contract rows for bounded temporary-call receipts.
use super::{HashMap, RefineDropIndex, UnitExpressionId};
use lang_frontend::ownership_checking::{UnitCallArgumentOwnershipContract, UnitValueDeliveryFact};

pub(super) type Rows = HashMap<UnitExpressionId, Vec<usize>>;

impl RefineDropIndex {
    pub(in crate::ssa::refine) fn argument_contract_rows(
        &self,
        call: UnitExpressionId,
        facts: &[UnitCallArgumentOwnershipContract],
    ) -> &[usize] {
        if facts.is_empty() {
            return &[];
        }
        self.argument_contracts
            .get_or_init(|| {
                let mut rows = Rows::new();
                for (ordinal, fact) in facts.iter().enumerate() {
                    #[cfg(test)]
                    super::super::temporary_receipt::drop_lookup_work::index_one_contract();
                    rows.entry(fact.call()).or_default().push(ordinal);
                }
                rows
            })
            .get(&call)
            .map_or(&[], Vec::as_slice)
    }

    /// Keep the original source-qualified caller and reject ambiguous deliveries
    /// at the consumer; build the index at most once per Unit.
    pub(in crate::ssa::refine) fn value_delivery_rows(
        &self,
        call: UnitExpressionId,
        facts: &[UnitValueDeliveryFact],
    ) -> &[usize] {
        if facts.is_empty() {
            return &[];
        }
        self.value_deliveries
            .get_or_init(|| {
                let mut rows = Rows::new();
                for (ordinal, fact) in facts.iter().enumerate() {
                    rows.entry(fact.call()).or_default().push(ordinal);
                }
                rows
            })
            .get(&call)
            .map_or(&[], Vec::as_slice)
    }
}

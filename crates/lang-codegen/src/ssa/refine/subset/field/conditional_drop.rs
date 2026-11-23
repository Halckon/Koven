//! Receiver drop facts use the same callable-scope preselection as ordinary drops.
use super::*;

impl Checker<'_, '_> {
    pub(super) fn conditional_drop_facts_supported(&self) -> bool {
        let facts = self.inputs.owned.conditional_receiver_drops();
        let selected = self.inputs.subset_drop_index.and_then(|index| {
            index.conditional_candidates(
                self.inputs.names,
                self.inputs.source_unit,
                self.inputs.scope_span()?,
                facts,
            )
        });
        let supported =
            |fact: &lang_frontend::ownership_checking::UnitConditionalReceiverDropFact| {
                #[cfg(test)]
                crate::ssa::refine::receiver_receipt::work_count::visit(|c| {
                    c.subset_conditional_drop_rows += 1
                });
                !self.fact_in_function(fact.value_origin())
                    || self.inside_lambda(fact.value_origin())
                    || (!match fact.point() {
                        UnitDropPoint::AfterExpression(expression)
                        | UnitDropPoint::AfterBinaryOperands(expression) => {
                            self.branch_form.contains(&expression)
                        }
                        _ => false,
                    } && self.inputs.receiver.is_some_and(|receiver| {
                        receiver.owner == fact.owner()
                            && receiver.mode == ParameterMode::Value
                            && receiver.ty == self.c(fact.receiver_type())
                    }))
            };
        if let Some(ordinals) = selected {
            ordinals
                .into_iter()
                .all(|ordinal| supported(&facts[ordinal]))
        } else {
            facts.iter().all(supported)
        }
    }
}

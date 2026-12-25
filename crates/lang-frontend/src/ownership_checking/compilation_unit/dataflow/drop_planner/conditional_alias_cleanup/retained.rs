//! Retained-root variant: observe only real row deltas and preserve both roots.
use super::*;

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct RetainedReceipt {
    pub(in crate::ownership_checking::compilation_unit) witness: Witness,
    pub(in crate::ownership_checking::compilation_unit) skipped_holders: [UnitDropFact; 2],
    pub(in crate::ownership_checking::compilation_unit) view_end: UnitLoanFact,
    pub(in crate::ownership_checking::compilation_unit) scalar_end: UnitLoanFact,
    pub(in crate::ownership_checking::compilation_unit) first: Option<
        crate::ownership_checking::compilation_unit::dataflow::conditional_alias::FirstWitness,
    >,
    pub(in crate::ownership_checking::compilation_unit) flat_chosen: UnitDropFact,
    pub(in crate::ownership_checking::compilation_unit) origins: [crate::source::Span; 2],
}

impl Current<'_> {
    pub(super) fn observe_retained_entry(
        &mut self,
        branch: usize,
        point: UnitDropPoint,
        rows: &[PlannerDropFact],
    ) {
        let Some(pair) = self.preformed.as_ref() else {
            self.invalid = true;
            return;
        };
        let [holder] = rows else {
            self.invalid = true;
            return;
        };
        let owner = &pair.holders[1 - branch];
        let fact = holder.into_unit(self.witness.site.split.source_unit());
        self.invalid |= fact.point() != point
            || fact.target() != UnitDropTarget::Named(owner.symbol)
            || fact.value_origin() != owner.origin
            || self.retained_skips[branch].replace(fact).is_some();
    }
    pub(super) fn finish_retained_arm(&mut self, index: usize, rows: &[PlannerDropFact]) {
        self.invalid |= self
            .preformed
            .as_ref()
            .is_none_or(|pair| !pair.consumed[index])
            || self.retained_skips[index].is_none()
            || !rows.is_empty()
            || std::mem::replace(&mut self.retained_arms[index], true);
    }
    pub(super) fn retained_receipt(
        self,
        flat_chosen: UnitDropFact,
        state: &ValueState,
    ) -> Option<RetainedReceipt> {
        let pair = self.preformed?;
        let site = &self.witness.site;
        let [Some(left), Some(right)] = self.retained_skips else {
            return None;
        };
        if self.invalid
            || self.retained_arms != [true; 2]
            || pair.consumed != [true; 2]
            || !site.arms.iter().zip(pair.origins).all(|(arm, origin)| {
                state
                    .position(arm.source)
                    .is_some_and(|index| state.values[index].origin == origin)
            })
        {
            return None;
        }
        Some(RetainedReceipt {
            witness: self.witness.clone(),
            skipped_holders: [left, right],
            view_end: self.view_end?,
            scalar_end: self.witness.retained_scalar.clone()?,
            first: self.witness.retained_first.clone(),
            flat_chosen,
            origins: pair.origins,
        })
    }
}

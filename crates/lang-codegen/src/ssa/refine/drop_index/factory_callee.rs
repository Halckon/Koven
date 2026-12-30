//! Unit-local index of temporary cleanup rows by owner.
use super::{HashMap, RefineDropIndex, UnitExpressionId};
use lang_frontend::ownership_checking::{UnitDropFact, UnitDropTarget};

pub(super) type Rows = HashMap<UnitExpressionId, Vec<usize>>;

impl RefineDropIndex {
    pub(in crate::ssa::refine) fn factory_temporary_rows(
        &self,
        owner: UnitExpressionId,
        facts: &[UnitDropFact],
    ) -> &[usize] {
        self.factory_temporary_drops
            .get_or_init(|| {
                let mut rows = Rows::new();
                for (ordinal, fact) in facts.iter().enumerate() {
                    if let UnitDropTarget::Temporary(owner) = fact.target() {
                        rows.entry(owner).or_default().push(ordinal);
                    }
                }
                rows
            })
            .get(&owner)
            .map_or(&[], Vec::as_slice)
    }

    /// A closed display call owns exactly this one ordinary parent cleanup.
    /// Reuse the Unit-local target and emission indexes; conflicting duplicate
    /// retirements or another row at this point cannot authorize the new route.
    pub(in crate::ssa) fn exact_display_parent_drop(
        &self,
        facts: &[UnitDropFact],
        parent: UnitExpressionId,
        call: UnitExpressionId,
        origin: lang_frontend::source::Span,
    ) -> bool {
        use lang_frontend::ownership_checking::UnitDropPoint;
        let point = UnitDropPoint::CallReturn(call);
        let [ordinal] = self.factory_temporary_rows(parent, facts) else {
            return false;
        };
        parent.source_unit() == call.source_unit()
            && self.emission_rows(point, facts) == [*ordinal]
            && facts.get(*ordinal).is_some_and(|row| {
                row.target() == UnitDropTarget::Temporary(parent)
                    && row.point() == point
                    && row.value_origin() == origin
                    && !row.is_conditional_temporary()
            })
    }
}

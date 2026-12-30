//! Validate actual prepared products, retaining exact construction identity.
use super::*;
use std::collections::BTreeMap;

pub(super) fn validated(
    typed: &CompilationUnitTypes,
    prepared: BTreeMap<UnitExpressionId, PreparedPartialResource>,
    #[cfg(any(test, feature = "e2-two-source-test-support"))]
    plans: &[UnitConstructionOwnershipPlan],
) -> BTreeMap<UnitExpressionId, PreparedPartialResource> {
    // Several source-local candidates must not cause repeated Unit-wide
    // scans before the checked view refuses a nonexclusive guarded receipt.
    // Only the third lane uses this index; old receipt predicates stay intact.
    let indexed_third = prepared.values().any(|row| {
        row.guarded_complementary()
            .is_some_and(|guard| guard.third_sibling().is_some())
    });
    let construction_index = indexed_third
        .then(|| {
            let mut rows = BTreeMap::new();
            for descriptor in typed.constructions() {
                if rows.insert(descriptor.expression(), descriptor).is_some() {
                    return None;
                }
            }
            Some(rows)
        })
        .flatten();
    #[cfg(any(test, feature = "e2-two-source-test-support"))]
    let factory_index = (super::super::prepared_partial_resource::factory::private_pair()
        .is_some()
        && prepared.len() == 1
        && prepared
            .values()
            .any(PreparedPartialResource::has_unconsumed_factory))
    .then(|| super::super::prepared_partial_resource::factory::FactoryPlans::new(plans));
    prepared
        .into_iter()
        .filter(|(control, row)| {
            #[cfg(any(test, feature = "e2-two-source-test-support"))]
            if row.has_unconsumed_factory()
                && (!row.private_scope_matches()
                    || factory_index
                        .as_ref()
                        .is_none_or(|plans| row.checked_pending_factory(typed, plans).is_none()))
            {
                return false;
            }
            if row
                .guarded_complementary()
                .is_some_and(|guard| guard.third_sibling().is_some())
            {
                construction_index.as_ref().is_some_and(|rows| {
                    row.validates_with_constructions(*control, typed, |id| rows.get(&id).copied())
                })
            } else {
                row.validates(*control, typed)
            }
        })
        .collect()
}

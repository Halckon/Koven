//! Lazy exact indices for the ordinary thin owned relay, not general provenance.
use super::*;
use crate::{
    name_resolution::DeclarationId,
    parser::{FunctionBody, FunctionForm, Item},
};

pub(super) type RelayRoots = BTreeMap<UnitExpressionId, Option<DeclarationId>>;
pub(super) type RelayDeliveries = BTreeMap<(UnitExpressionId, UnitExpressionId), Option<usize>>;

impl Checker<'_> {
    pub(super) fn thin_relay_expression_owner(
        &self,
        call: UnitExpressionId,
    ) -> Option<DeclarationId> {
        let roots = self.unit_relay_roots.unwrap_or(&self.relay_roots);
        roots
            .get_or_init(|| {
                let mut result = RelayRoots::new();
                for row in self.names.index().declarations() {
                    let source = row.source_unit();
                    let parsed = if source == self.source_unit {
                        Some(self.parsed)
                    } else {
                        self.parsed_sources.and_then(|parsed| {
                            let unit = self.names.index().source_units().get(source.index())?;
                            parsed.get(&unit.source_id()).copied()
                        })
                    };
                    let Some(node) =
                        parsed.and_then(|file| file.ast().items().get(row.root()).ok())
                    else {
                        continue;
                    };
                    let Item::Function {
                        form:
                            FunctionForm::Explicit {
                                body: FunctionBody::Expression { expression, .. },
                                ..
                            },
                        ..
                    } = node.payload()
                    else {
                        continue;
                    };
                    result
                        .entry(UnitExpressionId::new(source, *expression))
                        .and_modify(|prior| *prior = None)
                        .or_insert(Some(row.id()));
                }
                result
            })
            .get(&call)
            .copied()
            .flatten()
    }

    pub(super) fn thin_relay_delivery(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
    ) -> Option<&UnitValueDeliveryFact> {
        // Drop planning sees the finalized rows, after all traversal rollbacks.
        // Earlier sources cannot have this source-qualified call or argument.
        let rows = &self.value_deliveries[self.source_delivery_base..];
        let index = self.relay_deliveries.get_or_init(|| {
            let mut result = RelayDeliveries::new();
            let roots = self.unit_relay_roots.unwrap_or(&self.relay_roots).get();
            for (ordinal, fact) in rows.iter().enumerate() {
                if !roots.is_some_and(|roots| roots.contains_key(&fact.call())) {
                    continue;
                }
                result
                    .entry((fact.call(), fact.argument()))
                    .and_modify(|prior| *prior = None)
                    .or_insert(Some(ordinal));
            }
            result
        });
        rows.get(index.get(&(call, argument)).copied().flatten()?)
    }
}

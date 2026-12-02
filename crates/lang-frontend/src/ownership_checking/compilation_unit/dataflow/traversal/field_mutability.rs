//! Shared source-qualified field declaration mutability.
use super::*;

/// Collect declaration-owned permissions once; callers may project fields from any source.
pub(in crate::ownership_checking::compilation_unit::dataflow) fn collect_field_mutability(
    inputs: &[super::super::SourceUnitInput<'_>],
    names: &super::super::CompilationUnitNames,
) -> Result<
    std::collections::BTreeMap<super::super::UnitSymbolId, super::super::VariableKind>,
    OwnershipCheckingError,
> {
    let mut fields = std::collections::BTreeMap::new();
    for source in names.source_units() {
        let parsed = inputs
            .iter()
            .find(|input| input.source_id() == source.resolution().source_id())
            .ok_or(OwnershipCheckingError::InvalidUnitSource {
                source_unit: source.source_unit().index(),
            })?
            .parsed();
        let symbols: std::collections::BTreeMap<_, _> = source
            .resolution()
            .symbols()
            .iter()
            .map(|symbol| (super::super::span_key(symbol.span()), symbol.id()))
            .collect();
        // The AST arena includes nested/modified classifiers; each declaration is visited once.
        for (_, item) in parsed.ast().items().iter() {
            let Item::Classifier(classifier) = item.payload() else {
                continue;
            };
            if let Some(constructor) = &classifier.primary_constructor {
                for field in &constructor.fields {
                    if let super::super::NameMarker::Present(span) = field.name
                        && let Some(&symbol) = symbols.get(&super::super::span_key(span))
                    {
                        fields.insert(
                            super::super::UnitSymbolId::new(source.source_unit(), symbol),
                            field.kind,
                        );
                    }
                }
            }
        }
    }
    Ok(fields)
}

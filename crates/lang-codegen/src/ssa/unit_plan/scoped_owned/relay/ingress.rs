//! Source-qualified incoming calls and resolved references for exact relay nomination.
use super::*;
use lang_frontend::name_resolution::UnitReferenceTarget;

/// Missing keys are absent. Duplicate typed descriptors are ambiguous even
/// when they report identical expression IDs or declarations.
enum Multiplicity<T> {
    Unique(T),
    Ambiguous,
}

type Location = (SourceUnitId, Span);

#[derive(Clone, Copy)]
struct DirectName {
    expression: UnitExpressionId,
    location: Location,
}

struct CallSite {
    expression: UnitExpressionId,
    name: Option<DirectName>,
}

#[derive(Default)]
pub(in crate::ssa::unit_plan::scoped_owned) struct IngressIndex {
    calls: HashMap<DeclarationId, Multiplicity<CallSite>>,
    declarations: HashMap<DeclarationId, Multiplicity<Location>>,
    symbols: HashMap<UnitSymbolId, Multiplicity<Location>>,
}

impl IngressIndex {
    pub(super) fn build(
        typed: &CompilationUnitTypes,
        names: &ValidatedCompilationUnitNames,
        sources: &[&ParsedFile],
    ) -> Self {
        let mut index = Self::default();
        let mut direct_selections = HashMap::new();
        for call in typed.calls() {
            let expression = call.expression();
            let name = direct_name(sources, expression);
            let declaration = match call.target() {
                UnitCallTarget::Declaration(declaration) => Some(declaration),
                _ => None,
            };
            if let Some(target) = declaration {
                // Include all typed calls, not just reached or selectable ones.
                insert_unique(&mut index.calls, target, CallSite { expression, name });
            }
            if let Some(name) = name {
                insert_unique(&mut direct_selections, name.location, declaration);
            }
        }
        for reference in names.names().references() {
            let location = (reference.source_unit(), reference.span());
            match reference.target() {
                UnitReferenceTarget::Declaration(target) => {
                    record_location(&mut index.declarations, *target, location);
                }
                UnitReferenceTarget::OverloadSet(candidates) => {
                    // Other members are discharged only by one typed direct
                    // selection at this exact name, which must be in the set.
                    // A first-class reference, recovery or duplicate selection
                    // cannot discharge any member.
                    if let Some(Multiplicity::Unique(Some(target))) =
                        direct_selections.get(&location)
                        && candidates.contains(target)
                    {
                        record_location(&mut index.declarations, *target, location);
                    } else {
                        for &target in candidates {
                            record_location(&mut index.declarations, target, location);
                        }
                    }
                }
                UnitReferenceTarget::Symbol(symbol) => {
                    record_location(&mut index.symbols, *symbol, location);
                }
                UnitReferenceTarget::Symbols(symbols) => {
                    for &symbol in symbols {
                        record_location(&mut index.symbols, symbol, location);
                    }
                }
                _ => {}
            }
        }
        index
    }

    pub(super) fn unique_direct_name(
        &self,
        names: &ValidatedCompilationUnitNames,
        callee: DeclarationId,
        expected: UnitExpressionId,
    ) -> Option<UnitExpressionId> {
        let Multiplicity::Unique(call) = self.calls.get(&callee)? else {
            return None;
        };
        if call.expression != expected {
            return None;
        }
        let name = call.name?;
        let symbol = names.names().declaration_symbol(callee)?;
        let mut found_reference = false;
        for aliases in [self.declarations.get(&callee), self.symbols.get(&symbol)]
            .into_iter()
            .flatten()
        {
            match aliases {
                Multiplicity::Unique(location) if *location == name.location => {
                    found_reference = true
                }
                _ => return None,
            }
        }
        found_reference.then_some(name.expression)
    }
}

fn direct_name(sources: &[&ParsedFile], call: UnitExpressionId) -> Option<DirectName> {
    let ast = sources.get(call.source_unit().index())?.ast();
    let Expression::Call { callee, .. } = ast.expressions().get(call.expression()).ok()?.payload()
    else {
        return None;
    };
    let node = ast.expressions().get(*callee).ok()?;
    matches!(node.payload(), Expression::Name).then_some(DirectName {
        expression: UnitExpressionId::new(call.source_unit(), *callee),
        location: (call.source_unit(), node.span()),
    })
}

fn insert_unique<K: Eq + std::hash::Hash, V>(
    table: &mut HashMap<K, Multiplicity<V>>,
    key: K,
    value: V,
) {
    table
        .entry(key)
        .and_modify(|entry| *entry = Multiplicity::Ambiguous)
        .or_insert(Multiplicity::Unique(value));
}

fn record_location<K: Eq + std::hash::Hash>(
    table: &mut HashMap<K, Multiplicity<Location>>,
    key: K,
    location: Location,
) {
    table
        .entry(key)
        .and_modify(|entry| {
            // Multiple resolved reference facts for the same source position
            // still denote one use, matching the original source predicate.
            if !matches!(entry, Multiplicity::Unique(previous) if *previous == location) {
                *entry = Multiplicity::Ambiguous;
            }
        })
        .or_insert(Multiplicity::Unique(location));
}

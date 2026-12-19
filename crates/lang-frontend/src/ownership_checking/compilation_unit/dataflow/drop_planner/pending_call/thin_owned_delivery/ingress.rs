//! A single checked direct predecessor cannot stand in for an escaped declaration.
use super::*;
use crate::{
    name_resolution::{CompilationUnitNames, SourceUnitId, UnitReferenceTarget},
    ownership_checking::{UnitPointerCallableReturnOrigin, callable_provenance::UnitCallableFacts},
    parser::ParsedFile,
    source::SourceId,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};

type DirectName = (SourceUnitId, usize, usize);

// A complete ordinary analysis has authenticated names for ordinary references.
// The only allowed direct use is the syntactic Name callee of its own typed call;
// an unaccounted reference or callable origin is not justified by the direct one.
pub(in crate::ownership_checking::compilation_unit) fn retain_direct_only_relays(
    receipts: &mut Vec<UnitThinOwnedDelivery>,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &HashMap<SourceId, &ParsedFile>,
    provenance: &UnitCallableFacts,
) {
    let relays = receipts
        .iter()
        .filter_map(|row| row.relay.map(|relay| relay.declaration))
        .collect::<BTreeSet<_>>();
    if relays.is_empty() {
        return;
    }
    let symbols = relays
        .iter()
        .filter_map(|&relay| Some((names.declaration_symbol(relay)?, relay)))
        .collect::<BTreeMap<_, _>>();
    let mut direct = BTreeMap::<DirectName, Option<DeclarationId>>::new();
    let mut direct_origins = BTreeMap::<UnitExpressionId, Option<DeclarationId>>::new();
    let mut excluded = BTreeSet::new();
    for call in typed.calls() {
        let UnitCallTarget::Declaration(target) = call.target() else {
            continue;
        };
        let source = call.expression().source_unit();
        let callee = names
            .index()
            .source_units()
            .get(source.index())
            .and_then(|unit| parsed.get(&unit.source_id()))
            .and_then(|file| {
                let expressions = file.ast().expressions();
                let Expression::Call { callee, .. } = expressions
                    .get(call.expression().expression())
                    .ok()?
                    .payload()
                else {
                    return None;
                };
                let node = expressions.get(*callee).ok()?;
                matches!(node.payload(), Expression::Name).then_some((*callee, node.span()))
            });
        let Some((expr, span)) = callee else {
            if relays.contains(&target) {
                excluded.insert(target);
            }
            continue;
        };
        direct
            .entry((source, span.start(), span.end()))
            .and_modify(|row| *row = None)
            .or_insert(Some(target));
        direct_origins
            .entry(UnitExpressionId::new(source, expr))
            .and_modify(|row| *row = None)
            .or_insert(Some(target));
    }

    for reference in names.references() {
        let span = reference.span();
        let direct_target = direct
            .get(&(reference.source_unit(), span.start(), span.end()))
            .copied()
            .flatten();
        let mut suspect = |candidate| {
            if relays.contains(&candidate) && direct_target != Some(candidate) {
                excluded.insert(candidate);
            }
        };
        match reference.target() {
            UnitReferenceTarget::Declaration(candidate) => suspect(*candidate),
            UnitReferenceTarget::OverloadSet(candidates) => {
                // A uniquely typed direct call discharges its whole candidate set,
                // even when the actual call selected a different declaration.
                if direct_target.is_none_or(|selected| !candidates.contains(&selected)) {
                    for &candidate in candidates {
                        suspect(candidate);
                    }
                }
            }
            UnitReferenceTarget::Symbol(symbol) => {
                if let Some(&candidate) = symbols.get(symbol) {
                    suspect(candidate);
                }
            }
            UnitReferenceTarget::Symbols(observed) => {
                for symbol in observed {
                    if let Some(&candidate) = symbols.get(symbol) {
                        suspect(candidate);
                    }
                }
            }
            _ => {}
        }
    }
    for fact in &provenance.origins {
        if let UnitCallableOrigin::KnownFunction(UnitCallableTarget::Declaration(candidate)) =
            fact.origin()
            && relays.contains(&candidate)
            && direct_origins.get(&fact.expression()).copied().flatten() != Some(candidate)
        {
            excluded.insert(candidate);
        }
    }
    for summary in &provenance.returns {
        if let UnitPointerCallableReturnOrigin::KnownFunction(UnitCallableTarget::Declaration(
            candidate,
        )) = summary.origin()
            && relays.contains(&candidate)
        {
            excluded.insert(candidate);
        }
    }
    receipts.retain(|row| {
        row.relay
            .is_none_or(|relay| !excluded.contains(&relay.declaration))
    });
}

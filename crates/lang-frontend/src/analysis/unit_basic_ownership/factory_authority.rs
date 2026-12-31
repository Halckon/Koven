//! The CF-X03 factory role uses the existing explicit host source grants,
//! not a caller-supplied "standard" label. These grants are intentionally
//! trusted embedding-host API authority, not a defense against an embedding
//! host that independently grants standard primitives to arbitrary sources.
use super::*;
use std::collections::HashSet;

pub(super) fn checked_pair(
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    pair: [SourceId; 2],
    standard: &[SourceId],
) -> Option<[SourceId; 2]> {
    if pair[0] == pair[1] || inputs.len() != 2 + standard.len() {
        return None;
    }
    let expected = pair
        .into_iter()
        .chain(standard.iter().copied())
        .collect::<HashSet<_>>();
    let actual = inputs
        .iter()
        .map(|input| input.source_id())
        .collect::<HashSet<_>>();
    let index = names.names().index();
    if expected.len() != inputs.len()
        || expected != actual
        || index.source_units().len() != inputs.len()
        || inputs.iter().any(|input| input.root_identity().is_none())
        || index
            .source_units()
            .iter()
            .any(|unit| unit.project_name().is_some())
    {
        return None;
    }

    // Independent exact authority roster, including name-side canonical
    // builtins. Neither the caller nor an extra input can be relabeled as
    // standard merely by supplying its ID in the request.
    let mut granted = environment
        .registered_standard_source_grants()
        .collect::<HashSet<_>>();
    let builtins = names.names();
    for declaration in [
        builtins.builtin_result_declaration(),
        builtins.builtin_display_declaration(),
        builtins.builtin_pair_declaration(),
    ]
    .into_iter()
    .flatten()
    {
        let row = index.declarations().get(declaration.index())?;
        if row.id() != declaration {
            return None;
        }
        granted.insert(row.name_span().source_id());
    }
    let provided = standard.iter().copied().collect::<HashSet<_>>();
    if granted != provided || pair.iter().any(|id| granted.contains(id)) {
        return None;
    }
    Some(pair)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        analysis::{UnitSourceDescriptor, analyze_unit_names, append_builtin_display},
        type_checking::standard_environments,
    };
    use std::collections::BTreeSet;

    #[test]
    fn project_factory_pair_requires_exact_explicit_standard_grants() {
        let mut sources = SourceMap::new();
        let caller = sources
            .add_source("src/Main.ko", "fun main(): Unit {}")
            .unwrap();
        let sibling = sources
            .add_source("src/Sink.ko", "fun sink(): Unit {}")
            .unwrap();
        let extra = sources
            .add_source("src/Extra.ko", "fun extra(): Unit {}")
            .unwrap();
        let pair = [caller, sibling];
        let (mut name, mut environment) = standard_environments();
        let mut descriptors = vec![
            UnitSourceDescriptor::new("src", "Main.ko", caller),
            UnitSourceDescriptor::new("src", "Sink.ko", sibling),
            UnitSourceDescriptor::new("src", "Extra.ko", extra),
        ];
        append_builtin_display(&mut sources, &mut descriptors, &mut name, "std").unwrap();
        let display = descriptors[3].source_id();
        let stale = sources
            .add_source("not-input.ko", "fun unrelated(): Unit {}")
            .unwrap();
        let snapshot = analyze_unit_names(sources, descriptors, name).unwrap();
        let names = snapshot.validated_names().unwrap();
        let inputs = snapshot.inputs();
        assert_eq!(
            checked_pair(&inputs, names, &environment, pair, &[extra, display]),
            None,
            "a raw third user ID cannot masquerade as registered standard"
        );
        assert_eq!(
            checked_pair(&inputs, names, &environment, pair, &[display]),
            None,
            "the caller cannot omit an actual user input"
        );
        environment
            .authorize_text_source(snapshot.sources(), extra)
            .unwrap();
        assert_eq!(
            checked_pair(&inputs, names, &environment, pair, &[extra, display]),
            Some(pair),
            "existing explicit host grant and validated name builtin are independent exact sources"
        );
        assert_eq!(
            checked_pair(&inputs, names, &environment, pair, &[extra, extra]),
            None
        );
        let mut foreign = SourceMap::new();
        foreign
            .add_source("src/Main.ko", "fun main(): Unit {}")
            .unwrap();
        foreign
            .add_source("src/Sink.ko", "fun sink(): Unit {}")
            .unwrap();
        let other = foreign
            .add_source("src/Extra.ko", "fun extra(): Unit {}")
            .unwrap();
        assert_eq!(format!("{extra:?}"), format!("{other:?}"));
        assert_ne!(extra, other);
        assert_eq!(
            checked_pair(&inputs, names, &environment, pair, &[other, display]),
            None
        );
        let mut wrong_pair_grant = environment.clone();
        wrong_pair_grant
            .authorize_text_source(snapshot.sources(), caller)
            .unwrap();
        assert_eq!(
            checked_pair(&inputs, names, &wrong_pair_grant, pair, &[extra, display]),
            None
        );
        environment
            .authorize_text_source(snapshot.sources(), stale)
            .unwrap();
        assert_eq!(
            checked_pair(&inputs, names, &environment, pair, &[extra, display]),
            None,
            "no authority for a source absent from the actual input roster"
        );
    }

    #[test]
    fn granted_dependency_cannot_supply_project_factory_pair() {
        let mut sources = SourceMap::new();
        let caller = sources
            .add_source("src/Main.ko", "fun main(): Unit {}")
            .unwrap();
        let sibling = sources
            .add_source("src/Sink.ko", "fun sink(): Unit {}")
            .unwrap();
        let extra = sources
            .add_source(
                "dep/dependency/Extra.ko",
                "package dependency\nfun extra(): Unit {}",
            )
            .unwrap();
        let (name, mut environment) = standard_environments();
        environment.authorize_text_source(&sources, extra).unwrap();
        let descriptors = vec![
            UnitSourceDescriptor::new("src", "Main.ko", caller)
                .with_project("root", &BTreeSet::from(["dep".to_owned()])),
            UnitSourceDescriptor::new("src", "Sink.ko", sibling)
                .with_project("root", &BTreeSet::from(["dep".to_owned()])),
            UnitSourceDescriptor::new("dep", "dependency/Extra.ko", extra)
                .with_project("dep", &BTreeSet::new()),
        ];
        let snapshot = analyze_unit_names(sources, descriptors, name).unwrap();
        // Distinct authored packages are required by the actual Project name
        // gate (L0173); reach the authority gate, not a malformed fixture.
        assert!(
            snapshot.names().diagnostics().is_empty(),
            "{:?}",
            snapshot.names().diagnostics()
        );
        let names = snapshot.validated_names().unwrap();
        let dependency = names
            .names()
            .index()
            .source_units()
            .iter()
            .find(|unit| unit.source_id() == extra)
            .expect("actual granted dependency source");
        assert_eq!(dependency.project_name(), Some("dep"));
        assert_eq!(
            checked_pair(
                &snapshot.inputs(),
                names,
                &environment,
                [caller, sibling],
                &[extra]
            ),
            None
        );
    }
}

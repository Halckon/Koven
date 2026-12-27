//! SPEC-1450：源码、声明位置和判定相同，仍不能混用不同分析轮次的符号或所有权事实。
use super::*;
use crate::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    name_resolution::resolve_compilation_unit_names,
    type_checking::{check_compilation_unit_types, standard_environments},
};

const CLEAN: &str = "class Handle(val id: Int) { deinit() {} }
fun take(own h: Handle): Unit {}
fun run(): Unit { val h = Handle(1); take(h) }";

const REJECTED: &str = "class Handle(val id: Int) { deinit() {} }
fun take(own h: Handle): Unit {}
fun run(): Unit { val h = Handle(1); take(h); take(h) }";

#[test]
fn repeated_name_resolution_with_the_same_index_cannot_reuse_types() {
    let (original, mixed) = compare(CLEAN, Changed::Names);
    assert!(
        original
            .iter()
            .all(|r| matches!(r.outcome, K02Outcome::AgreeAcceptedAndCleanup { .. }))
    );
    assert_failed(&original, &mixed);
}

#[test]
fn repeated_type_checking_with_the_same_names_cannot_reuse_ownership() {
    let (original, mixed) = compare(REJECTED, Changed::Types);
    assert_eq!(
        original[0].outcome,
        K02Outcome::AgreeAcceptedWithoutUnitDrops
    );
    assert_eq!(
        original[1].outcome,
        K02Outcome::AgreeDiagnostics { rejected_count: 1 }
    );
    assert_failed(&original, &mixed);
}

#[test]
fn identical_bytes_from_a_different_source_map_are_not_out_of_scope() {
    let (original, mixed) = compare(CLEAN, Changed::Sources);
    assert_failed(&original, &mixed);
}

fn assert_failed(original: &[K02ShadowFunction], mixed: &[K02ShadowFunction]) {
    assert_eq!(original.len(), 2);
    assert_eq!(mixed.len(), original.len());
    for (before, after) in original.iter().zip(mixed) {
        assert_eq!(after.source, before.source);
        assert_eq!(
            (&after.name, after.start, after.end),
            (&before.name, before.start, before.end)
        );
        assert!(
            matches!(after.outcome, K02Outcome::KernelFailed { .. }),
            "{after:?}"
        );
    }
}

enum Changed {
    Sources,
    Names,
    Types,
}

fn compare(text: &str, changed: Changed) -> (Vec<K02ShadowFunction>, Vec<K02ShadowFunction>) {
    let mut sources = SourceMap::new();
    let user = sources.add_source("probe.ko", text).unwrap();
    let (names, types) = standard_environments();
    let snapshot = analyze_unit_names(
        sources,
        vec![UnitSourceDescriptor::memory_document(user)],
        names,
    )
    .unwrap();
    let sources = snapshot.sources();
    let inputs = snapshot.inputs();
    let names = snapshot.validated_names().unwrap();
    let check = || check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
    let (typed, owned) = analyze_basic_unit_ownership(sources, &inputs, names, &types, check())
        .unwrap()
        .into_result()
        .unwrap();
    let names = names.names();
    let typed = typed.types();
    let run = |names: &CompilationUnitNames,
               typed: &CompilationUnitTypes,
               owned: &CompilationUnitOwnership| {
        k02_shadow_compare(sources, &inputs, names, typed, &[user], owned)
    };
    let original = run(names, typed, &owned);
    assert_eq!(
        run(&names.clone(), &typed.clone(), &owned.clone()),
        original
    );
    let mixed = match changed {
        Changed::Sources => {
            let mut other = SourceMap::new();
            let foreign = other.add_source("probe.ko", text).unwrap();
            assert_ne!(foreign, user);
            k02_shadow_compare(&other, &inputs, names, typed, &[user], &owned)
        }
        Changed::Names => {
            let fresh = resolve_compilation_unit_names(
                sources,
                &inputs,
                names.index(),
                snapshot.environment(),
            )
            .unwrap();
            assert_eq!(fresh.index(), names.index());
            assert!(!typed.signatures().is_compatible_with_names(&fresh));
            run(&fresh, typed, &owned)
        }
        Changed::Types => {
            let fresh = check();
            assert!(fresh.signatures().is_compatible_with_names(names));
            assert!(!owned.matches_raw_types(&fresh));
            run(names, &fresh, &owned)
        }
    };
    (original, mixed)
}

#[test]
fn requested_source_requires_one_matching_parsed_file() {
    let mut sources = SourceMap::new();
    let dependencies = std::collections::BTreeSet::new();
    let files = ["a", "b"].map(|package| {
        let path = format!("{package}/probe.ko");
        let text = format!("package {package}\nclass Handle(val id: Int) {{ fun member(): Unit {{}} }}\nfun take(own h: Handle): Unit {{}}");
        let id = sources.add_source(&path, text).unwrap();
        UnitSourceDescriptor::new("src", path, id).with_project("app", &dependencies)
    });
    let user = files[0].source_id();
    let (names, types) = standard_environments();
    let snapshot = analyze_unit_names(sources, files.into(), names).unwrap();
    let sources = snapshot.sources();
    let inputs = snapshot.inputs();
    let names = snapshot.validated_names().unwrap();
    let typed = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
    let (typed, owned) = analyze_basic_unit_ownership(sources, &inputs, names, &types, typed)
        .unwrap()
        .into_result()
        .unwrap();
    let run = |inputs: &[SourceUnitInput<'_>]| {
        k02_shadow_compare(
            sources,
            inputs,
            names.names(),
            typed.types(),
            &[user],
            &owned,
        )
    };
    let normal = run(&inputs);
    assert_eq!(normal.len(), 1);
    assert!(matches!(
        normal[0].outcome,
        K02Outcome::AgreeAcceptedAndCleanup { .. }
    ));
    let parsed = inputs[0].parsed();
    let wrong_file = SourceUnitInput::new("src", "a/probe.ko", user, inputs[1].parsed())
        .with_project("app", &dependencies);
    let wrong_root = SourceUnitInput::new("other", "a/probe.ko", user, parsed)
        .with_project("app", &dependencies);
    let wrong_path =
        SourceUnitInput::new("src", "b/probe.ko", user, parsed).with_project("app", &dependencies);
    let wrong_project = inputs[0].with_project("other", &dependencies);
    let memory = SourceUnitInput::memory_document(user, parsed);
    let results = [
        run(&inputs[1..]),
        run(&[inputs[0], inputs[0], inputs[1]]),
        run(&[wrong_file, inputs[1]]),
        run(&[wrong_root, inputs[1]]),
        run(&[wrong_path, inputs[1]]),
        run(&[wrong_project, inputs[1]]),
        run(&[memory, inputs[1]]),
    ];
    let name = names
        .names()
        .index()
        .declarations()
        .iter()
        .find(|d| d.name() == "take" && d.name_span().source_id() == user)
        .unwrap()
        .name_span();
    for rows in results {
        let [row] = rows.as_slice() else {
            panic!("expected only the requested top-level function: {rows:?}")
        };
        assert_eq!(row.source, user);
        assert_eq!(row.name, "take");
        assert_eq!((row.start, row.end), (name.start(), name.end()));
        assert!(matches!(row.outcome, K02Outcome::KernelFailed { .. }));
    }
    let other = inputs[1].source_id();
    let rows = k02_shadow_compare(
        sources,
        &inputs[1..],
        names.names(),
        typed.types(),
        &[other, user],
        &owned,
    );
    assert_eq!(rows.len(), 2);
    assert_eq!([rows[0].source, rows[1].source], [other, user]);
    assert_eq!(rows[0].outcome, normal[0].outcome);
    assert!(matches!(rows[1].outcome, K02Outcome::KernelFailed { .. }));
}

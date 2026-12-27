//! 单块内同一符号可持有多个先后构造的值，覆盖或离域时每个未移出值都要核销一次。
use super::*;
use crate::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    type_checking::{check_compilation_unit_types, standard_environments},
};

fn probe(body: &str) -> (Projection, CompilationUnitOwnership) {
    let text = format!(
        "class Pure(val id: Int)\nfun take(own x: Pure): Unit {{}}\nfun probe(): Unit {{ {body} }}"
    );
    let mut sources = SourceMap::new();
    let user = sources.add_source("pure.ko", &text).unwrap();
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
    let typed = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
    let (typed, owned) = analyze_basic_unit_ownership(sources, &inputs, names, &types, typed)
        .unwrap()
        .into_result()
        .unwrap();
    let decl = snapshot
        .names()
        .index()
        .declarations()
        .iter()
        .find(|d| d.name() == "probe")
        .unwrap();
    let projection = project_function(
        &text,
        snapshot.parsed_files()[0].ast(),
        snapshot.names(),
        typed.types(),
        decl,
    )
    .unwrap();
    (projection, owned.validate().unwrap().into_ownership())
}

#[test]
fn count_overwritten_values_but_not_moves_or_empty_slots() {
    for (body, releases) in [
        ("var p = Pure(1); p = Pure(2); p = Pure(3)", 3),
        ("var p = Pure(1); take(p); p = Pure(2); p = Pure(3)", 2),
        ("var p = Pure(1); take(p); p = Pure(2); take(p)", 0),
        ("block { var p = Pure(1); p = Pure(2) }", 2),
    ] {
        let (projection, owned) = probe(body);
        let p = symbol_of(&projection, 0).unwrap();
        assert_eq!(
            owned
                .drops()
                .iter()
                .filter(|d| d.target() == UnitDropTarget::Named(p))
                .count(),
            releases,
            "{body}"
        );
        assert_eq!(
            compare_projection(Ok(projection), &[], &owned),
            K02Outcome::AgreeAcceptedAndCleanup {
                lexical_drops: 0,
                immediate_releases: releases
            },
            "{body}"
        );
    }
}

#[test]
fn missing_or_reassigned_overwrite_cannot_hide_behind_the_same_symbols() {
    let (projection, owned) =
        probe("var p = Pure(1); var q = Pure(2); p = Pure(3); q = Pure(4); p = Pure(5)");
    let p = symbol_of(&projection, 0).unwrap();
    let q = symbol_of(&projection, 1).unwrap();
    let mut plan = dag_flags(projection.single().unwrap()).unwrap();
    let mismatch = |kernel_immediate| K02Outcome::CleanupDiffers {
        kernel_lexical: vec![],
        frontend_lexical: vec![],
        kernel_immediate,
        frontend_immediate: vec![p, p, p, q, q],
    };
    plan.immediate.overwrites.remove(&(0, 2)).unwrap();
    assert_eq!(
        compare_cleanup(&projection, &plan, &owned),
        mismatch(vec![p, p, q, q])
    );
    // 补回一条 q 的释放，总数恢复为五，但 p 仍少一次。
    let wrong = plan.immediate.overwrites[&(0, 3)].clone();
    plan.immediate.overwrites.insert((0, 2), wrong);
    assert_eq!(
        compare_cleanup(&projection, &plan, &owned),
        mismatch(vec![p, p, q, q, q])
    );
}

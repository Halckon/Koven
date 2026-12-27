//! 单块内同一符号可持有多个先后构造的值，覆盖或离域时每个未移出值都要核销一次。
use super::*;
use crate::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    type_checking::{check_compilation_unit_types, standard_environments},
};

fn probe(body: &str) -> (Projection, CompilationUnitOwnership, Declarations) {
    probe_with("", body, |_| {})
}

fn probe_with(
    parameters: &str,
    body: &str,
    inspect: impl FnOnce(&Source<'_>),
) -> (Projection, CompilationUnitOwnership, Declarations) {
    let text = format!(
        "class Pure(val id: Int)\nvalue class Pair(val a: Pure, val b: Pure)\nvalue class Mix(val a: Pure, val b: Int)\nfun take(own x: Pure): Unit {{}}\nfun probe({parameters}): Unit {{ {body} }}"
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
    let src = Source {
        ast: snapshot.parsed_files()[0].ast(),
        names: snapshot.names(),
        typed: typed.types(),
        unit: decl.source_unit(),
    };
    inspect(&src);
    let sites = Declarations::new(&src);
    (
        projection,
        owned.validate().unwrap().into_ownership(),
        sites,
    )
}

#[test]
fn count_overwritten_values_but_not_moves_or_empty_slots() {
    for (body, releases) in [
        ("var p = Pure(1); p = Pure(2); p = Pure(3)", 3),
        ("var p = Pure(1); take(p); p = Pure(2); p = Pure(3)", 2),
        ("var p = Pure(1); take(p); p = Pure(2); take(p)", 0),
        ("block { var p = Pure(1); p = Pure(2) }", 2),
    ] {
        let (projection, owned, sites) = probe(body);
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
            compare_projection(Ok(projection), &[], &owned, &sites),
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
    let (projection, owned, sites) =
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
        compare_cleanup(&projection, &plan, &owned, &sites),
        mismatch(vec![p, p, q, q])
    );
    // 补回一条 q 的释放，总数恢复为五，但 p 仍少一次。
    let wrong = plan.immediate.overwrites[&(0, 3)].clone();
    plan.immediate.overwrites.insert((0, 2), wrong);
    assert_eq!(
        compare_cleanup(&projection, &plan, &owned, &sites),
        mismatch(vec![p, p, q, q, q])
    );
}

#[test]
fn missing_owner_mapping_cannot_erase_both_sides_of_a_cleanup() {
    for body in ["var p = Pure(1); p = Pure(2)", "val p = Pure(1); take(p)"] {
        let (mut projection, owned, sites) = probe(body);
        projection.symbols.clear();
        let outcome = compare_projection(Ok(projection), &[], &owned, &sites);
        assert!(
            matches!(outcome, K02Outcome::KernelFailed { .. }),
            "{outcome:?}"
        );
    }
}

#[test]
fn ambiguous_or_invalid_slot_mapping_is_not_a_cleanup_verdict() {
    let (mut projection, owned, sites) = probe("val p = Pure(1); val q = Pure(2)");
    let plan = dag_flags(projection.single().unwrap()).unwrap();
    let [(p, left), (q, right)] = projection.symbols[..] else {
        panic!("expected two tracked roots");
    };
    for bindings in [
        vec![(p, left), (q, right), (p, left)],
        vec![(p, left), (q, left)],
        vec![(p, left), (p, right)],
        vec![(p, left), (q, usize::MAX)],
    ] {
        projection.symbols = bindings;
        let outcome = compare_cleanup(&projection, &plan, &owned, &sites);
        assert!(
            matches!(outcome, K02Outcome::KernelFailed { .. }),
            "{outcome:?}"
        );
    }
}

#[test]
fn unnamed_borrow_proxy_has_no_cleanup_obligation() {
    let (mut projection, owned, sites) = probe("val p = Pure(1)");
    // 模拟 immutable_proxy 在入口插入一个不拥有值的匿名槽。
    let input = &mut projection.input;
    let mut proxy = input.locals[0].clone();
    proxy.root = Root::Shared;
    let mut init = input.blocks[input.entry].statements[0].clone();
    init.op = lang_frontend_kernel::input::Op::Init(input.locals.len());
    input.locals.push(proxy);
    input.blocks[input.entry].statements.insert(0, init);
    projection.tracked += 1;
    let mut plan = checked_flow_flags(input).unwrap();
    let entry = input.entry;
    let mut extra = plan.immediate.returns[&entry][0].clone();
    // 原释放仍完整。额外动作不能因引用匿名代理或越界槽而被静默略去。
    for owner in [input.locals.len() - 1, usize::MAX] {
        extra.owner = owner;
        plan.immediate
            .returns
            .get_mut(&entry)
            .unwrap()
            .push(extra.clone());
        let outcome = compare_cleanup(&projection, &plan, &owned, &sites);
        assert!(
            matches!(outcome, K02Outcome::KernelFailed { .. }),
            "{outcome:?}"
        );
        plan.immediate.returns.get_mut(&entry).unwrap().pop();
    }
    assert_eq!(
        compare_projection(Ok(projection), &[], &owned, &sites),
        K02Outcome::AgreeAcceptedAndCleanup {
            lexical_drops: 0,
            immediate_releases: 1,
        }
    );
}

#[test]
fn equal_release_counts_do_not_identify_the_declarations() {
    for (parameters, body) in [
        ("", "val p = Pure(1); val q = Pure(2)"),
        ("", "val a = Pure(1); val b = Pure(2); val p = a; val q = b"),
        ("own p: Pure, own q: Pure", ""),
        ("", "val (a, b) = Pair(Pure(1), Pure(2))"),
        ("", "val (b, a) = Pair(Pure(1), Pure(2))"),
        ("", "block { val x = Pure(1) }; block { val x = Pure(2) }"),
    ] {
        let (mut projection, owned, sites) = probe_with(parameters, body, |_| {});
        let plan = dag_flags(projection.single().unwrap()).unwrap();
        let outcome = compare_cleanup(&projection, &plan, &owned, &sites);
        assert_eq!(
            outcome,
            K02Outcome::AgreeAcceptedAndCleanup {
                immediate_releases: 2,
                lexical_drops: 0,
            },
            "{parameters} {body}"
        );
        let count = projection.symbols.len();
        let (_, pair) = projection.symbols.split_at_mut(count - 2);
        let [(p, left), (q, right)] = pair else {
            unreachable!()
        };
        assert_ne!(p, q);
        assert_ne!(left, right);
        assert_eq!(
            owned
                .drops()
                .iter()
                .filter(|d| matches!(d.target(), UnitDropTarget::Named(s) if s == *p || s == *q))
                .count(),
            2
        );
        std::mem::swap(p, q);
        let outcome = compare_projection(Ok(projection), &[], &owned, &sites);
        assert!(
            matches!(outcome, K02Outcome::KernelFailed { .. }),
            "{parameters} {body}: {outcome:?}"
        );
    }
}

#[test]
fn consumed_component_cannot_be_relabelled_as_the_untracked_copyable() {
    let mut other = None;
    let (mut projection, owned, sites) =
        probe_with("", "val (b, a) = Mix(Pure(1), 2); take(a)", |src| {
            let symbols = src.names.source_units()[src.unit.index()]
                .resolution()
                .symbols();
            let b = symbols
                .iter()
                .find(|s| s.kind() == SymbolKind::DestructuringBinding && s.name() == "b")
                .unwrap();
            other = Some(UnitSymbolId::new(src.unit, b.id()));
        });
    let plan = dag_flags(projection.single().unwrap()).unwrap();
    assert_eq!(
        compare_cleanup(&projection, &plan, &owned, &sites),
        K02Outcome::AgreeAcceptedAndCleanup {
            immediate_releases: 0,
            lexical_drops: 0
        }
    );
    let [(symbol, _)] = &mut projection.symbols[..] else {
        panic!("expected one tracked component")
    };
    *symbol = other.unwrap();
    let outcome = compare_projection(Ok(projection), &[], &owned, &sites);
    assert!(
        matches!(outcome, K02Outcome::KernelFailed { .. }),
        "{outcome:?}"
    );
}

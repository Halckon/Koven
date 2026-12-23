//! P1 / M2 `when` 多臂传播、`if/else if` 尾值移动与共享保留分支冲突影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对 `when` 嵌套/可空多臂消费、借用尾值拒绝
//! （`L0133`）以及同调共享实参在后续分支被移出时的冲突（`L0135`）。

use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    ownership_checking::{
        CompilationUnitOwnership,
        kernel_projection::shadow::{ShadowOutcome, kernel_verdicts},
    },
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

const PRE: &str = r#"
class R(val id: Int)
class H(val r: R)
fun take(own r: R): Unit {}
fun lookn(r: R?): Boolean = true
fun view(h: H): borrow R from h = h.r
fun pair2(a: R, b: Boolean): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_when_arms.ko", source).unwrap();
    let (names_env, types_env) = standard_environments();
    let snapshot = analyze_unit_names(
        sources,
        vec![UnitSourceDescriptor::memory_document(id)],
        names_env,
    )
    .unwrap();
    assert!(
        snapshot.parsed_files()[0].diagnostics().is_empty(),
        "parse failed:\n{source}"
    );
    let names = snapshot.validated_names().unwrap();
    let inputs = snapshot.inputs();
    let typed =
        check_compilation_unit_types(snapshot.sources(), &inputs, names, &types_env).unwrap();
    assert!(
        typed.diagnostics().is_empty(),
        "typecheck failed:\n{source}\n{:?}",
        typed.diagnostics()
    );
    let verdicts = kernel_verdicts(snapshot.sources(), &inputs, snapshot.names(), &typed, &[id]);
    let (_, owned) =
        analyze_basic_unit_ownership(snapshot.sources(), &inputs, names, &types_env, typed)
            .unwrap()
            .into_result()
            .unwrap();
    let diagnostics = owned.diagnostics();
    let observed = match expected {
        ShadowOutcome::Agree { rejected: true } => &diagnostics[..diagnostics.len().min(1)],
        _ => diagnostics,
    };
    let row = verdicts
        .compare(observed)
        .into_iter()
        .find(|r| r.name == name)
        .expect("missing shadow row");
    assert_eq!(row.outcome, expected, "source:\n{source}\n{diagnostics:?}");
    owned
}

#[test]
fn m2_when_expression_multi_arm_consumption_shadow_contract() {
    // 合法：when（含嵌套 when 与可空匹配）移出结果后只消费新绑定。
    for func in [
        "fun f(own h: R, n: Int) { val y = when (n) { 1 -> h; else -> R(1) }; take(y) }",
        "fun f(own h: R, n: Int, m: Int) { val y = when (n) { 1 -> when (m) { 2 -> h; else -> R(3) }; else -> R(1) }; take(y) }",
        "fun f(own x: R?): R = when (x) { null -> R(1); else -> x }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：when 任一臂移出原根后，在合流点再次消费或读取原根 -> L0131，影子一致。
    for func in [
        "fun f(own h: R, n: Int) { val y = when (n) { 1 -> h; else -> R(1) }; take(h) }",
        "fun f(own h: R, n: Int, m: Int) { val y = when (n) { 1 -> when (m) { 2 -> h; else -> R(3) }; else -> R(1) }; take(h) }",
        "fun f(own x: R?): R { val y = when (x) { null -> R(1); else -> x }; lookn(x); return y }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
}

#[test]
fn m2_if_else_chain_and_borrowed_tail_rejection_shadow_contract() {
    // 合法：if/else if 链移出后消费新绑定；Copyable 结果分支不移出 h。
    for func in [
        "fun f(own h: R, own k: R, d: Boolean, e: Boolean) { val y = if (d) h else if (e) k else R(1); take(y) }",
        "fun f(own h: R, d: Boolean) { val n = if (d) h.id else 2; take(h) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：复用任一候选臂根 -> L0131；以 borrow 形参或 borrow val 作 MoveOnly 尾值 -> L0133。
    for (func, code) in [
        (
            "fun f(own h: R, own k: R, d: Boolean, e: Boolean) { val y = if (d) h else if (e) k else R(1); take(k) }",
            "L0131",
        ),
        (
            "fun f(h: R, d: Boolean) { val y = if (d) h else R(1) }",
            "L0133",
        ),
        (
            "fun f(own h: H, d: Boolean) { borrow val b = view(h); val y = if (d) b else R(2) }",
            "L0133",
        ),
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), code, "{func}");
    }
}

#[test]
fn m2_shared_reserved_argument_and_branch_move_conflict_shadow_contract() {
    // 拒绝：第一实参保留共享借用 h，第二实参分支内移出 h -> L0135，影子一致。
    let conflict = format!(
        "{PRE}\nfun f(own h: R, d: Boolean) {{ pair2(h, if (d) {{ take(h); return }} else {{ true }}) }}\n"
    );
    let owned = run_shadow(&conflict, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135");
}

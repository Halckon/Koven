//! P1 / M2 闭包逃逸（`L0137`）、`move` 闭包安全逃逸与作用域隔离影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对借用闭包返回/传值逃逸拒绝（`L0137`）、
//! 捕获借用闭包的 `move` 闭包仍不可逃逸、无借用/快照 `move` 闭包安全逃逸以及分支作用域隔离。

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
class R(val n: Int)
fun eat(own r: R): Unit {}
fun keepf(own g: () -> Int): Unit {}
fun runf(g: () -> Int): Int = g()
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_closure_escape.ko", source).unwrap();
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
fn m2_borrowing_closure_escape_rejection_vs_sync_use_shadow_contract() {
    // 合法：借用闭包仅作 Borrow 实参同步调用，结束后消费原根。
    for func in [
        "fun f(own r: R) { val g = { r.n }; runf(g); eat(r) }",
        "fun f(own r: R) { runf({ r.n }); keepf({ 1 }) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：借用闭包通过 return、Value 实参或携带借用闭包的 move 闭包逃逸 -> L0137，影子一致。
    for func in [
        "fun f(own r: R): () -> Int = { r.n }",
        "fun f(own r: R): () -> Int { val g = { r.n }; return g }",
        "fun f(own r: R) { val g = { r.n }; keepf(g) }",
        "fun f(n: Int) { val g = { n }; keepf(move { g() }) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0137", "{func}");
    }
}

#[test]
fn m2_move_closure_escape_and_escape_flow_order_shadow_contract() {
    // 合法：无捕获 lambda 或仅捕获值快照的 move 闭包可安全逃逸。
    for func in [
        "fun f(n: Int): () -> Int = move { n }",
        "fun f(n: Int) { keepf(move { n }) }",
        "fun f(): () -> Int = { 1 }",
        "fun f(n: Int): () -> Int = move { runf({ n }) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 顺序契约：逃逸前已有 L0131 则先报 L0131；逃逸在先则先报 L0137。
    let move_first = format!("{PRE}\nfun f(own r: R, n: Int) {{ eat(r); eat(r); keepf({{ n }}) }}\n");
    let owned = run_shadow(&move_first, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");

    let escape_first =
        format!("{PRE}\nfun f(own r: R, n: Int) {{ keepf({{ n }}); eat(r); eat(r) }}\n");
    let owned = run_shadow(&escape_first, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0137");
}

#[test]
fn m2_scoped_borrow_local_and_shadowing_isolation_shadow_contract() {
    // 合法：分支块内同名遮蔽不干扰外层绑定；分支内 borrow val 随分支结束释放。
    for func in [
        "fun f(c: Boolean) { val h = R(1); if (c) { val h = R(2); eat(h) }; eat(h) }",
        "fun f(c: Boolean) { var h = R(1); if (c) { borrow val p = h; val k = p.n }; h = R(2); eat(h) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：同一分支块内 borrow val 存活期间重赋原根 -> L0135，影子一致。
    let inner_conflict = format!(
        "{PRE}\nfun f(c: Boolean) {{ var h = R(1); if (c) {{ borrow val p = h; h = R(2); val k = p.n }} }}\n"
    );
    let owned = run_shadow(&inner_conflict, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135");
}

//! P1 / M2 Lambda 函数体所有权、形参模式、`Nothing` 终止与嵌套捕获影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对 lambda 体内局部所有权、函数类型形参模式
//! （`borrow`/`own`/`inout`）、`return`/`Nothing` 不可达流以及嵌套 lambda 与借用调用一致性。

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
class Res(val n: Int)
fun look(r: Res): Unit {}
fun eat(own r: Res): Unit {}
fun bump(inout r: Res): Unit {}
fun run(f: () -> Unit): Unit { f() }
fun runr(f: () -> Res): Unit {}
fun applyr(f: (Res) -> Unit): Unit {}
fun applyo(f: (own Res) -> Unit): Unit {}
fun applyi(f: (inout Res) -> Unit): Unit {}
fun nope(): Nothing { loop { } }
fun view(r: Res): borrow Res from r = r
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_lambda_bodies.ko", source).unwrap();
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
fn m2_lambda_body_owned_locals_and_param_modes_shadow_contract() {
    // 合法：lambda 体内局部所有权、以及 borrow/own/inout 形参模式各自合规。
    for func in [
        "fun f() { run({ val q = Res(2); look(q); eat(q) }) }",
        "fun f() { run({ var q = Res(2); bump(&q); eat(q) }) }",
        "fun f() { applyr({ r -> look(r) }) }",
        "fun f() { applyo({ r -> eat(r) }) }",
        "fun f() { applyi({ r -> bump(&r) }) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：体内重复移出（L0131）、不可变局部/形参独占借用（L0134）、移出 borrow 形参（L0133）。
    for (func, code) in [
        ("fun f() { run({ val q = Res(2); eat(q); eat(q) }) }", "L0131"),
        ("fun f() { run({ val q = Res(2); bump(&q) }) }", "L0134"),
        ("fun f() { applyr({ r -> eat(r) }) }", "L0133"),
        ("fun f() { applyr({ r -> bump(&r) }) }", "L0134"),
        ("fun f() { applyo({ r -> eat(r); eat(r) }) }", "L0131"),
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), code, "{func}");
    }
}

#[test]
fn m2_lambda_early_return_nothing_and_unreachable_tail_shadow_contract() {
    // 合法：lambda 内提前 return、末尾返回局部、以及 Nothing 调用后不可达尾部不误报。
    for func in [
        "fun f() { run({ val q = Res(2); if (true) { eat(q); return }; eat(q) }) }",
        "fun f() { runr({ val q = Res(2); q }) }",
        "fun f() { val h = Res(1); nope(); eat(h); eat(h) }",
        "fun f() { val h = Res(0); eat(h); return; run({ val q = Res(1); eat(q); eat(q) }) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：末尾返回已移出局部或 Nothing 调用前重复移出 -> L0131，影子一致。
    for func in [
        "fun f() { runr({ val q = Res(2); eat(q); q }) }",
        "fun f() { val h = Res(1); eat(h); eat(h); nope() }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
}

#[test]
fn m2_nested_lambda_capture_and_borrow_call_shadow_contract() {
    // 合法：嵌套 lambda 共享捕获并在调用结束后消费原根；体内 borrow val 借用调用。
    for func in [
        "fun f() { run({ val q = Res(2); val a = { look(q) }; a(); eat(q) }) }",
        "fun f(own a: Res) { val g = { borrow val l0 = view(a); look(l0) }; g(); eat(a) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：嵌套闭包存活期间消费捕获（L0135）、体内移出共享捕获（L0133）、以及借用闭包存活期消费原根（L0135）。
    for (func, code) in [
        (
            "fun f() { run({ val q = Res(2); val a = { look(q) }; eat(q); a() }) }",
            "L0135",
        ),
        ("fun f() { val h = Res(1); run({ eat(h) }) }", "L0133"),
        (
            "fun f(own a: Res) { val g = { borrow val l0 = view(a); look(l0) }; eat(a); g() }",
            "L0135",
        ),
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), code, "{func}");
    }
}

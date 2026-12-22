//! P1 / M2 泛型类型参数所有权、`Copyable` 约束与可复制局部借用影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：先算 `kernel_verdicts`，再核对同轮
//! `analyze_basic_unit_ownership` 的 `ShadowOutcome::Agree` 与诊断码。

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
value class Point(val x: Int, val y: Int)
fun <T> eat(own x: T): Unit {}
fun <T> see(x: T): Boolean = true
fun <T> poke(inout x: T): Unit {}
fun <T> keep(x: T): borrow T from x = x
fun takePoint(own p: Point): Unit {}
fun readPoint(p: Point): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_generics.ko", source).unwrap();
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
fn m2_unbounded_type_parameter_move_only_shadow_contract() {
    // 合法：未约束泛型参数按 MoveOnly 跟踪，单次移出或覆盖重赋均允许。
    for func in [
        "fun <T> f(own x: T) { eat(x) }",
        "fun <T> f(own x: T): T = x",
        "fun <T> f(own a: T, own b: T) { var k = a; k = b; eat(k) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：重复移出、移出后读取、条件/循环中移出后复用 -> L0131；从 borrow 形参移出 -> L0133。
    for (func, code) in [
        ("fun <T> f(own x: T) { eat(x); eat(x) }", "L0131"),
        ("fun <T> f(own x: T) { eat(x); see(x) }", "L0131"),
        (
            "fun <T> f(own x: T, c: Boolean) { if (c) { eat(x) }; see(x) }",
            "L0131",
        ),
        (
            "fun <T> f(own x: T, c: Boolean) { while (c) { eat(x) } }",
            "L0131",
        ),
        (
            "fun <T> f(own x: T) { val l = listOf(x); eat(x) }",
            "L0131",
        ),
        ("fun <T> f(x: T) { eat(x) }", "L0133"),
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), code, "{func}");
    }
}

#[test]
fn m2_generic_inout_borrow_local_and_copyable_bound_shadow_contract() {
    // 合法：泛型参数与 inout、for 循环、borrow val 及 T : Copyable 约束组合。
    for func in [
        "fun <T> f(inout x: T) { poke(&x); see(x) }",
        "fun <T> f(own l: List<T>) { for (e in l) { see(e) }; eat(l) }",
        "fun <T> f(own x: T) { borrow val b = keep(x); see(b); eat(x) }",
        "fun <T : Copyable> f(own x: T) { eat(x); eat(x) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：for 循环迭代期间消费容器或 borrow val 存活期间消费原根 -> L0135。
    for func in [
        "fun <T> f(own l: List<T>) { for (e in l) { eat(l) } }",
        "fun <T> f(own x: T) { borrow val b = keep(x); eat(x); see(b) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135", "{func}");
    }
}

#[test]
fn m2_copyable_value_class_and_local_borrow_shadow_contract() {
    // 合法：Copyable value class 可重复按 own 传递，借用结束后可重赋。
    for func in [
        "fun f(own p: Point) { takePoint(p); takePoint(p) }",
        "fun f() { var p = Point(1, 2); borrow val b = p; readPoint(b); p = Point(3, 4); readPoint(p) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：即便局部是 Copyable，活跃 borrow val 期间重赋仍冲突 -> L0135 且影子一致。
    let conflict = format!(
        "{PRE}\nfun f() {{ var p = Point(1, 2); borrow val b = p; p = Point(3, 4); readPoint(b) }}\n"
    );
    let owned = run_shadow(&conflict, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135");
}

//! P1 / M2 嵌套泛型 `value class`、枚举分支与可空 `Unit?` 所有权影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：在最新 `main`（含 SPEC-1214..1216）上核对
//! 泛型 `value class` Copyable/MoveOnly 分化、枚举 `when` 分支与 `Unit?` 表达式的影子一致性。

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
class Res(val id: Int)
value class Wrap<T>(val item: T)
value class BoxPair<A, B>(val first: A, val second: B)
enum class Mode { Fast, Safe }
fun look(r: Res): Unit {}
fun unitVal(): Unit {}
fun eat(own r: Res): Unit {}
fun useInt(n: Int): Unit {}
fun takeWrapInt(own w: Wrap<Int>): Unit {}
fun takeWrapRes(own w: Wrap<Res>): Unit {}
fun takeNestedWrap(own w: Wrap<Wrap<Res>>): Unit {}
fun takeBoxPair(own p: BoxPair<Res, Int>): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_enum_value_class.ko", source).unwrap();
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
fn m2_nested_generic_value_class_copyable_vs_move_only_shadow_contract() {
    // 合法：Wrap<Int> 可复制重复传 own；嵌套 Wrap<Wrap<Res>> 解构后消费内层。
    for func in [
        "fun f() { val w = Wrap(1); takeWrapInt(w); takeWrapInt(w) }",
        "fun f() { val w = Wrap(Wrap(Res(1))); val (item) = w; takeWrapRes(item) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：Wrap<Res> 与嵌套 Wrap<Wrap<Res>> 为 MoveOnly，重复移出或解构后复用原根 -> L0131。
    for func in [
        "fun f() { val w = Wrap(Res(1)); takeWrapRes(w); takeWrapRes(w) }",
        "fun f() { val w = Wrap(Wrap(Res(1))); takeNestedWrap(w); takeNestedWrap(w) }",
        "fun f() { val w = Wrap(Wrap(Res(1))); val (item) = w; takeWrapRes(item); takeNestedWrap(w) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
}

#[test]
fn m2_enum_branch_consumption_and_nullable_unit_shadow_contract() {
    // 合法：枚举 when 退出臂消费后 return；可空 Unit? 仅读取 r。
    for func in [
        "fun f(m: Mode, own r: Res) { when (m) { Mode.Fast -> { eat(r); return }; Mode.Safe -> look(r) }; eat(r) }",
        "fun f(c: Boolean, own r: Res) { val u: Unit? = if (c) { look(r); unitVal() } else null; eat(r) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：枚举 when 合流臂消费后外部复用、或可空 Unit? 分支内消费后外部复用 -> L0131。
    for func in [
        "fun f(m: Mode, own r: Res) { when (m) { Mode.Fast -> eat(r); Mode.Safe -> look(r) }; eat(r) }",
        "fun f(c: Boolean, own r: Res) { val u: Unit? = if (c) { eat(r); unitVal() } else null; eat(r) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
}

#[test]
fn m2_generic_value_class_destructure_and_borrow_shadow_contract() {
    // 合法：含 MoveOnly 与 Copyable 混合字段的泛型 value class 解构消费。
    let valid = format!(
        "{PRE}\nfun f(own p: BoxPair<Res, Int>) {{ val (first, second) = p; eat(first); useInt(second) }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：解构后再次消费原 BoxPair -> L0131，影子一致。
    let reuse = format!(
        "{PRE}\nfun f(own p: BoxPair<Res, Int>) {{ val (first, second) = p; eat(first); useInt(second); takeBoxPair(p) }}\n"
    );
    let owned = run_shadow(&reuse, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

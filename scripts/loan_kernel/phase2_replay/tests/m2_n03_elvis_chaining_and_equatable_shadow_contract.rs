//! P1 / M2 链式 Elvis 回退、值类 `Equatable` 判等与安全方法调用影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：在最新 `main`（含 SPEC-1217..1231）上核对
//! 链式 Elvis（`a ?: b ?: mk()`）、`value class` 判等分支及可空安全方法调用的影子一致性。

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
value class Info(val code: Int) {
    fun doubled(): Int = this.code + this.code
}
value class PairInt(val a: Int, val b: Int)
fun mk(): Res = Res(1)
fun look(r: Res): Unit {}
fun eat(own r: Res): Unit {}
fun useInt(n: Int): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_elvis_eq.ko", source).unwrap();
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
fn m2_chained_elvis_consumes_each_candidate_root_shadow_contract() {
    // 合法：链式 Elvis 消费候选根后只消费最终结果 y。
    let valid = format!(
        "{PRE}\nfun f(own a: Res?, own b: Res?) {{ val y = a ?: (b ?: mk()); eat(y) }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：链式 Elvis 之后复用任一候选根 a 或 b -> L0131，影子一致。
    for reuse in ["eat(a!!)", "eat(b!!)", "val z = a ?: mk(); eat(z)"] {
        let source = format!(
            "{PRE}\nfun f(own a: Res?, own b: Res?) {{ val y = a ?: (b ?: mk()); eat(y); {reuse} }}\n"
        );
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{reuse}");
    }
}

#[test]
fn m2_value_class_equatable_branch_with_move_only_root_shadow_contract() {
    // 合法：Copyable value class 判等（含可空判等）分支仅读取 r 后外部消费 r。
    for func in [
        "fun f(p1: PairInt, p2: PairInt, own r: Res) { if (p1 == p2) { look(r) }; eat(r) }",
        "fun f(p1: PairInt?, p2: PairInt?, own r: Res) { if (p1 != p2) { eat(r); return }; eat(r) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：值类判等合流臂消费 r 后外部复用 r -> L0131，影子一致。
    for func in [
        "fun f(p1: PairInt, p2: PairInt, own r: Res) { if (p1 == p2) { eat(r) }; eat(r) }",
        "fun f(p1: PairInt?, p2: PairInt?, own r: Res) { if (p1 != p2) { eat(r) }; eat(r) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
}

#[test]
fn m2_safe_method_on_copyable_value_class_with_move_only_fallback_shadow_contract() {
    // 合法：可空 Copyable 值类安全调用搭配 MoveOnly 字段回退，不移出 r。
    let valid = format!(
        "{PRE}\nfun f(info: Info?, own r: Res) {{ val n = info?.doubled() ?: r.id; useInt(n); eat(r) }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：先消费 r 再在 Elvis 右侧读取 r.id -> L0131，影子一致。
    let after_move = format!(
        "{PRE}\nfun f(info: Info?, own r: Res) {{ eat(r); val n = info?.doubled() ?: r.id; useInt(n) }}\n"
    );
    let owned = run_shadow(&after_move, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

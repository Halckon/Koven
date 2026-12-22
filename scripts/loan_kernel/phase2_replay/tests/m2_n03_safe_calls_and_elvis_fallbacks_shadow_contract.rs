//! P1 / M2 N03 安全调用（`?.`）、Elvis 回退（`?:`）与可空判等影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：在最新 `main`（含 SPEC-1217..1231）上核对
//! `kernel_verdicts` 与 `analyze_basic_unit_ownership` 的 `ShadowOutcome::Agree` 与诊断码。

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
class Res(val id: Int) {
    fun readId(): Int = this.id
}
value class Info(val id: Int)
class Wrap(val inner: Info?)
fun mk(): Res = Res(1)
fun look(r: Res): Unit {}
fun eat(own r: Res): Unit {}
fun eatWrap(own w: Wrap): Unit {}
fun useInt(n: Int): Unit {}
fun useBool(b: Boolean): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_n03_safe_elvis.ko", source).unwrap();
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
fn m2_n03_safe_call_and_chained_property_shadow_contract() {
    // 合法：安全方法调用与链式安全属性访问返回 Copyable 结果，不消费原可空所有者。
    for func in [
        "fun f(own x: Res?) { val n = x?.readId() ?: 0; useInt(n); eat(x!!) }",
        "fun f(own w: Wrap?) { val n = w?.inner?.id ?: 0; useInt(n); eatWrap(w!!) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：安全调用后通过 !! 消费原根，再次 !! 提取或安全调用 -> L0131，影子一致。
    for func in [
        "fun f(own x: Res?) { val n = x?.readId() ?: 0; eat(x!!); eat(x!!) }",
        "fun f(own w: Wrap?) { eatWrap(w!!); val n = w?.inner?.id ?: 0; useInt(n) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
}

#[test]
fn m2_n03_elvis_fallback_and_early_return_shadow_contract() {
    // 合法：Elvis 回退消费、右侧提前 return、以及 Copyable 安全调用搭配字段读取回退。
    for func in [
        "fun f(own x: Res?) { val y = x ?: mk(); eat(y) }",
        "fun f(own x: Res?): Int { val y = x ?: return 1; eat(y); return 0 }",
        "fun f(own x: Res?, own r: Res) { val n = x?.id ?: r.id; useInt(n); eat(r) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：Elvis 左右操作数消费后复用或右侧读取已移出根 -> L0131，影子一致。
    for func in [
        "fun f(own x: Res?, own r: Res) { val y = x ?: r; eat(r) }",
        "fun f(own x: Res?): Int { val y = x ?: return 1; eat(x); return 0 }",
        "fun f(own x: Res?, own r: Res) { eat(r); val n = x?.id ?: r.id; useInt(n) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
}

#[test]
fn m2_n03_nullable_equality_and_range_check_shadow_contract() {
    // 合法：null 判等只借用可空根；整数范围循环内只读取外部 MoveOnly 根。
    for func in [
        "fun f(own x: Res?) { val eq = (x == null); useBool(eq); eat(x!!) }",
        "fun f(own x: Res?) { if (x != null) { look(x) }; eat(x!!) }",
        "fun f(own r: Res) { for (i in 0..3) { look(r) }; eat(r) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：消费后判空或范围循环体内无重赋消费 -> L0131，影子一致。
    for func in [
        "fun f(own x: Res?) { eat(x!!); val eq = (x == null); useBool(eq) }",
        "fun f(own r: Res) { for (i in 0..3) { eat(r) } }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
}

//! P1 / M2 可空提取（`!!` / `?:` / `?.`）与借用冲突影子契约测试。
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
class Res(val n: Int)
class OptHolder(val opt: Int?, val n: Int)
fun look(r: Res): Unit {}
fun eat(own r: Res): Unit {}
fun mk(): Res = Res(1)
fun takeoh(own h: OptHolder): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_nullable.ko", source).unwrap();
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
fn m2_non_null_assertion_and_safe_member_shadow_contract() {
    // 合法：单次非空断言消费整根；安全成员读取 Copyable 字段不移出原根。
    for func in [
        "fun f(own x: Res?) { val y = x!!; eat(y) }",
        "fun f(own x: Res?) { val n = x?.n ?: 0; eat(x!!) }",
        "fun f(own x: Int?, own r: Res) { val n = x ?: 0; val m = x!!; eat(r) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 非法：重复非空断言或读取字段后复用原根 -> L0131；从借用形参提取 -> L0133；从容器元素提取 -> L0136。
    for (func, code) in [
        ("fun f(own x: Res?) { val y = x!!; look(x!!) }", "L0131"),
        ("fun f(own x: Res?) { val n = x!!.n; val y = x }", "L0131"),
        ("fun f(x: Res?) { val y = x!! }", "L0133"),
        ("fun f(own l: MutableList<Res?>) { val y = l[0]!! }", "L0136"),
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), code, "{func}");
    }
}

#[test]
fn m2_elvis_operand_consumption_and_non_null_edge_shadow_contract() {
    // 合法：Elvis 正常消费左/右操作数、右侧提前 return、以及 null 边上左根仍可用。
    for func in [
        "fun f(own x: Res?) { val y = x ?: mk(); eat(y) }",
        "fun f(own x: Res?): Int { val y = x ?: return 1; eat(y); return 0 }",
        "fun f(own x: Res?, own r: Res) { val a = x ?: if (x == null) r else mk(); eat(a) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 非法：左操作数整体被消费后复用，或右侧可能已移动后复用 -> L0131。
    for func in [
        "fun f(own x: Res?) { val y = x ?: mk(); val z = x }",
        "fun f(own x: Res?, own r: Res) { val y = x ?: r; eat(r) }",
        "fun f(own x: Res?, own r: Res, c: Boolean) { val y = x ?: if (c) r else mk(); eat(r) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
}

#[test]
fn m2_copyable_elvis_and_borrow_local_conflict_shadow_contract() {
    // 合法：结果 Copyable 的 Elvis 两侧仅做共享读取，不消费借用局部或所有者。
    for func in [
        "fun f(own h: OptHolder) { borrow val p = h.opt; val k = p ?: 0 }",
        "fun f(own h: OptHolder) { var x: Int? = 1; val k = x ?: h.n; takeoh(h) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 非法：借用局部跨越所有者消费仍存活 -> 冲突拒绝；所有者先消费后在 Elvis 右侧读取字段 -> 拒绝。
    for func in [
        "fun f(own h: OptHolder) { borrow val p = h.opt; takeoh(h); val k = p ?: 0 }",
        "fun f(own h: OptHolder) { var x: Int? = 1; takeoh(h); val k = x ?: h.n }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
    }
}

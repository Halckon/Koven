//! P0 / PR #968（SPEC-1249）链式 owned 调用 Elvis 汇合只读影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：在最新 `main`（`b51280838`）上核对
//! 表达式体、块返回、局部变量绑定与 `var` 重绑定中的链式 owned 调用 Elvis
//!（`makeStr(1, a) ?: makeStr(2, b) ?: "fb"` / `makeTag(1, a) ?: makeTag(2, b) ?: Tag("tfb")`）
//! 在接受与 move-after-use 拒绝两侧的 V2 影子一致性。

use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    ownership_checking::{
        CompilationUnitOwnership,
        kernel_projection::shadow::{ShadowOutcome, kernel_verdicts},
    },
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

fn run_shadow_all(source: &str, expected: &[(&str, ShadowOutcome)]) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("p0_pr968_elvis.ko", source).unwrap();
    let (names_env, types_env) = standard_environments();
    let snapshot = analyze_unit_names(
        sources,
        vec![UnitSourceDescriptor::memory_document(id)],
        names_env,
    )
    .unwrap();
    assert!(
        snapshot.parsed_files()[0].diagnostics().is_empty(),
        "parse failed:\n{source}\n{:?}",
        snapshot.parsed_files()[0].diagnostics()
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
    let rows = verdicts.compare(diagnostics);
    for (name, want) in expected {
        let row = rows
            .iter()
            .find(|r| r.name == *name)
            .unwrap_or_else(|| panic!("missing shadow row for {name} in {rows:?}"));
        assert_eq!(
            &row.outcome, want,
            "function {name} diverged:\nsource:\n{source}\ndiagnostics={diagnostics:?}"
        );
    }
    owned
}

#[test]
fn pr968_chained_owned_call_elvis_accepted_expr_block_and_local_shadow_contract() {
    // 复刻 SPEC-1249（PR #968）的表达式体、块返回与局部绑定链式 owned 调用 Elvis 形状。
    let source = r#"
class Tag(val name: String)

fun makeStr(id: Int, present: Boolean): String? {
    if (present) { return "v" }
    return null
}

fun makeTag(id: Int, present: Boolean): Tag? {
    if (present) { return Tag("t") }
    return null
}

fun consumeStr(own s: String): Unit {}
fun consumeTag(own t: Tag): Unit {}

fun exprChain(a: Boolean, b: Boolean): String =
    makeStr(1, a) ?: makeStr(2, b) ?: "fb"

fun blockChain(a: Boolean, b: Boolean): String {
    return makeStr(1, a) ?: makeStr(2, b) ?: "bfb"
}

fun localTagChain(a: Boolean, b: Boolean): Unit {
    val t = makeTag(1, a) ?: makeTag(2, b) ?: Tag("tfb")
    consumeTag(t)
}

fun localStrChain(a: Boolean, b: Boolean): Unit {
    val s = makeStr(1, a) ?: makeStr(2, b) ?: "fb"
    consumeStr(s)
}
"#;
    let owned = run_shadow_all(
        source,
        &[
            ("makeStr", ShadowOutcome::Agree { rejected: false }),
            ("makeTag", ShadowOutcome::Agree { rejected: false }),
            ("exprChain", ShadowOutcome::Agree { rejected: false }),
            ("blockChain", ShadowOutcome::Agree { rejected: false }),
            ("localTagChain", ShadowOutcome::Agree { rejected: false }),
            ("localStrChain", ShadowOutcome::Agree { rejected: false }),
        ],
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
}

#[test]
fn pr968_chained_owned_call_elvis_fail_closed_boundary_when_touching_tracked_move_only_locals() {
    // 非具名左操作数（调用结果）的 Elvis 触及受追踪 move-only 实参/回退时，
    // 前端 `elvis_selection` 未建立提取，影子按设计 fail-closed 报告 OutOfScope。
    let with_tracked_args = r#"
class Tag(val name: String)
fun passTag(own seed: Tag, present: Boolean): Tag? {
    if (present) { return seed }
    return null
}
fun eat(own t: Tag): Unit {}

fun chainMoveOnlyTouchesTracked(a: Boolean, b: Boolean, own s1: Tag, own s2: Tag, own fb: Tag): Unit {
    val out = passTag(s1, a) ?: passTag(s2, b) ?: fb
    eat(out)
}
"#;
    let owned = run_shadow_all(
        with_tracked_args,
        &[(
            "chainMoveOnlyTouchesTracked",
            ShadowOutcome::OutOfScope {
                reason: "general: elvis outside the frontend's selection".to_string(),
            },
        )],
    );
    assert!(owned.diagnostics().is_empty());

    // 不触及受追踪 move-only 操作数的链式调用结果绑定后重复消费 -> L0131，影子完全一致。
    let rejected_out_reuse = r#"
class Tag(val name: String)
fun makeTag(id: Int, present: Boolean): Tag? {
    if (present) { return Tag("t") }
    return null
}
fun eat(own t: Tag): Unit {}

fun reuseJoinedResult(a: Boolean, b: Boolean): Unit {
    val out = makeTag(1, a) ?: makeTag(2, b) ?: Tag("fb")
    eat(out)
    eat(out)
}
"#;
    let owned = run_shadow_all(
        rejected_out_reuse,
        &[("reuseJoinedResult", ShadowOutcome::Agree { rejected: true })],
    );
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

#[test]
fn pr968_chained_owned_call_elvis_var_rebind_and_double_consume_shadow_contract() {
    let accepted = r#"
class Tag(val name: String)
fun makeTag(id: Int, present: Boolean): Tag? {
    if (present) { return Tag("t") }
    return null
}
fun eat(own t: Tag): Unit {}

fun rebindChain(a: Boolean, b: Boolean): Unit {
    var t = makeTag(1, a) ?: makeTag(2, b) ?: Tag("fb1")
    eat(t)
    t = makeTag(3, a) ?: makeTag(4, b) ?: Tag("fb2")
    eat(t)
}
"#;
    let owned = run_shadow_all(
        accepted,
        &[("rebindChain", ShadowOutcome::Agree { rejected: false })],
    );
    assert!(owned.diagnostics().is_empty());

    let rejected = r#"
class Tag(val name: String)
fun makeTag(id: Int, present: Boolean): Tag? {
    if (present) { return Tag("t") }
    return null
}
fun eat(own t: Tag): Unit {}

fun rebindChainDoubleConsume(a: Boolean, b: Boolean): Unit {
    var t = makeTag(1, a) ?: makeTag(2, b) ?: Tag("fb1")
    eat(t)
    t = makeTag(3, a) ?: makeTag(4, b) ?: Tag("fb2")
    eat(t)
    eat(t)
}
"#;
    let owned = run_shadow_all(
        rejected,
        &[(
            "rebindChainDoubleConsume",
            ShadowOutcome::Agree { rejected: true },
        )],
    );
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

//! P1 / M2 嵌套 `while` 循环、`break`/`continue` 与 `var` 重初始化影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对 `while` 循环体中 `break` 单次消费、
//! `continue` 前重赋/未重赋、嵌套循环对外层 MoveOnly 根的读取与非法移出在前端与内核之间的影子一致。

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
fun mk(): Res = Res(1)
fun look(r: Res): Unit {}
fun eat(own r: Res): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_while_loops.ko", source).unwrap();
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
    let row = verdicts
        .compare(diagnostics)
        .into_iter()
        .find(|r| r.name == name)
        .expect("missing shadow row");
    assert_eq!(row.outcome, expected, "source:\n{source}\n{diagnostics:?}");
    owned
}

#[test]
fn m2_while_loop_break_consumes_once_and_continue_requires_reinit_shadow_contract() {
    // 合法：消费后立即 break 且循环外不再复用；或消费后重赋再 continue。
    for func in [
        "fun f(cond: Boolean, own r: Res) { while (cond) { eat(r); break } }",
        "fun f(cond: Boolean, skip: Boolean) { var r = mk(); while (cond) { if (skip) { eat(r); r = mk(); continue }; look(r) }; eat(r) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：break 消费后循环外复用，或 continue 前未重赋 -> L0131，影子一致。
    for func in [
        "fun f(cond: Boolean, own r: Res) { while (cond) { eat(r); break }; eat(r) }",
        "fun f(cond: Boolean, skip: Boolean) { var r = mk(); while (cond) { if (skip) { eat(r); continue }; look(r) }; eat(r) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
}

#[test]
fn m2_nested_while_outer_root_read_vs_inner_move_shadow_contract() {
    // 合法：内层 while 只借用读取外层根 r，循环结束后消费 r。
    let valid = format!(
        "{PRE}\nfun f(outer: Boolean, inner: Boolean, own r: Res) {{ while (outer) {{ while (inner) {{ look(r) }} }}; eat(r) }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：内层 while 直接移出外层根 r 且无重赋 -> L0131，影子一致。
    let bad = format!(
        "{PRE}\nfun f(outer: Boolean, inner: Boolean, own r: Res) {{ while (outer) {{ while (inner) {{ eat(r) }} }} }}\n"
    );
    let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

#[test]
fn m2_while_loop_conditional_reinit_before_exit_shadow_contract() {
    // 合法：循环体内每条继续路径都在回边前重赋 r，循环外可安全消费 r。
    let valid = format!(
        "{PRE}\nfun f(cond: Boolean, flag: Boolean) {{ var r = mk(); while (cond) {{ if (flag) {{ eat(r); r = mk() }} else {{ look(r) }} }}; eat(r) }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：分支消费后漏掉重赋 -> L0131，影子一致。
    let missing_reinit = format!(
        "{PRE}\nfun f(cond: Boolean, flag: Boolean) {{ var r = mk(); while (cond) {{ if (flag) {{ eat(r) }} else {{ look(r) }} }}; eat(r) }}\n"
    );
    let owned = run_shadow(&missing_reinit, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

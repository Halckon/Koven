//! P1 / E02 `when` 分支、`while` 循环与嵌套块作用域清理影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对 `when` 多分支早退/直落、`while` 循环含
//! `break`/`continue` 下的 MoveOnly 根消费，以及嵌套局部块独立资源与外层根二次移出的一致性。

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
    let id = sources
        .add_source("e02_when_while_block.ko", source)
        .unwrap();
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
fn e02_when_branches_early_return_vs_fallthrough_double_move_shadow_contract() {
    // 合法：0 分支消费后提前 return，其余分支仅借用，离开 when 后统一消费 r。
    let valid = format!(
        "{PRE}\nfun f(n: Int, own r: Res) {{\n  when (n) {{\n    0 -> {{ eat(r); return }}\n    1 -> look(r)\n    else -> look(r)\n  }}\n  eat(r)\n}}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：0 分支消费但未 return，汇合后再次消费 r -> L0131，影子一致。
    let bad = format!(
        "{PRE}\nfun f(n: Int, own r: Res) {{\n  when (n) {{\n    0 -> eat(r)\n    1 -> look(r)\n    else -> look(r)\n  }}\n  eat(r)\n}}\n"
    );
    let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

#[test]
fn e02_while_loop_break_and_continue_move_boundary_shadow_contract() {
    // 合法：循环内仅借用 r 并可 break/continue，循环结束后消费 r。
    let valid = format!(
        "{PRE}\nfun f(flag: Boolean, own r: Res) {{\n  var i: Int = 0\n  while (i < 3) {{\n    i = i + 1\n    if (flag) {{ continue }}\n    look(r)\n    if (i == 2) {{ break }}\n  }}\n  eat(r)\n}}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：循环内在 continue 前消费 r，无重赋导致回边复用 -> L0131，影子一致。
    let bad = format!(
        "{PRE}\nfun f(flag: Boolean, own r: Res) {{\n  var i: Int = 0\n  while (i < 3) {{\n    i = i + 1\n    if (flag) {{ eat(r); continue }}\n    look(r)\n  }}\n}}\n"
    );
    let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

#[test]
fn e02_nested_block_local_resource_vs_outer_root_reuse_shadow_contract() {
    // 合法：内层块创建并消费独立局部资源，不影响外层 r 的最终消费。
    let valid = format!(
        "{PRE}\nfun f(flag: Boolean, own r: Res) {{\n  if (flag) {{\n    val inner = mk()\n    look(r)\n    eat(inner)\n  }}\n  eat(r)\n}}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：内层块消费外层 r，外层再次消费 -> L0131，影子一致。
    let bad = format!(
        "{PRE}\nfun f(flag: Boolean, own r: Res) {{\n  if (flag) {{\n    val inner = mk()\n    eat(r)\n    eat(inner)\n  }}\n  eat(r)\n}}\n"
    );
    let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

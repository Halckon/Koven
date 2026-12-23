//! P1 / M2 短路逻辑守卫、`var` 条件重绑定与可空判断组合影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对 `&&`/`||` 短路条件下对 MoveOnly 根的读取与
//! 移出后使用、`if (a && b)` 内重赋恢复以及可空守卫早退分支在前端与内核之间的影子一致。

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
fun check(r: Res): Boolean = r.id > 0
fun look(r: Res): Unit {}
fun eat(own r: Res): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_short_circuit_rebind.ko", source).unwrap();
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
fn m2_short_circuit_and_or_with_move_only_read_vs_post_move_shadow_contract() {
    // 合法：&& / || 右侧仅共享借用读取 r，分支后正常消费 r。
    for func in [
        "fun f(a: Boolean, own r: Res) { if (a && check(r)) { look(r) }; eat(r) }",
        "fun f(a: Boolean, own r: Res) { if (a || check(r)) { look(r) }; eat(r) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：先消费 r 再在短路右侧读取 r -> L0131，影子一致。
    for func in [
        "fun f(a: Boolean, own r: Res) { eat(r); if (a && check(r)) { return } }",
        "fun f(a: Boolean, own r: Res) { eat(r); if (a || check(r)) { return } }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
}

#[test]
fn m2_var_rebind_inside_guarded_branch_restores_root_for_post_branch_use_shadow_contract() {
    // 合法：短路守卫分支内消费后重赋 r = mk()，分支外可安全消费 r。
    let valid = format!(
        "{PRE}\nfun f(a: Boolean, b: Boolean) {{ var r = mk(); if (a && b) {{ eat(r); r = mk() }}; eat(r) }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：短路守卫分支内消费后漏掉重赋，分支外复用 r -> L0131，影子一致。
    let bad = format!(
        "{PRE}\nfun f(a: Boolean, b: Boolean) {{ var r = mk(); if (a && b) {{ eat(r) }}; eat(r) }}\n"
    );
    let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

#[test]
fn m2_short_circuit_with_nullable_check_and_early_return_shadow_contract() {
    // 合法：可空检查与短路组合分支早退，不影响直落路径消费 r。
    let valid = format!(
        "{PRE}\nfun f(x: Int?, flag: Boolean, own r: Res) {{ if (x != null && flag) {{ eat(r); return }}; eat(r) }}\n"
    );
    run_shadow(&valid, "f", ShadowOutcome::Agree { rejected: false });

    // 拒绝：去掉 return 后双路径汇合处再次消费 r -> L0131，影子一致。
    let bad = format!(
        "{PRE}\nfun f(x: Int?, flag: Boolean, own r: Res) {{ if (x != null && flag) {{ eat(r) }}; eat(r) }}\n"
    );
    let owned = run_shadow(&bad, "f", ShadowOutcome::Agree { rejected: true });
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

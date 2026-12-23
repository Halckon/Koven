//! P1 / M2 控制流跳转（break/continue/early return）、可达性与值分支影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对退出臂与正常合流臂的所有权传播、
//! 循环 `break`/`continue`/回边重赋以及值产生 `if` 与短路表达式的影子一致性。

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
fun takeBool(own r: Res): Boolean = true
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_control_jumps.ko", source).unwrap();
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
fn m2_branch_and_early_return_ownership_reachability_shadow_contract() {
    // 退出臂消费后直接 return，合流点仅来自未消费臂 -> 合法。
    let early_return = format!(
        "{PRE}\nfun f(c: Boolean) {{ val h = mk(); if (c) {{ eat(h); return }}; eat(h) }}\n"
    );
    run_shadow(&early_return, "f", ShadowOutcome::Agree { rejected: false });

    // 正常合流臂消费后未重赋，合流后再次消费 -> L0131 拒绝且影子一致。
    let completing_arm = format!(
        "{PRE}\nfun f(c: Boolean) {{ val h = mk(); if (c) {{ eat(h) }}; eat(h) }}\n"
    );
    let owned = run_shadow(
        &completing_arm,
        "f",
        ShadowOutcome::Agree { rejected: true },
    );
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");

    // 条件臂消费后在合流前重新初始化 -> 合流后可安全消费。
    let reinit_before_join = format!(
        "{PRE}\nfun f(c: Boolean) {{ var h = mk(); if (c) {{ eat(h); h = mk() }}; eat(h) }}\n"
    );
    run_shadow(
        &reinit_before_join,
        "f",
        ShadowOutcome::Agree { rejected: false },
    );

    // 两臂均提前 return，尾部不可达分支不误报。
    let both_return = format!(
        "{PRE}\nfun f(c: Boolean) {{ val h = mk(); if (c) {{ eat(h); return }} else {{ eat(h); return }} }}\n"
    );
    run_shadow(&both_return, "f", ShadowOutcome::Agree { rejected: false });
}

#[test]
fn m2_while_loop_break_continue_and_move_shadow_contract() {
    // 循环内消费后立刻 break，循环后不再使用 -> 合法。
    let move_then_break_ok = format!(
        "{PRE}\nfun f(c: Boolean) {{ val h = mk(); while (c) {{ eat(h); break }} }}\n"
    );
    run_shadow(
        &move_then_break_ok,
        "f",
        ShadowOutcome::Agree { rejected: false },
    );

    // 循环内消费后 break，循环后再次使用 -> L0131 拒绝且影子一致。
    let move_then_break_use = format!(
        "{PRE}\nfun f(c: Boolean) {{ val h = mk(); while (c) {{ eat(h); break }}; eat(h) }}\n"
    );
    let owned = run_shadow(
        &move_then_break_use,
        "f",
        ShadowOutcome::Agree { rejected: true },
    );
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");

    // 循环体内消费但未重赋且无 break，回边第二次迭代触发 L0131。
    let loop_backedge_move = format!(
        "{PRE}\nfun f(c: Boolean) {{ val h = mk(); while (c) {{ eat(h) }} }}\n"
    );
    let owned = run_shadow(
        &loop_backedge_move,
        "f",
        ShadowOutcome::Agree { rejected: true },
    );
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");

    // 循环体内消费并在 continue / 回边前重赋 -> 合法。
    let loop_reinit_continue = format!(
        "{PRE}\nfun f(c: Boolean, d: Boolean) {{ var h = mk(); while (c) {{ if (d) {{ eat(h); h = mk(); continue }}; look(h) }}; eat(h) }}\n"
    );
    run_shadow(
        &loop_reinit_continue,
        "f",
        ShadowOutcome::Agree { rejected: false },
    );
}

#[test]
fn m2_value_producing_if_and_short_circuit_shadow_contract() {
    // 值产生 if 表达式从两臂之一移出结果后，任一源根在合流后均不可复用。
    let if_value_ok = format!(
        "{PRE}\nfun f(c: Boolean, own a: Res, own b: Res) {{ val y = if (c) a else b; eat(y) }}\n"
    );
    run_shadow(&if_value_ok, "f", ShadowOutcome::Agree { rejected: false });

    for reuse in ["eat(a)", "eat(b)"] {
        let if_value_reuse = format!(
            "{PRE}\nfun f(c: Boolean, own a: Res, own b: Res) {{ val y = if (c) a else b; eat(y); {reuse} }}\n"
        );
        let owned = run_shadow(
            &if_value_reuse,
            "f",
            ShadowOutcome::Agree { rejected: true },
        );
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
    }

    // 短路 && / || 右侧消费后，合流点原根处于“可能已移动”状态 -> 再次读取报 L0131。
    for op in ["&&", "||"] {
        let short_circuit_reuse = format!(
            "{PRE}\nfun f(c: Boolean, own a: Res) {{ val ok = c {op} takeBool(a); look(a) }}\n"
        );
        let owned = run_shadow(
            &short_circuit_reuse,
            "f",
            ShadowOutcome::Agree { rejected: true },
        );
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
    }
}

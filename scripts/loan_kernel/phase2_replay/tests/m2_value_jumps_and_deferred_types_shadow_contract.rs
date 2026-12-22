//! P1 / M2 值位置跳转（`return`/`break`/`continue`）与延迟可空赋值影子契约测试。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：核对 `if` 值位置包含 `return`/`break` 跳转臂时
//! 的合流所有权状态，以及 `var x: R? = null` 延迟赋值移入后的原根消费一致性（`L0131`）。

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
fun mk(): R = R(1)
fun look(r: R): Unit {}
fun eat(own r: R): Unit {}
"#;

fn run_shadow(source: &str, name: &str, expected: ShadowOutcome) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let id = sources.add_source("m2_value_jumps.ko", source).unwrap();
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
fn m2_value_position_return_and_break_arms_shadow_contract() {
    // 合法：一臂跳转退出（return / break），合流值仅来自另一臂且消费新绑定。
    for func in [
        "fun f(own h: R, c: Boolean) { val y = if (c) h else return; eat(y) }",
        "fun f(own h: R, c: Boolean) { val y = if (c) { eat(h); return } else h; eat(y) }",
        "fun f(own h: R, c: Boolean) { while (c) { val y = if (c) { eat(h); break } else mk(); eat(y) } }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：值位置非跳转臂已移出 h，合流后再次消费或读取 h -> L0131，影子一致。
    for func in [
        "fun f(own h: R, c: Boolean) { val y = if (c) h else return; eat(y); eat(h) }",
        "fun f(own h: R, c: Boolean) { val y = if (c) { eat(h); return } else h; look(h) }",
        "fun f(own h: R, c: Boolean) { while (c) { val y = if (c) { eat(h); break } else mk(); eat(y) }; eat(h) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
}

#[test]
fn m2_deferred_nullable_var_assignment_and_overwrite_shadow_contract() {
    // 合法：延迟初始化可空 var 移入 h 后仅消费 x!!，或覆写新值后再提取。
    for func in [
        "fun f(own h: R) { var x: R? = null; x = h; eat(x!!) }",
        "fun f(own a: R, own b: R) { var x: R? = null; x = a; x = b; eat(x!!) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        run_shadow(&source, "f", ShadowOutcome::Agree { rejected: false });
    }

    // 拒绝：移入可空 var 后复用原根 h，或提取 x!! 后再次读取 x -> L0131，影子一致。
    for func in [
        "fun f(own h: R) { var x: R? = null; x = h; eat(h) }",
        "fun f(own h: R) { var x: R? = null; x = h; eat(x!!); eat(x!!) }",
    ] {
        let source = format!("{PRE}\n{func}\n");
        let owned = run_shadow(&source, "f", ShadowOutcome::Agree { rejected: true });
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131", "{func}");
    }
}

#[test]
fn m2_value_position_continue_reinitializes_before_backedge_shadow_contract() {
    // 合法：循环内值位置分支在 continue 前先重赋 var h，回边保持已初始化。
    let reinit_continue = format!(
        "{PRE}\nfun f(c: Boolean, d: Boolean) {{ var h = mk(); while (c) {{ val y = if (d) {{ eat(h); h = mk(); continue }} else mk(); look(h); eat(y) }}; eat(h) }}\n"
    );
    run_shadow(
        &reinit_continue,
        "f",
        ShadowOutcome::Agree { rejected: false },
    );

    // 拒绝：continue 前消费 h 未重赋，下一轮回边不可用 -> L0131，影子一致。
    let missing_reinit = format!(
        "{PRE}\nfun f(c: Boolean, d: Boolean) {{ var h = mk(); while (c) {{ val y = if (d) {{ eat(h); continue }} else mk(); look(h); eat(y) }} }}\n"
    );
    let owned = run_shadow(
        &missing_reinit,
        "f",
        ShadowOutcome::Agree { rejected: true },
    );
    assert_eq!(owned.diagnostics()[0].code().to_string(), "L0131");
}

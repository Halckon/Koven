//! P1 / M2-A03 & A04 契约测试：选择闭包多根共享捕获、逃逸形成区间及冲突优先级对照。
//!
//! 严格位于 ADR-0048 离线只读影子边界内：先投影并由内核产出结论，再与同轮 Phase 2 前端诊断核对。

#[allow(dead_code)]
mod call_graph;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use lang_frontend::{
    diagnostic::DiagnosticDetail,
    ownership_checking::kernel_projection::{
        project_function,
        shadow::{ShadowOutcome, kernel_verdicts},
    },
};
use lang_frontend_kernel::Failure;

const SELECTED_SYNC: &str = r#"
class Ticket(val tag: String)
fun emit(t: Ticket): Unit { println(t.tag) }
fun invoke(times: Int, action: () -> Unit): Unit {
    if (times > 0) { val first = action() }
    if (times > 1) { val second = action() }
}
fun probe(left: Boolean, times: Int): Unit {
    val alpha = Ticket("a")
    val beta = Ticket("b")
    val gamma = Ticket("g")
    val onLeft: () -> Unit = { emit(gamma); emit(alpha); emit(gamma) }
    val onRight: () -> Unit = { emit(beta) }
    val selected: () -> Unit = if (left) onLeft else onRight
    invoke(times, selected)
    println("${alpha.tag}/${beta.tag}/${gamma.tag}")
}
"#;

const SELECTED_ESCAPE: &str = r#"
class Ticket(val tag: String)
fun emit(t: Ticket): Unit { println(t.tag) }
fun escape(left: Boolean): () -> Unit {
    val alpha = Ticket("a")
    val beta = Ticket("b")
    val gamma = Ticket("g")
    val onLeft: () -> Unit = { emit(gamma); emit(alpha) }
    val onRight: () -> Unit = { emit(beta) }
    val selected: () -> Unit = if (left) onLeft else onRight
    return selected
}
"#;

fn assert_shadow_first_error(
    source: &str,
    function: &str,
    expected_code: Option<&str>,
) -> Result<(), String> {
    call_graph::with_source(source, |unit| {
        let body = unit.function(function)?;
        let f = body.facts();
        let shadow = kernel_verdicts(
            unit.snapshot.sources(),
            &unit.snapshot.inputs(),
            f.names,
            f.typed,
            &[f.ast.source_id()],
        );
        let owned = unit.observe()?;
        let diagnostics = owned.diagnostics();
        let compared = shadow.compare(&diagnostics[..diagnostics.len().min(1)]);
        let row = compared
            .iter()
            .find(|r| r.name == function)
            .ok_or("missing shadow verdict")?;
        assert_eq!(
            row.outcome,
            ShadowOutcome::Agree {
                rejected: expected_code.is_some()
            },
            "shadow mismatch for {function}:\n{source}\ndiagnostics={diagnostics:?}"
        );
        assert!(owned.deferred().is_empty(), "unexpected deferral");
        assert_eq!(
            diagnostics.first().map(|d| d.code().to_string()).as_deref(),
            expected_code,
            "unexpected frontend code for {function}"
        );
        Ok(())
    })
}

#[test]
fn a03_a04_selected_capture_accept_and_escape_match_shadow_and_formation_span()
-> Result<(), String> {
    // 1) 同步回调消费（两臂共 3 个 MoveOnly 根，含重复引用 gamma）：接受且影子一致。
    assert_shadow_first_error(SELECTED_SYNC, "probe", None)?;
    let swapped_sync = SELECTED_SYNC.replace("onLeft else onRight", "onRight else onLeft");
    assert_shadow_first_error(&swapped_sync, "probe", None)?;

    // 2) 返回选择闭包逃逸：拒绝为 L0137，且内核 CLOSURE_ESCAPE 的形成区间与前端次级标签精确一致。
    call_graph::with_source(SELECTED_ESCAPE, |unit| {
        let body = unit.function("escape")?;
        let f = body.facts();
        let projection = project_function(
            SELECTED_ESCAPE,
            f.ast,
            f.names,
            f.typed,
            body.declaration(),
        )?;
        let Err(Failure::Reject {
            code: "CLOSURE_ESCAPE",
            span,
            conflict: Some(formed),
            ..
        }) = projection.check()
        else {
            return Err("expected CLOSURE_ESCAPE with formation conflict".into());
        };
        let owned = unit.observe()?;
        let [diag] = owned.diagnostics() else {
            return Err(format!("expected 1 diagnostic, got {:?}", owned.diagnostics()));
        };
        assert_eq!(diag.code().to_string(), "L0137");
        assert_eq!(
            (span.start, span.end),
            (diag.primary_span().start(), diag.primary_span().end())
        );
        let [DiagnosticDetail::Label(label)] = diag.details() else {
            return Err("expected formation label".into());
        };
        assert_eq!(
            (formed.start, formed.end),
            (label.span().start(), label.span().end())
        );
        Ok(())
    })?;
    assert_shadow_first_error(SELECTED_ESCAPE, "escape", Some("L0137"))
}

#[test]
fn a03_a04_owner_conflict_and_prior_move_precede_selected_escape() -> Result<(), String> {
    let sync_with_ops = format!(
        "fun take(own t: Ticket): Unit {{}}\nfun mutate(inout t: Ticket): Unit {{}}\n{SELECTED_SYNC}"
    );
    for root in ["alpha", "beta", "gamma"] {
        let mutable_root = sync_with_ops.replace(&format!("val {root} ="), &format!("var {root} ="));
        // 回调前独占借用或移出被捕获根 -> L0135。
        for use_site in [format!("take({root})"), format!("mutate(&{root})")] {
            let conflict = mutable_root.replace(
                "invoke(times, selected)",
                &format!("{use_site}\n    invoke(times, selected)"),
            );
            assert_shadow_first_error(&conflict, "probe", Some("L0135"))?;
        }
        // 闭包形成前移出根 -> L0131。
        let moved_before =
            mutable_root.replace("val onLeft", &format!("take({root})\n    val onLeft"));
        assert_shadow_first_error(&moved_before, "probe", Some("L0131"))?;
        // 共享闭包体内移出捕获根 -> L0133。
        let moved_inside =
            mutable_root.replace(&format!("emit({root})"), &format!("take({root})"));
        assert_shadow_first_error(&moved_inside, "probe", Some("L0133"))?;
        // 同步回调返回后可继续独占使用或移出。
        let after_return = mutable_root.replace(
            "invoke(times, selected)",
            &format!("invoke(times, selected)\n    mutate(&{root})"),
        );
        assert_shadow_first_error(&after_return, "probe", None)?;
    }

    // 逃逸前若已有冲突或前置移出，必须先报 L0135 / L0131 而不是 L0137。
    let escape_with_take = format!("fun take(own t: Ticket): Unit {{}}\n{SELECTED_ESCAPE}");
    let conflict_before_escape =
        escape_with_take.replace("return selected", "take(gamma)\n    return selected");
    assert_shadow_first_error(&conflict_before_escape, "escape", Some("L0135"))?;

    let move_before_formation =
        escape_with_take.replace("val onLeft", "take(beta)\n    val onLeft");
    assert_shadow_first_error(&move_before_formation, "escape", Some("L0131"))
}

#[test]
fn a03_a04_unsupported_selection_shapes_exit_projection_fail_closed() -> Result<(), String> {
    for unsupported in [
        SELECTED_SYNC.replace("val selected", "var selected"),
        SELECTED_SYNC.replace("action: () -> Unit", "own action: () -> Unit"),
        SELECTED_SYNC.replace("{ emit(beta) }", "move { emit(beta) }"),
        SELECTED_SYNC.replace(
            "invoke(times, selected)",
            "invoke(times, selected)\n    selected()",
        ),
    ] {
        call_graph::with_source(&unsupported, |unit| {
            let body = unit.function("probe")?;
            let f = body.facts();
            assert!(
                project_function(&unsupported, f.ast, f.names, f.typed, body.declaration())
                    .is_err(),
                "expected OutOfScope projection error for:\n{unsupported}"
            );
            Ok(())
        })?;
    }
    Ok(())
}

//! 借用返回须只来自可达出口。用同轮定型快照比较影子与正式所有权，包括完整区间与来源。
#[allow(dead_code)]
mod host;

use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_unit_names},
    ownership_checking::{
        check_compilation_unit_constant_ownership, check_compilation_unit_ownership,
        kernel_projection::shadow::{ShadowOutcome, kernel_verdicts},
    },
    source::SourceMap,
    type_checking::standard_environments,
};

fn compare(body: &str, expected: &[&str]) {
    compare_with_prelude("", body, expected);
}

fn compare_with_prelude(prelude: &str, body: &str, expected: &[&str]) {
    let source = format!(
        "{prelude}class R(val n: Int)\n\
         fun pred(x: Int): Boolean = true\n\
         fun take(own x: R) {{}}\n\
         fun f(a: R, own c: R, flag: Boolean): borrow Int from a {{ {body} }}\n"
    );
    let mut sources = SourceMap::new();
    let user = sources.add_source("case.ko", source).unwrap();
    let (environment, types) = standard_environments();
    let snapshot = analyze_unit_names(
        sources,
        vec![UnitSourceDescriptor::memory_document(user)],
        environment,
    )
    .unwrap();
    let typed = host::checked_types(&snapshot, &types).unwrap();
    let sources = snapshot.sources();
    let inputs = snapshot.inputs();
    let names = snapshot.validated_names().unwrap();
    let shadow = kernel_verdicts(sources, &inputs, names.names(), &typed, &[user]);
    let basic;
    let constant;
    let owned = match typed.validate() {
        Ok(typed) => {
            basic =
                check_compilation_unit_ownership(sources, &inputs, names, &types, &typed).unwrap();
            &basic
        }
        Err(typed) => {
            constant = check_compilation_unit_constant_ownership(
                sources,
                &inputs,
                names,
                &types,
                &typed.validate_constants().unwrap(),
            )
            .unwrap();
            constant.ownership()
        }
    };
    let diagnostics = owned.diagnostics();
    let codes: Vec<_> = diagnostics.iter().map(|d| d.code().to_string()).collect();
    assert_eq!(codes, expected, "{body}: {diagnostics:?}");
    // 多诊断例同时存在来源错误和本轮流错误，限定内核首错必须匹配后者。
    let required = diagnostics.last().map_or(&[][..], std::slice::from_ref);
    let f = shadow
        .compare(required)
        .into_iter()
        .find(|f| f.name == "f")
        .unwrap();
    assert_eq!(
        f.outcome,
        ShadowOutcome::Agree {
            rejected: !expected.is_empty()
        },
        "{body}"
    );
}

#[test]
fn exhausted_when_skips_later_selectors_and_else() {
    compare(
        "when (flag) { true -> {}; false -> {}; else -> { return c.n } }; return a.n",
        &[],
    );
    compare(
        "when (flag) { true, false, pred(return c.n) -> {} }; return a.n",
        &[],
    );
}

#[test]
fn exhausted_when_only_continues_from_live_arm_tails() {
    compare(
        "when (flag) { true -> { return a.n }; false -> { return a.n } }; return c.n",
        &[],
    );
    compare(
        "when (flag) { true -> { return a.n }; false -> {} }; return c.n",
        &["L0162"],
    );
    compare(
        "when (flag) { true -> { return a.n } }; return c.n",
        &["L0162"],
    );
}

#[test]
fn selector_exit_cannot_erase_an_earlier_match_or_a_read() {
    compare(
        "when (flag) { true, pred(return a.n) -> { return c.n } }; return a.n",
        &["L0162"],
    );
    compare(
        "take(c); when (flag) { true, pred(c.n), false -> {} }; return a.n",
        &["L0131"],
    );
}

#[test]
fn short_circuit_exit_leaves_only_the_bypass_outcome() {
    for body in [
        "if (flag && pred(return a.n)) { return c.n }; return a.n",
        "if (flag || pred(return a.n)) { return a.n } else { return c.n }",
        "when { flag && pred(return a.n) -> { return c.n } }; return a.n",
        "when { flag || pred(return a.n) -> { return a.n }; else -> { return c.n } }",
    ] {
        compare(body, &[]);
    }
}

#[test]
fn short_circuit_keeps_live_returns_and_condition_effects() {
    for body in [
        "if (flag && pred(return c.n)) {}; return a.n",
        "if (flag && pred(return a.n)) {} else { return c.n }; return a.n",
        "if (flag || pred(return a.n)) { return c.n }; return a.n",
        "if (false) { return c.n }; return a.n",
        "borrow val x = a; if (if (true) { return a.n } else false) { return c.n }; return a.n",
        // 有 subject 比较的是相等性，选择器正常返回 false 也能匹配。
        "when (flag) { flag && pred(return a.n) -> { return c.n } }; return a.n",
    ] {
        compare(body, &["L0162"]);
    }
    compare(
        "take(c); if (pred(c.n) && pred(return a.n)) {}; return a.n",
        &["L0131"],
    );
    // 常量单元的独立短路计划不授权把 if 结果裁成单臂。
    compare_with_prelude(
        "const val OFF = false\n",
        "if (flag && pred(return a.n)) { return c.n }; return a.n",
        &["L0162"],
    );
}

#[test]
fn while_respects_the_same_normal_condition_outcomes() {
    compare(
        "while (flag && pred(return a.n)) { return c.n }; return a.n",
        &[],
    );
    compare(
        "while (flag || pred(return a.n)) { return a.n }; return c.n",
        &[],
    );
    compare(
        "while (flag || pred(return a.n)) { break }; return c.n",
        &["L0162"],
    );
    compare(
        "while (flag || pred(return a.n)) { take(c) }; return a.n",
        &["L0131"],
    );
}

#[test]
fn while_without_an_entering_outcome_keeps_any_checked_condition_tail() {
    compare(
        "while (when { true -> { return a.n }; else -> false }) { return a.n }; return c.n",
        &["L0162"],
    );
    compare(
        "while (when { true -> { return a.n }; else -> false }) { return c.n }; return a.n",
        &[],
    );
}

#[test]
fn while_condition_lambda_failure_prevents_a_spurious_second_iteration() {
    // 第一例在闭包体内第二次 take(d) 报错，第二例在回边的 take(c) 报错。
    compare(
        "while (if (flag) { take(c); val g = { val d = R(2); take(d); take(d) }; true } else false) {}; return a.n",
        &["L0131"],
    );
    compare(
        "while (if (flag) { take(c); val g = { val d = R(2); take(d) }; true } else false) {}; return a.n",
        &["L0131"],
    );
}

#[test]
fn a_jump_in_the_condition_still_targets_the_outer_loop() {
    compare(
        "loop { while (flag && pred(break)) { return a.n }; return a.n }; return c.n",
        &["L0162"],
    );
    compare(
        "loop { while (flag && pred(continue)) { return c.n }; return a.n }; return c.n",
        &[],
    );
}

#[test]
fn an_origin_error_does_not_suppress_first_pass_reads_or_real_exits() {
    for body in [
        "take(c); while (flag || pred(return c.n)) {}; return a.n",
        "while (flag || pred(return c.n)) { take(c); take(c) }; return a.n",
        "while ((flag || pred(return c.n)) && flag) { take(c); continue }; pred(c.n); return a.n",
        "var d = R(1); while (if (flag) pred(return c.n) else { d = R(2); flag }) { take(d) }; take(d); return a.n",
        "while (flag || pred(return c.n)) { take(c); break }; take(c); return a.n",
        "while (if (flag) pred(return c.n) else flag) { take(c); continue }; take(c); return a.n",
        "while (flag || pred(return c.n)) { val d = R(2); while (flag) { take(d) } }; return a.n",
    ] {
        compare(body, &["L0162", "L0131"]);
    }
    compare(
        "while (flag || pred(return c.n)) { take(c); continue }; take(c); return a.n",
        &["L0162"],
    );
}

#[test]
fn a_failure_in_the_condition_lambda_prevents_replaying_an_early_return() {
    compare(
        "while (if (flag) { pred(c.n); return a.n } else { val g = { val d = R(2); take(d); take(d) }; true }) { take(c) }; return a.n",
        &["L0131"],
    );
}

#[test]
fn a_wrong_body_return_is_checked_before_the_next_iteration() {
    compare(
        "while (flag) { if (flag) { return c.n }; take(c) }; return a.n",
        &["L0162"],
    );
}

#[test]
fn only_live_origin_errors_in_the_condition_suppress_backedge_errors() {
    compare(
        "while (flag || pred(return c.n)) { take(c) }; return a.n",
        &["L0162"],
    );
    compare(
        "val d = R(2); while (flag || pred(return c.n)) { take(d) }; return a.n",
        &["L0162"],
    );
    compare(
        "val d = R(2); while (flag || pred(return a.n)) { take(d) }; return a.n",
        &["L0131"],
    );
    compare(
        "val d = R(2); while (if (flag && pred(return a.n)) pred(return c.n) else flag) { take(d) }; return a.n",
        &["L0131"],
    );
}

#[test]
fn diverging_conditions_keep_cleanup_on_the_actual_exit() {
    for body in [
        "borrow val x = a; if (pred(return a.n)) { return c.n }; return c.n",
        "if (flag) { val b = R(2); if (pred(return a.n)) { return c.n } }; return a.n",
        "borrow val x = a; if (when { true -> { return a.n }; else -> false }) { return c.n }; return a.n",
        "if (flag) { val b = R(2); while (when { true -> { return a.n }; else -> false }) { return c.n } }; return a.n",
    ] {
        compare(body, &[]);
    }
}

#[test]
fn an_unreachable_reference_does_not_extend_a_capture() {
    for body in [
        "val g = { c.n }; take(c); when (flag) { true -> {}; false -> {}; else -> { g() } }; return a.n",
        "val g = { c.n }; take(c); when (flag) { true, false, pred(g()) -> {} }; return a.n",
        "val g = { c.n }; take(c); if (flag && pred(return a.n)) { g() }; return a.n",
        "val g = { c.n }; take(c); if (flag || pred(return a.n)) { 0 } else { g() }; return a.n",
        "val g = { c.n }; take(c); when { flag && pred(return a.n) -> { g() } }; return a.n",
        "val g = { c.n }; take(c); when (flag) { pred(return a.n) -> { g() } }; return a.n",
        "var i = 0; val g = { i = i + 1 }; i = 2; while (flag && pred(return a.n)) { g() }; return a.n",
    ] {
        compare(body, &[]);
    }
    // 最后一臂的 body 仍可执行。普通借用局部沿用非直线块的作用域规则。
    for body in [
        "val g = { c.n }; take(c); when (flag) { true -> {}; false -> { g() } }; return a.n",
        "val g = { c.n }; take(c); when (flag) { true, pred(g()), false -> {} }; return a.n",
        "val g = { c.n }; take(c); when (flag) { true, pred(return a.n) -> { g() } }; return a.n",
        "val g = { c.n }; take(c); if (flag || pred(return a.n)) { g() }; return a.n",
        "var i = 0; val g = { i = i + 1 }; i = 2; while (flag) { g() }; return a.n",
        "val g = { c.n }; take(c); when (flag) { true, (when { true -> { return a.n }; else -> false }) -> { g() } }; return a.n",
        "borrow val k = c; take(c); when (flag) { true -> {}; false -> {}; else -> { pred(k.n) } }; return a.n",
    ] {
        compare(body, &["L0135"]);
    }
}

#[test]
fn concrete_assignment_recovery_keeps_the_same_normal_loop_exits() {
    // 赋值两侧均可能为空时须按具体路径恢复。循环内的来源错误阻止下一轮，
    // 但条件存在正常出口时，循环后仍可看到这一轮的移出。
    compare(
        "var d = R(1); while (flag || pred(return c.n)) { d = c; take(d) }; return a.n",
        &["L0162"],
    );
    compare(
        "var d = R(1); while (if (flag) pred(return c.n) else flag) { d = c; take(d); continue }; take(d); return a.n",
        &["L0162", "L0131"],
    );
}

#[test]
fn nested_when_keeps_ordinary_exits_even_when_the_selector_cannot_miss() {
    compare(
        "when (flag) { (when { true -> { return a.n }; else -> false }) -> { return c.n } }; return a.n",
        &["L0162"],
    );
    compare(
        "when (flag) { (when { true -> { return a.n }; else -> false }) -> { return a.n } }; return c.n",
        &[],
    );
}

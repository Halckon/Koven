//! CB-01 与 CB-03 的捕获和逃逸。区分影子开关下的前端对照与可执行样例。

use super::{Command, SHADOW, TestDirectory, assert_only_report_added, check_both, fs, stderr};

const RESOURCE: &str = include_str!("../fixtures/ownership-shadow/cb03_owned_sync_resource.ko");
const REUSE: &str =
    include_str!("../fixtures/ownership-shadow/cb03_owned_sync_resource_reuse_rejected.ko");

fn agreement(functions: usize) -> String {
    format!(
        "ownership-shadow: functions={functions} agree={functions} divergences=0 out_of_scope=0 frontend_unsupported=0\n"
    )
}

#[test]
fn selected_callbacks_are_compared_without_changing_the_escape_diagnostic() {
    check_capture(
        include_str!(
            "../../../../scripts/loan_kernel/phase2_replay/tests/selected_capture/cb01_selected_capture_repeat.ko"
        ),
        4,
        None,
    );
    check_capture(
        include_str!(
            "../../../../scripts/loan_kernel/phase2_replay/tests/selected_capture/cb01_selected_capture_escape_rejected.ko"
        ),
        3,
        Some(("L0137", "11:12-11:20", "9:31-9:42")),
    );
}

#[test]
fn only_a_reachable_callback_choice_can_keep_a_capture_live() {
    for first in ["emit(c)", "emit(a); emit(c)"] {
        let source = format!(
            r#"class P(val n: Int)
fun emit(p: P) {{}}
fun take(own p: P) {{}}
fun choose(left: Boolean) {{
    val a = P(1)
    val b = P(2)
    val c = P(3)
    val x: () -> Unit = {{ {first} }}
    val y: () -> Unit = {{ emit(b) }}
    take(c)
    when {{ true -> return }}
    val selected = if (left) x else y
    selected()
}}"#
        );
        let (off, on) = check_both(&source);
        let report = assert_only_report_added(&off, &on);
        assert!(off.status.success(), "{}", stderr(&off));
        assert!(
            report.starts_with(
                "ownership-shadow: functions=3 agree=2 divergences=0 out_of_scope=1 frontend_unsupported=0\n"
            ) && report.ends_with("choose out-of-scope general: unproven selected closure path\n"),
            "{report}"
        );

        // 改为可能继续的条件，同一处移出必须仍与有效的捕获冲突。
        let (off, on) = check_both(&source.replace("true ->", "left ->"));
        assert_eq!(assert_only_report_added(&off, &on), agreement(3));
        assert_eq!(off.status.code(), Some(1));
        assert!(
            stderr(&off).starts_with("error[L0135] "),
            "{}",
            stderr(&off)
        );
    }
}

#[test]
fn a_rolled_back_capture_cannot_supply_a_later_conflict_label() {
    let (off, on) = check_both(
        r#"class Payload(val marker: String)
fun emit(p: Payload) {}
fun take(own p: Payload) {}
fun view(x: Payload): borrow Payload from x = x
fun f(left: Boolean) {
    val a = Payload("a")
    val other: () -> Unit = { emit(view(a)) }
    val chosen: () -> Unit = { emit(a) }
    val selected = if (left) other else chosen
    take(a)
    selected()
}"#,
    );
    // 第一条诊断只表示前端不支持该借用。第二条的有效来源是另一个环境。
    let diagnostics = stderr(&off);
    assert_eq!(off.status.code(), Some(1));
    let lines: Vec<_> = diagnostics.lines().collect();
    assert_eq!(lines.len(), 5, "{diagnostics}");
    assert!(lines[0].starts_with("error[L0164] "), "{diagnostics}");
    assert!(lines[2].starts_with("error[L0135] "), "{diagnostics}");
    assert!(
        lines[3].ends_with("main.ko:8:37-8:38: conflicting loan starts here"),
        "{diagnostics}"
    );
    let report = assert_only_report_added(&off, &on);
    assert!(report.contains("divergences=0"), "{report}");
    assert!(report.contains(" f out-of-scope "), "{report}");
}

fn check_capture(source: &str, functions: usize, rejection: Option<(&str, &str, &str)>) {
    let (off, on) = check_both(source);
    let diagnostic = stderr(&off);
    assert_eq!(
        assert_only_report_added(&off, &on),
        agreement(functions),
        "{source}"
    );
    let Some((code, primary, origin)) = rejection else {
        assert!(off.status.success(), "{source}\n{diagnostic}");
        return;
    };
    assert_eq!(off.status.code(), Some(1), "{source}\n{diagnostic}");
    let lines: Vec<_> = diagnostic.lines().collect();
    assert_eq!(lines.len(), 2, "{diagnostic}");
    assert!(
        lines[0].starts_with(&format!("error[{code}] "))
            && lines[0].contains(&format!("main.ko:{primary}:"))
            && lines[1].starts_with("  label ")
            && lines[1].contains(&format!("main.ko:{origin}:")),
        "{diagnostic}"
    );
}

#[test]
fn owned_callback_copies_a_scalar_but_moves_the_resource_at_its_first_capture() {
    check_capture(
        include_str!("../fixtures/ownership-shadow/cb03_owned_sync_scalar.ko"),
        2,
        None,
    );
    check_capture(RESOURCE, 2, None);
    // L0131 的先前移动标签由前端给出。影子在此只核对拒绝码和完整主区间。
    check_capture(REUSE, 2, Some(("L0131", "12:22-12:27", "9:9-9:14")));
}

#[test]
fn only_a_live_loan_of_the_captured_token_conflicts_with_the_move() {
    let distinct = REUSE
        .replace(
            "val result =",
            "val other = Token(20)\n    borrow val held = other\n    val result =",
        )
        .replace("${token.value}", "${held.value}");
    check_capture(&distinct, 2, None);
    // 只交换借用来源。这里固定前端的 borrow 标签，投影中是否提供来源另作断言。
    check_capture(
        &distinct.replace("held = other", "held = token"),
        2,
        Some(("L0135", "11:9-11:14", "8:5-8:11")),
    );
}

fn run_control(source: &str, functions: usize, expected: &[u8]) {
    let directory = TestDirectory::create();
    let file = directory.0.join("main.ko");
    fs::write(&file, source).expect("source must be writable");
    let output = Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .arg("run")
        .arg(file)
        .env(SHADOW, "1")
        .output()
        .expect("kovenc run must start");
    assert!(output.status.success(), "{source}\n{}", stderr(&output));
    assert_eq!(stderr(&output), agreement(functions), "{source}");
    assert_eq!(output.stdout, expected, "{source}");
}

#[test]
fn local_move_and_shared_callback_keep_the_scalar_readable() {
    run_control(
        include_str!("../fixtures/ownership-shadow/cb03_local_move_only.ko"),
        1,
        b"21\n20\n",
    );
    run_control(
        include_str!("../fixtures/ownership-shadow/cb03_ordinary_shared.ko"),
        2,
        b"21\n20\n",
    );
}

#[test]
fn local_move_and_shared_callback_drop_the_token_once_after_the_result() {
    // 保留原 CB-03 的 Token、回调体和结果读取，仅改为两种可执行的调用方式。
    let local = RESOURCE
        .replace("fun callOnce(own body: move () -> Int): Int = body()\n", "")
        .replace(
            "val result = callOnce(move {",
            "val callback: move () -> Int = move {",
        )
        .replace("    })\n", "    }\n    val result = callback()\n");
    let shared = RESOURCE
        .replace("own body: move ", "body: ")
        .replace("callOnce(move {", "callOnce({");
    let expected = b"callback\n41\ndrop-token\n";
    run_control(&local, 1, expected);
    run_control(&shared, 2, expected);
}

//! SPEC-0960 所有权内核影子对照的真实进程验收：开关只增加 stderr 报告，不改变诊断、stdout 与
//! 退出码；关闭时输出逐字节不变。影子模式的价值在于"零行为变化地收集分歧"，任何行为变化都会让
//! 它不能在真实项目上默认试用。

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn create() -> Self {
        let path = std::env::temp_dir().join(format!(
            "koven ownership shadow cli test-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("test directory must be creatable");
        Self(path)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("owned test directory must be removable");
    }
}

const SHADOW: &str = "KOVEN_OWNERSHIP_SHADOW";

/// 写入单文件并分别在开关关闭与打开时运行 `kovenc check`。
fn check_both(text: &str) -> (Output, Output) {
    let directory = TestDirectory::create();
    let file = directory.0.join("main.ko");
    fs::write(&file, text).expect("source must be writable");
    let run = |shadow: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_kovenc"));
        command.arg("check").arg(&file).env_remove(SHADOW);
        if shadow {
            command.env(SHADOW, "1");
        }
        command.output().expect("kovenc process must start")
    };
    (run(false), run(true))
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr must be UTF-8")
}

/// 开关打开时 stderr = 影子报告 + 关闭时的原样 stderr；stdout 与退出码相同。
fn assert_only_report_added(off: &Output, on: &Output) -> String {
    assert!(
        !stderr(off).contains("ownership-shadow"),
        "switch off must not run the shadow"
    );
    assert_eq!(
        on.status.code(),
        off.status.code(),
        "exit code must not change"
    );
    assert_eq!(on.stdout, off.stdout, "stdout must not change");
    let on_err = stderr(on);
    let report: String = on_err
        .lines()
        .filter(|line| line.starts_with("ownership-shadow: "))
        .map(|line| format!("{line}\n"))
        .collect();
    assert_eq!(
        on_err.strip_prefix(&report),
        Some(stderr(off).as_str()),
        "the report must precede the unchanged diagnostics"
    );
    report
}

const PREAMBLE: &str = "class R(val n: Int)\nfun eat(own r: R) {}\n";

#[test]
fn accepted_program_reports_agreement_without_changing_the_check() {
    let (off, on) = check_both(&format!(
        "{PREAMBLE}fun pass(own r: R) {{ eat(r) }}\nfun main() {{ pass(R(1)) }}\n"
    ));
    assert!(off.status.success());
    let report = assert_only_report_added(&off, &on);
    assert_eq!(
        report,
        "ownership-shadow: functions=3 agree=3 divergences=0 out_of_scope=0 frontend_unsupported=0\n"
    );
}

#[test]
fn rejected_program_keeps_its_diagnostic_and_exit_code() {
    let (off, on) = check_both(&format!(
        "{PREAMBLE}fun twice(own r: R) {{ eat(r); eat(r) }}\nfun main() {{}}\n"
    ));
    assert!(!off.status.success());
    assert!(stderr(&off).contains("L0131"));
    let report = assert_only_report_added(&off, &on);
    // 前端与内核在同一位置拒绝：计为一致，而非分歧。
    assert!(
        report.starts_with("ownership-shadow: functions=3 agree=3 divergences=0"),
        "{report}"
    );
}

#[test]
fn cross_thread_capture_compares_transferability_at_the_move_closure() {
    let source = include_str!("../../../scripts/tests/fixtures/t1_acceptance/rc_capture.ko");
    let (off, on) = check_both(source);
    assert_eq!(off.status.code(), Some(1));
    assert!(stderr(&off).contains("L0139"));
    assert!(stderr(&off).contains(":5:39-8:6"));
    assert_eq!(
        assert_only_report_added(&off, &on),
        "ownership-shadow: functions=1 agree=1 divergences=0 out_of_scope=0 frontend_unsupported=0\n"
    );

    let transferable = source
        .replace("Rc(\"shared\")", "\"shared\"")
        .replace("shared.value", "shared");
    let (off, on) = check_both(&transferable);
    assert!(off.status.success(), "{}", stderr(&off));
    assert_eq!(
        assert_only_report_added(&off, &on),
        "ownership-shadow: functions=1 agree=1 divergences=0 out_of_scope=0 frontend_unsupported=0\n"
    );
}

fn assert_thread_errors(source: &str, functions: usize, expected: &[(&str, &str)]) {
    let (off, on) = check_both(source);
    assert_eq!(off.status.code(), Some(1));
    let ordinary = stderr(&off);
    let errors: Vec<_> = ordinary
        .lines()
        .filter(|line| line.starts_with("error["))
        .collect();
    assert_eq!(errors.len(), expected.len(), "{ordinary}");
    for (line, &(code, span)) in errors.into_iter().zip(expected) {
        assert!(line.contains(code) && line.contains(span), "{line}");
    }
    assert_eq!(
        assert_only_report_added(&off, &on),
        format!(
            "ownership-shadow: functions={functions} agree={functions} divergences=0 out_of_scope=0 frontend_unsupported=0\n"
        )
    );
}

#[test]
fn thread_delivery_checks_captures_then_the_body_at_each_nesting_level() {
    // 捕获失败时不进入体。体失败时不再检查交付。嵌套交付失败仍标记整个带括号的实参。
    assert_thread_errors(
        r#"import koven.concurrent.*

fun bodyError(): Unit {
    val shared = Rc("shared")
    val worker: Thread<Unit> = thread(move {
        println(shared.value)
        val x = "value"
        val y = x
        println(x)
        return
    })
    worker.join()
}

fun nested(): Unit {
    val outer = Rc("outer")
    val worker: Thread<Unit> = thread(move {
        println(outer.value)
        val inner = Rc("inner")
        val nested: Thread<Unit> = thread(((move {
            println(inner.value)
            return
        })))
        nested.join()
        return
    })
    worker.join()
}

fun moved(): Unit {
    val outer = Rc("outer")
    val worker: Thread<Unit> = thread(move {
        println(outer.value)
        val shared = Rc("shared")
        val taken = shared
        val nested: Thread<Unit> = thread(move {
            val x = "value"
            val y = x
            println(x)
            println(shared.value)
            return
        })
        nested.join()
        return
    })
    worker.join()
}

fun conflict(): Unit {
    val shared = Rc("shared")
    borrow val hold = shared
    val worker: Thread<Unit> = thread(move {
        val x = "value"
        val y = x
        println(x)
        println(shared.value)
        return
    })
    worker.join()
    println(hold.value)
}

fun main(): Unit {}
"#,
        5,
        &[
            ("L0131", ":9:17-9:18"),
            ("L0139", ":20:43-23:12"),
            ("L0131", ":40:21-40:27"),
            ("L0135", ":56:17-56:23"),
        ],
    );
}

#[test]
fn thread_delivery_checks_read_only_copyable_captures_by_symbol() {
    // Copyable 上界只证明可以复制。safe 的泛型捕获只在本线程使用，线程体内的同名局部遮蔽了它。
    assert_thread_errors(
        r#"import koven.concurrent.*
fun <T : Copyable> direct(own item: T) {
    val t: Thread<Unit> = thread(move { val x = item; return })
    t.join()
}
fun <T : Copyable> fromLocal(own item: T) {
    val local = item
    val t: Thread<Unit> = thread(move { val x = local; return })
    t.join()
}
fun <T : Copyable> mixed(own item: T) {
    val tag = "ok"
    val t: Thread<Unit> = thread((move { println(tag); val x = item; return }))
    t.join()
}
fun <T : Copyable> safe(own item: T) {
    val number = 1
    val kept: move () -> Unit = move { val x = item; return }
    val t: Thread<Unit> = thread(move { val item = number; val copy = item; return })
    t.join()
}
fun <T : Copyable> nested() {
    val f: (T) -> Unit = { item ->
        val t: Thread<Unit> = thread(move { val x = item; return })
        t.join()
        return
    }
}
fun main() {}
"#,
        6,
        &[
            ("L0139", ":3:34-3:63"),
            ("L0139", ":8:34-8:64"),
            ("L0139", ":13:34-13:79"),
            ("L0139", ":24:38-24:67"),
        ],
    );
}

#[test]
fn a_borrowed_move_capture_fails_before_its_body_is_checked() {
    // Borrow、Inout 和外层共享捕获都不能移入环境。普通共享捕获仍检查体内的移动。
    assert_thread_errors(
        r#"import koven.concurrent.*
fun consume(f: () -> Unit): Unit { f() }
fun borrowed(r: Rc<String>) {
    val t: Thread<Unit> = thread(move { val x = "v"; val y = x; println(x); println(r.value); return })
    t.join()
}
fun exclusive(inout r: Rc<String>) {
    val t: Thread<Unit> = thread(move { val x = "v"; val y = x; println(x); println(r.value); return })
    t.join()
}
fun nested() {
    val r = Rc("shared")
    consume({
        val t: Thread<Unit> = thread(move { val x = "v"; val y = x; println(x); println(r.value); return })
        t.join()
    })
}
fun ordinary(r: Rc<String>) {
    consume({ val x = "v"; val y = x; println(x); println(r.value) })
}
fun main() {}
"#,
        6,
        &[
            ("L0138", ":4:85-4:86"),
            ("L0138", ":8:85-8:86"),
            ("L0138", ":14:89-14:90"),
            ("L0131", ":19:47-19:48"),
        ],
    );
}

#[test]
fn type_errors_stop_before_the_comparison() {
    let (off, on) = check_both("fun main() { val x: Int = \"s\" }\n");
    assert!(!off.status.success());
    let report = assert_only_report_added(&off, &on);
    assert_eq!(
        report,
        "ownership-shadow: not compared (no ordinary ownership check ran)\n"
    );
}

#[test]
fn only_the_exact_value_one_enables_the_shadow() {
    let directory = TestDirectory::create();
    let file = directory.0.join("main.ko");
    fs::write(&file, "fun main() {}\n").expect("source must be writable");
    for value in ["0", "true", ""] {
        let output = Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .arg("check")
            .arg(&file)
            .env(SHADOW, value)
            .output()
            .expect("kovenc process must start");
        assert!(
            !stderr(&output).contains("ownership-shadow"),
            "value {value:?} must not enable the shadow"
        );
    }
}

#[test]
fn report_lists_out_of_scope_functions_in_source_order_deterministically() {
    // 名字逆字母序排列：报告须按源码位置而非名字或哈希顺序列出，才能跨运行逐行比较。
    let walk = |name: &str| format!("fun {name}(a: R, b: R): borrow R from a = b\n");
    let text = format!(
        "class R(val id: Int)\nfun look(r: R) {{}}\n{}{}fun main(): Unit {{}}\n",
        walk("zeta"),
        walk("alpha")
    );
    let (off, on) = check_both(&text);
    // 前端对两处借用返回报告 L0162；投影不证明借用返回的来源，只报告范围外，不计为分歧。
    assert!(!off.status.success());
    let report = assert_only_report_added(&off, &on);
    let reason = "out-of-scope general: borrowed result without a proven source";
    let expected = format!(
        "ownership-shadow: functions=4 agree=2 divergences=0 out_of_scope=2 frontend_unsupported=0\n\
         ownership-shadow: {path}:3:1 zeta {reason}\n\
         ownership-shadow: {path}:4:1 alpha {reason}\n",
        path = "main.ko"
    );
    // 报告带临时目录的绝对路径；只比较文件名之后的部分。
    let normalize = |report: &str| -> String {
        report
            .lines()
            .map(|line| match line.find("main.ko") {
                Some(at) => format!("ownership-shadow: {}\n", &line[at..]),
                None => format!("{line}\n"),
            })
            .collect()
    };
    let normalized = normalize(&report);
    assert_eq!(normalized, expected);
    // 再次运行得到逐字相同的报告。
    let (off_again, on_again) = check_both(&text);
    assert_eq!(
        normalize(&assert_only_report_added(&off_again, &on_again)),
        expected
    );
}

#[test]
fn a_loop_borrow_local_is_compared() {
    // Guide v0.94（SPEC-1021）：循环体内的借用局部每轮建立、按作用域退出结束，前端接受，投影同样
    // 判定并与前端一致（v0.93 下前端报 L0164，SPEC-1018 计为前端不支持）。
    let text = "class R(val id: Int)\nfun look(r: R) {}\n\
                fun walk(c: Boolean, x: R) {\n    while (c) { borrow val y = x; look(y) }\n}\n\
                fun main(): Unit {}\n";
    let (off, on) = check_both(text);
    assert!(off.status.success());
    let report = assert_only_report_added(&off, &on);
    assert_eq!(
        report,
        "ownership-shadow: functions=3 agree=3 divergences=0 out_of_scope=0 frontend_unsupported=0\n"
    );
}

#[test]
fn a_user_file_whose_path_looks_standard_is_still_compared() {
    // 单文件模式下源名就是命令行路径；按显示名排除标准源码会把这类用户文件整体漏掉，
    // 摘要显示 functions=0 而看似"无分歧"。
    let directory = TestDirectory::create();
    fs::create_dir(directory.0.join("koven-std")).expect("nested directory");
    fs::write(
        directory.0.join("koven-std/main.ko"),
        format!("{PREAMBLE}fun twice(own r: R) {{ eat(r); eat(r) }}\nfun main() {{}}\n"),
    )
    .expect("source must be writable");
    let output = Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .current_dir(&directory.0)
        .args(["check", "koven-std/main.ko"])
        .env(SHADOW, "1")
        .output()
        .expect("kovenc process must start");
    assert!(
        stderr(&output).starts_with("ownership-shadow: functions=3 agree=3 divergences=0"),
        "{}",
        stderr(&output)
    );
}

/// `kovenc test` 在测试模式下追加断言库 `koven/test/assert.ko`；它是标准源码，不得计入对照，
/// 否则报告会混入用户无法修改的函数。
#[test]
fn test_mode_excludes_the_assertion_library() {
    let directory = TestDirectory::create();
    let write = |relative: &str, text: &str| {
        let path = directory.0.join(relative);
        fs::create_dir_all(path.parent().expect("file has a parent")).expect("dir creatable");
        fs::write(path, text).expect("file writable");
    };
    write(
        "project.toml",
        "schema = \"koven.project\"\nversion = 1\n[project]\nname = \"counter\"\nlanguage-version = \"1\"\nsource-roots = [\"src\"]\ntest-roots = [\"tests\"]\n",
    );
    write(
        "src/counter/model.ko",
        "package counter\ninternal fun count(): Int = 7\n",
    );
    write(
        "tests/counter/sample.ko",
        "package counter\nfun testCount(): Unit { println(\"${count()}\") }\n",
    );
    let run = |shadow: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_kovenc"));
        command
            .args(["test", "--list", "--project"])
            .arg(directory.0.join("project.toml"))
            .env_remove(SHADOW);
        if shadow {
            command.env(SHADOW, "1");
        }
        command.output().expect("kovenc process must start")
    };
    let report = assert_only_report_added(&run(false), &run(true));
    assert!(
        report.starts_with("ownership-shadow: functions=2 agree=2 divergences=0"),
        "{report}"
    );
}

/// 非测试模式不追加断言库：用户源码根下逐字复制的 `koven/test/assert.ko` 是用户源码，
/// 必须参与对照，不得因与断言库同名同文而被静默排除。
#[test]
fn check_mode_compares_a_user_copy_of_the_assertion_library() {
    // 源码根名与宿主标准 root 同名时，也不得按同 root 误判为标准源码。
    for root in ["src", "koven-std"] {
        compare_user_copy_of_the_assertion_library(root);
    }
}

fn compare_user_copy_of_the_assertion_library(root: &str) {
    let directory = TestDirectory::create();
    let write = |relative: &str, text: &str| {
        let path = directory.0.join(relative);
        fs::create_dir_all(path.parent().expect("file has a parent")).expect("dir creatable");
        fs::write(path, text).expect("file writable");
    };
    write(
        "project.toml",
        &format!(
            "schema = \"koven.project\"\nversion = 1\n[project]\nname = \"app\"\nlanguage-version = \"1\"\nsource-roots = [\"{root}\"]\n"
        ),
    );
    write(
        &format!("{root}/app/main.ko"),
        "package app\nfun main() {}\n",
    );
    write(
        &format!("{root}/koven/test/assert.ko"),
        include_str!("../../lang-std/koven/test/assert.ko"),
    );
    let run = |shadow: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_kovenc"));
        command
            .args(["check", "--project"])
            .arg(directory.0.join("project.toml"))
            .env_remove(SHADOW);
        if shadow {
            command.env(SHADOW, "1");
        }
        command.output().expect("kovenc process must start")
    };
    let report = assert_only_report_added(&run(false), &run(true));
    assert!(
        report.starts_with("ownership-shadow: functions=15 "),
        "{root}: {report}"
    );
}

/// The real CI-source fixtures must stay covered, not merely become out of
/// scope. The report lists only non-agreements; neither `work` may appear.
#[test]
fn direct_active_result_initializer_agrees_in_if_and_when() {
    for fixture in [
        include_str!("../../lang-codegen/tests/fixtures/joined_local_result.ko"),
        include_str!("../../lang-codegen/tests/fixtures/tail_result_if_close.ko"),
    ] {
        let (off, on) = check_both(fixture);
        assert!(off.status.success(), "{}", stderr(&off));
        let report = assert_only_report_added(&off, &on);
        let summary = report.lines().next().expect("shadow summary");
        assert!(
            summary.starts_with("ownership-shadow: functions=3 ")
                && summary.contains(" divergences=0 ")
                && summary.ends_with(" frontend_unsupported=0"),
            "{report}"
        );
        // The three top-level functions are make/work/main. The renderer
        // lists every out-of-scope function (but not FrontendUnsupported).
        assert!(
            !report.lines().skip(1).any(|line| line.contains(" work ")),
            "{report}"
        );
    }
}

const ENUM_CASE_PREAMBLE: &str = "
class R(val n: Int)
class Holder(val item: R)
enum class Msg { Duo(a: R, b: R, count: Int), Nested(h: Holder), Empty }
fun observe(x: R): Unit {}
fun observeMsg(x: Msg): Unit {}
fun main(): Unit {}
";

/// Verify the projected function agrees, including the diagnostic's primary
/// position where applicable. A quiet unsupported or out-of-scope result is
/// not enough for these cases.
fn assert_case_initializer_agrees(body: &str, error: Option<&str>) {
    let source = format!("{ENUM_CASE_PREAMBLE}{body}");
    let (off, on) = check_both(&source);
    let ordinary = stderr(&off);
    match error {
        Some(code) => {
            assert_eq!(off.status.code(), Some(1), "{body}\n{ordinary}");
            assert!(ordinary.contains(code), "{body}\n{ordinary}");
        }
        None => assert!(off.status.success(), "{body}\n{ordinary}"),
    }
    let report = assert_only_report_added(&off, &on);
    assert_eq!(
        report,
        "ownership-shadow: functions=4 agree=4 divergences=0 out_of_scope=0 frontend_unsupported=0\n",
        "{body}"
    );
}

#[test]
fn active_case_initializer_moves_the_carrier_and_checks_peer_loans() {
    for (body, code) in [
        (
            "fun probe(own m: Msg): Unit {
                if (m is Msg.Duo) { val first = m.a; val again = m.b }
            }",
            "L0131",
        ),
        (
            "fun probe(own m: Msg): Unit {
                if (m is Msg.Duo) { val first = m.a }
                observeMsg(m)
            }",
            "L0131",
        ),
        (
            "fun probe(own m: Msg): Unit {
                if (m is Msg.Duo) {
                    borrow val peer: R = m.b
                    val taken = m.a
                    observe(peer)
                }
            }",
            "L0135",
        ),
    ] {
        assert_case_initializer_agrees(body, Some(code));
    }
}

#[test]
fn active_case_initializers_do_not_authorize_other_place_moves() {
    for (body, code) in [
        (
            "fun probe(own h: Holder): Unit { val item = h.item }",
            "L0132",
        ),
        (
            "fun probe(own m: Msg): Unit {
                if (m is Msg.Nested) { val item = m.h.item }
            }",
            "L0132",
        ),
        (
            "fun probe(m: Msg): Unit {
                if (m is Msg.Duo) { val item = m.a }
            }",
            "L0133",
        ),
        (
            "fun probe(inout m: Msg): Unit {
                if (m is Msg.Duo) { val item = m.a }
            }",
            "L0133",
        ),
    ] {
        assert_case_initializer_agrees(body, Some(code));
    }
    assert_case_initializer_agrees(
        "fun probe(own m: Msg): Unit {
            if (m is Msg.Duo) { val count = m.count }
            observeMsg(m)
        }",
        None,
    );
}

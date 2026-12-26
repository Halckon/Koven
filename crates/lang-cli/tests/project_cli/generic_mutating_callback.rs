//! Generic callback specialization must not turn an exclusive loan into a value.
use super::{OsStr, TestProject, run};

fn run_both(name: &str, helper: &str, entry: &str) -> [std::process::Output; 2] {
    let project = TestProject::create(name);
    let manifest = project.manifest(&["src"]);
    project.write("single.ko", &format!("{helper}\n{entry}"));
    project.write("src/app/Visit.ko", &format!("package app\n{helper}"));
    project.write("src/app/Main.ko", &format!("package app\n{entry}"));
    let single = project.join("single.ko");
    [
        run([OsStr::new("run"), single.as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]),
    ]
}

#[test]
fn generic_mutating_callback_writes_back_per_site() {
    let helper =
        "fun <T> visit(xs: List<T>, action: (T) -> Unit): Unit { for (x in xs) { action(x) } }";
    let entry = r#"fun main(): Unit {
        var sum = 0
        var other = 3
        visit(listOf(1, 2, 3)) { x -> sum = sum + x }
        visit(listOf(4, 5)) { x -> other = other + x }
        println("${sum} ${other}")
    }"#;
    for result in run_both("generic-mutating-callback", helper, entry) {
        assert!(result.status.success(), "{result:?}");
        assert_eq!(result.stdout, b"6 12\n");
        assert!(result.stderr.is_empty(), "{result:?}");
    }
}

#[test]
fn generic_mutating_callback_rejects_owned_delivery() {
    let helper = "fun <T> take(x: T, own action: (T) -> Unit): Unit { action(x) }";
    let entry = "fun main(): Unit { var sum = 0; take(1) { x -> sum = sum + x } }";
    for result in run_both("generic-mutating-callback-escape", helper, entry) {
        assert!(!result.status.success(), "{result:?}");
        assert!(
            String::from_utf8_lossy(&result.stderr).contains("L0137"),
            "{result:?}"
        );
    }
}

// The original selected-capture sources already have frontend/shadow receipts.
// Keep the native/Project behavior and rejection evidence separate.
const CB01_REPEAT: &str = include_str!(
    "../../../../scripts/loan_kernel/phase2_replay/tests/selected_capture/cb01_selected_capture_repeat.ko"
);
const CB01_ESCAPE: &str = include_str!(
    "../../../../scripts/loan_kernel/phase2_replay/tests/selected_capture/cb01_selected_capture_escape_rejected.ko"
);

fn run_cb01(name: &str, source: &str) -> [std::process::Output; 2] {
    let (helper, body) = source
        .split_once("\nfun main(): Unit")
        .expect("the original fixture has one main");
    let entry = format!("fun main(): Unit{body}");
    assert_eq!(format!("{helper}\n{entry}"), source);
    run_both(name, helper, &entry)
}

#[test]
fn ordinary_selected_callback_executes_zero_one_and_two_calls_per_arm() {
    for output in run_cb01("cb01-selected-repeat", CB01_REPEAT) {
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            output.stdout,
            b"start 0\nowners left/right\nstart 0\nowners left/right\nstart 1\nleft\nowners left/right\nstart 1\nright\nowners left/right\nstart 2\nleft\nleft\nowners left/right\nstart 2\nright\nright\nowners left/right\n"
        );
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}

#[test]
fn callback_first_selected_callback_executes_zero_one_and_two_calls_per_arm() {
    let source = CB01_REPEAT
        .replace(
            "fun invoke(times: Int, action: () -> Unit)",
            "fun invoke(action: () -> Unit, times: Int)",
        )
        .replace("invoke(times, selected)", "invoke(selected, times)");
    assert_ne!(source, CB01_REPEAT);
    for output in run_cb01("cb01-callback-first", &source) {
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            output.stdout,
            b"start 0\nowners left/right\nstart 0\nowners left/right\nstart 1\nleft\nowners left/right\nstart 1\nright\nowners left/right\nstart 2\nleft\nleft\nowners left/right\nstart 2\nright\nright\nowners left/right\n"
        );
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}

#[test]
fn ordinary_selected_callback_escape_keeps_the_original_diagnostic() {
    for output in run_cb01("cb01-selected-escape", CB01_ESCAPE) {
        assert!(!output.status.success(), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("L0137"),
            "{output:?}"
        );
    }
}

// A repeated invocation inside one callee is distinct from borrowing the same
// prebound selected holder at two ordinary synchronous caller sites.
fn cb01_two_sync_sites() -> String {
    let first = "    invoke(times, selected)\n";
    assert_eq!(CB01_REPEAT.matches(first).count(), 1);
    let source = CB01_REPEAT.replace(
        first,
        "    invoke(times, selected)\n    println(\"between\")\n    invoke(2, selected)\n",
    );
    let (prefix, _) = source.split_once("\nfun main(): Unit").unwrap();
    format!("{prefix}\nfun main(): Unit {{\n    probe(true, 1)\n    probe(false, 0)\n}}\n")
}

#[test]
fn prebound_selected_callback_reused_at_two_synchronous_call_sites() {
    let source = cb01_two_sync_sites();
    for output in run_cb01("cb01-two-sync-sites", &source) {
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            output.stdout,
            b"start 1\nleft\nbetween\nleft\nleft\nowners left/right\nstart 0\nbetween\nright\nright\nowners left/right\n"
        );
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}

#[test]
fn prebound_selected_callback_rejects_consumption_between_synchronous_sites() {
    let positive = cb01_two_sync_sites();
    let owners = "    println(\"owners ${a.marker}/${b.marker}\")\n";
    assert_eq!(positive.matches(owners).count(), 1);
    let source = positive.replace(owners, "");
    let marker = "    println(\"between\")\n";
    assert_eq!(source.matches(marker).count(), 1);
    for root in ["a", "b"] {
        // No post-move owner read: the captured root must stay live solely
        // because the next synchronous Borrow of selected has not happened.
        let negative = format!(
            "fun take(own p: Payload): Unit {{}}\n{}",
            source.replace(marker, &format!("{marker}    take({root})\n"))
        );
        for output in run_cb01(&format!("cb01-live-between-{root}"), &negative) {
            assert!(!output.status.success(), "{output:?}");
            assert!(output.stdout.is_empty(), "{output:?}");
            assert!(
                String::from_utf8_lossy(&output.stderr).contains("L0135"),
                "{output:?}"
            );
        }
    }
}

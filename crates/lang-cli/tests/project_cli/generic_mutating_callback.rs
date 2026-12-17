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

//! Ordinary single-file and project Result.Err nominal field reads.
use super::{OsStr, TestProject, run};

const TYPES: &str = r#"
class Failure(val code: Int)
fun result(ok: Boolean): Result<Int, Failure> {
    if (ok) { return Ok(17) }
    return Err(Failure(42))
}
"#;
const MAIN: &str = r#"
fun read(ok: Boolean): Int {
    val r = result(ok)
    return when (r) {
        is Ok -> r.success
        is Err -> r.error.code
    }
}
fun main(): Unit {
    val good = read(true)
    val bad = read(false)
    if (good != 17 || bad != 42) { error("wrong active Result payload") }
    println("ok")
}
"#;

fn run_both(name: &str, source: &str) -> [std::process::Output; 2] {
    let project = TestProject::create(name);
    let manifest = project.manifest(&["src"]);
    project.write("single.ko", &format!("{TYPES}\n{source}"));
    project.write("src/app/ResultSource.ko", &format!("package app\n{TYPES}"));
    project.write("src/app/Main.ko", &format!("package app\n{source}"));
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
fn result_error_field_reads_only_the_active_case_in_both_entry_modes() {
    for output in run_both("active-result-error-field", MAIN) {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(output.stdout, b"ok\n");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}

#[test]
fn result_error_field_is_rejected_in_the_ok_case_in_both_entry_modes() {
    let wrong = MAIN.replace("is Ok -> r.success", "is Ok -> r.error.code");
    for output in run_both("inactive-result-error-field", &wrong) {
        assert!(!output.status.success(), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("L0165"), "{stderr}");
    }
}

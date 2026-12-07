//! SPEC-0890：调用实参内的未知成员只在 final admission 报 L0080。函数体已有其他诊断时，
//! CLI 仍须报出该根因，否则用户只看到级联或无关诊断而找不到真正的错误位置。
use super::{OsStr, TestDirectory, fs, run};

/// `check` 单文件，返回 (退出码, stderr)。
fn check(text: &str) -> (Option<i32>, String) {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(&source, text).unwrap();
    let output = run([OsStr::new("check"), source.as_os_str()]);
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn deferred_member_root_cause_survives_unrelated_body_error() {
    let (code, stderr) = check(
        "fun pick(n: Int): Int = n\nfun main(): Unit {\n    val value = pick(\"ab\".nope())\n    val y: String = 5\n}\n",
    );
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("error[L0080]"), "{stderr}");
    assert!(stderr.contains("error[L0084]"), "{stderr}");
}

#[test]
fn deferred_member_root_cause_survives_case_test_cascade() {
    let (code, stderr) = check(
        "fun pick(n: Int): Result<String, String> = Ok(\"x\")\nfun main(): Unit {\n    val value = pick(\"ab\".nope())\n    if (value is Ok) { println(\"ok\") }\n}\n",
    );
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("error[L0080]"), "{stderr}");
}

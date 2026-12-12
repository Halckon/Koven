//! The ordinary entry executes both unused Result initializers exactly once.
use super::{OsStr, TestProject, run};

#[test]
fn c5_unused_result_local_preserves_both_calls_in_both_entry_modes() {
    const PROVIDER: &str =
        include_str!("../../../lang-codegen/tests/fixtures/c5_unused_result_local/provider.ko");
    const CALLER: &str =
        include_str!("../../../lang-codegen/tests/fixtures/c5_unused_result_local/caller.ko");
    let project = TestProject::create("c5-unused-result-local");
    let manifest = project.manifest(&["src"]);
    let single = project.join("single.ko");
    project.write("single.ko", &format!("{PROVIDER}\n{CALLER}"));
    project.write("src/app/Provider.ko", &format!("package app\n{PROVIDER}"));
    project.write("src/app/Main.ko", &format!("package app\n{CALLER}"));
    for output in [
        run([OsStr::new("run"), single.as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]),
    ] {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(output.stdout, b"ok\nerr\n");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}

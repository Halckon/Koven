use super::*;
use std::path::Path;

#[test]
fn log_audit_example_lists_filters_and_runs_from_outside_the_project() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let run = |format: &[&str], args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .current_dir(crate_dir)
            .args(format)
            .args([
                "test",
                "--project",
                "tests/fixtures/kovenc-test/project.toml",
            ])
            .args(args)
            .output()
            .unwrap()
    };
    let human = run(&[], &[]);
    assert_eq!(human.status.code(), Some(0), "{human:?}");
    assert!(human.stderr.is_empty(), "{human:?}");
    let output = String::from_utf8(human.stdout).unwrap();
    assert!(output.contains("test audit.testEmptyLog ... ok"));
    assert!(output.contains("test audit.testLogFile ... ok"));
    assert!(output.contains("2 passed; 0 failed; 0 not run; 0 filtered out"));

    let json = &["--message-format=json"];
    let listed = events(&run(json, &["--list"]), 0);
    assert_eq!(listed.len(), 3);
    for (row, name, line) in [
        (&listed[0], "audit.testEmptyLog", 7),
        (&listed[1], "audit.testLogFile", 11),
    ] {
        assert_eq!(row["event"], "listed");
        assert_eq!(row["name"], name);
        assert_eq!(
            row["location"],
            serde_json::json!({"path":"tests/audit/count_test.ko", "line":line, "column":5})
        );
    }
    assert_eq!(listed[2]["status"], "listed");
    assert_eq!(listed[2]["not_run"], 2);

    let filtered = events(&run(json, &["--filter", "LogFile"]), 0);
    assert_eq!(filtered.len(), 2);
    assert_eq!(filtered[0]["name"], listed[1]["name"]);
    assert_eq!(filtered[0]["location"], listed[1]["location"]);
    assert_eq!(filtered[0]["outcome"], "passed");
    assert_eq!(filtered[1]["status"], "passed");
    assert_eq!(filtered[1]["passed"], 1);
    assert_eq!(filtered[1]["filtered_out"], 1);
}

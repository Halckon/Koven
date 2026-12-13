//! A single project exercises the production entry and its internal aggregation tests.
use std::{path::Path, process::Command};

#[test]
fn log_stats_reports_counts_and_propagates_read_failures() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/log-stats");
    let mixed = "data/mixed.txt";
    assert!(!std::fs::read(root.join(mixed)).unwrap().ends_with(b"\n"));
    for (input, code, stdout, stderr) in [
        (mixed, 0, "INFO 2\nWARN 1\nERROR 3\n", ""),
        ("data/empty.txt", 0, "INFO 0\nWARN 0\nERROR 0\n", ""),
        (
            "data/missing.txt",
            1,
            "",
            "error: cannot read data/missing.txt\n",
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .current_dir(&root)
            .args([
                "run",
                "--project",
                "project.toml",
                "--entry",
                "logs.main",
                "--",
                input,
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code), "{input}: {output:?}");
        assert_eq!(output.stdout, stdout.as_bytes(), "{input}: {output:?}");
        assert_eq!(output.stderr, stderr.as_bytes(), "{input}: {output:?}");
    }

    let suite = Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .current_dir(root)
        .args(["test", "--project", "project.toml"])
        .output()
        .unwrap();
    assert!(suite.status.success(), "{suite:?}");
    assert!(suite.stderr.is_empty(), "{suite:?}");
    let report = String::from_utf8(suite.stdout).unwrap();
    assert!(
        report.contains("test logs.testUnknownLevel ... ok"),
        "{report}"
    );
    assert!(
        report.contains("test logs.testAggregate ... ok"),
        "{report}"
    );
}

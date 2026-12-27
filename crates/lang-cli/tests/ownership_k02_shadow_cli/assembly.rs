//! SPEC-1465：样本内容保持原样，区分装入失败、未比较、无跟踪槽和已核对清理。
use super::{TempDir, assert_only_k02_report_added, check_in, fs, stderr};

fn check(dir: &TempDir, args: &[&str], status: i32, diagnostics: &str) -> String {
    let (off, on) = check_in(dir, args);
    assert_eq!(off.status.code(), Some(status), "{off:?}");
    assert!(off.stdout.is_empty());
    assert_eq!(stderr(&off), diagnostics);
    assert_only_k02_report_added(&off, &on)
}

#[test]
fn enum_package_needs_its_logical_path_but_has_no_tracked_roots() {
    let dir = TempDir::create();
    let single = dir.0.join("two_instances.ko");
    fs::write(
        &single,
        include_bytes!(
            "../../../lang-codegen/tests/fixtures/unit-generic-enum-0321/two_instances.ko"
        ),
    )
    .unwrap();
    let report = check(
        &dir,
        &["two_instances.ko"],
        1,
        "error[L0146] two_instances.ko:1:1-1:13: package declaration does not match logical source path\n",
    );
    assert!(report.is_empty(), "{report}");

    let path = "test/two-instances.ko";
    fs::create_dir(dir.0.join("test")).unwrap();
    fs::rename(single, dir.0.join(path)).unwrap();
    let report = check(&dir, &[path, "--source-root", "."], 0, "");
    let mut lines = report.lines();
    assert_eq!(
        lines.next(),
        Some(
            "ownership-shadow-k02: functions=9 agree_diag=0 agree_cleanup=0 without_unit_drops=0 divergences=0 out_of_scope=9 frontend_unsupported=0"
        )
    );
    for (line, name) in [
        (3, "ints"),
        (4, "longs"),
        (5, "emptyInts"),
        (6, "emptyLongs"),
        (7, "readInt"),
        (11, "readLong"),
        (15, "intTag"),
        (16, "longTag"),
        (17, "entry"),
    ] {
        assert_eq!(
            lines.next().unwrap(),
            format!(
                "ownership-shadow-k02: {path}:{line}:1 {name} out-of-scope k02: no tracked move-only locals"
            )
        );
    }
    assert_eq!(lines.next(), None);
}

#[test]
fn borrowed_receiver_needs_its_provider_before_three_functions_can_compare_cleanup() {
    let dir = TempDir::create();
    fs::create_dir(dir.0.join("src")).unwrap();
    fs::write(
        dir.0.join("src/Main.ko"),
        include_bytes!("../../../lang-codegen/tests/fixtures/net0_c5/borrowed_receiver_caller.ko"),
    )
    .unwrap();
    let report = check(
        &dir,
        &["src/Main.ko"],
        1,
        "error[L0080] src/Main.ko:1:20-1:29: unresolved name\n\
         error[L0080] src/Main.ko:2:25-2:34: unresolved name\n\
         error[L0080] src/Main.ko:4:18-4:22: unresolved name\n",
    );
    assert_eq!(
        report,
        "ownership-shadow-k02: not compared (no ordinary ownership check ran)\n"
    );

    fs::write(dir.0.join("project.toml"),
        "schema = \"koven.project\"\nversion = 1\n[project]\nname = \"k02\"\nlanguage-version = \"1\"\nsource-roots = [\"src\"]\n"
    ).unwrap();
    // 两份 fixture 都未声明包，按原字节并列放在源根下。
    fs::write(
        dir.0.join("src/Provider.ko"),
        include_bytes!(
            "../../../lang-codegen/tests/fixtures/net0_c5/borrowed_receiver_provider.ko"
        ),
    )
    .unwrap();
    let project = check(&dir, &["--project", "project.toml"], 0, "");
    assert_eq!(
        project,
        "ownership-shadow-k02: functions=4 agree_diag=0 agree_cleanup=3 without_unit_drops=0 divergences=0 out_of_scope=1 frontend_unsupported=0\n\
         ownership-shadow-k02: src/Provider.ko:7:1 open out-of-scope k02: no tracked move-only locals\n"
    );
}

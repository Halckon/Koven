//! The indexed borrow-return must survive both ordinary driver entry paths.
use super::*;

const PRODUCER: &str = r#"class Leaf(val label: String)
class Holder(val nested: Leaf, var target: Int)
fun lens(borrow xs: List<Holder>, i: Int): borrow String from xs = xs[i + i].nested.label
"#;

const CALLER: &str = r#"fun exercise(): Unit {
    val source = listOf(Holder(Leaf("kept"), 0))
    borrow val live = lens(source, 0)
    println(live)
}
"#;

const ENTRY: &str = "fun main(): Unit { exercise() }\n";

fn clean(output: Output, expected: &[u8]) {
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, expected, "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
}

#[test]
fn indexed_borrow_return_uses_ordinary_single_file_check_and_run() {
    let dir = TestProject::create("indexed-borrow-single");
    let source = dir.join("borrow.ko");
    dir.write("borrow.ko", &format!("{PRODUCER}{CALLER}"));
    clean(run([OsStr::new("check"), source.as_os_str()]), b"");

    dir.write("borrow.ko", &format!("{PRODUCER}{CALLER}{ENTRY}"));
    clean(run([OsStr::new("run"), source.as_os_str()]), b"kept\n");
}

#[test]
fn indexed_borrow_return_uses_ordinary_project_check_and_run() {
    for producer_file in ["AProducer.ko", "ZProducer.ko"] {
        let dir = TestProject::create("indexed-borrow-project");
        let manifest = dir.manifest(&["src"]);
        dir.write(
            &format!("src/app/{producer_file}"),
            &format!("package app\n{PRODUCER}"),
        );
        dir.write("src/app/Work.ko", &format!("package app\n{CALLER}"));
        clean(
            run([
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
            b"",
        );

        dir.write("src/app/Entry.ko", &format!("package app\n{ENTRY}"));
        clean(
            run([
                OsStr::new("run"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("app.main"),
            ]),
            b"kept\n",
        );
    }
}

fn build_indexed_fixture(dir: &TestProject, caller: &str, project: bool, output: &Path) -> Output {
    if project {
        let manifest = dir.manifest(&["src"]);
        dir.write("src/app/Lens.ko", &format!("package app\n{PRODUCER}"));
        dir.write(
            "src/app/Caller.ko",
            &format!("package app\n{caller}{ENTRY}"),
        );
        project_build(&manifest, "app.main", output, None)
    } else {
        dir.write("borrow.ko", &format!("{PRODUCER}{caller}{ENTRY}"));
        run([
            OsStr::new("build"),
            dir.join("borrow.ko").as_os_str(),
            OsStr::new("-o"),
            output.as_os_str(),
        ])
    }
}

#[test]
#[cfg(unix)]
fn indexed_borrow_return_checks_computed_bounds_before_normal_output() {
    use std::os::unix::process::ExitStatusExt;

    let in_bounds_operand = "lens(source, 0)";
    assert_eq!(CALLER.matches(in_bounds_operand).count(), 1);
    // The original index calculation is i + i. Operand 1 checks index 2
    // against a one-element source, without changing the proof shape.
    let caller = CALLER.replacen(in_bounds_operand, "lens(source, 1)", 1);
    for project in [false, true] {
        let dir = TestProject::create("indexed-borrow-bounds-abort");
        let executable = dir.join("app");
        clean(
            build_indexed_fixture(&dir, &caller, project, &executable),
            b"",
        );
        // Set the core-dump limit only in the child, and pass its path as
        // an operand, not as interpolated shell text.
        let output = Command::new("bash")
            .args([
                "-c",
                "ulimit -c 0 || exit 125; exec \"$1\"",
                "indexed-bounds",
            ])
            .arg(&executable)
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert_eq!(
            output.status.signal(),
            Some(6),
            "project={project}: {output:?}"
        );
        assert!(output.stdout.is_empty(), "project={project}: {output:?}");
        assert!(
            output
                .stderr
                .starts_with(b"abort: index 2 out of bounds for size 1\n"),
            "project={project}: {output:?}"
        );
    }
}

#[test]
fn indexed_borrow_return_does_not_admit_a_still_live_owner() {
    let last_use = "    println(live)\n";
    assert_eq!(CALLER.matches(last_use).count(), 1);
    // This is still a freshly constructed, immutable named List with the
    // same checked call. The later owner read precludes same-edge cleanup.
    let caller = CALLER.replacen(last_use, "    println(live)\n    val n = source.size\n", 1);
    for project in [false, true] {
        let dir = TestProject::create("indexed-borrow-owner-still-live");
        let executable = dir.join("must-not-exist");
        let output = build_indexed_fixture(&dir, &caller, project, &executable);
        assert_eq!(
            output.status.code(),
            Some(1),
            "project={project}: {output:?}"
        );
        assert!(output.stdout.is_empty(), "project={project}: {output:?}");
        let diagnostics = std::str::from_utf8(&output.stderr).unwrap();
        let file = if project {
            String::from("src/app/Lens.ko:4:")
        } else {
            format!("{}:3:", dir.join("borrow.ko").display())
        };
        let diagnostic = format!("error[L0164] {file}");
        assert!(
            diagnostics
                .lines()
                .any(|line| line.starts_with(&diagnostic)),
            "project={project}: {diagnostics}"
        );
        assert!(
            !executable.exists(),
            "project={project}: unproved unit emitted an executable"
        );
    }
}

#[test]
fn indexed_borrow_return_without_a_checked_caller_remains_a_diagnostic() {
    let dir = TestProject::create("indexed-borrow-no-caller");
    let source = dir.join("borrow.ko");
    let executable = dir.join("must-not-exist");
    // A well-typed declaration is not evidence that its result was
    // transported and retired by a real caller. The unrelated entry cannot
    // authorize this currently bounded indexed-borrow route.
    dir.write("borrow.ko", &format!("{PRODUCER}fun main(): Unit {{}}\n"));
    let output = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("error[L0164]"),
        "{output:?}"
    );
    assert!(!executable.exists(), "unproved unit emitted an executable");
}

#[test]
fn indexed_borrow_return_cannot_discharge_wrong_root_on_an_unreached_function() {
    let dir = TestProject::create("indexed-borrow-wrong-root");
    let manifest = dir.manifest(&["src"]);
    dir.write(
        "src/app/Valid.ko",
        &format!("package app\n{PRODUCER}{CALLER}{ENTRY}"),
    );
    dir.write(
        "src/app/Unreached.ko",
        r#"package app
fun wrong(borrow xs: List<Holder>, borrow other: List<Holder>, i: Int): borrow String from other =
    xs[i + i].nested.label
"#,
    );
    let output = run([
        OsStr::new("run"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("app.main"),
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let diagnostics = std::str::from_utf8(&output.stderr).unwrap();
    assert!(
        diagnostics
            .lines()
            .any(|line| line.contains("error[L0162] src/app/Unreached.ko:3:5-3:27")),
        "{diagnostics}"
    );
}

#[test]
fn indexed_borrow_return_cannot_borrow_another_producers_caller_proof() {
    // Independent, well-typed producers can share a basename, type, and
    // projection, but the sole real caller belongs to the primary producer.
    for (checked, unchecked) in [("a", "z"), ("z", "a")] {
        let dir = TestProject::create("indexed-borrow-two-producers");
        let manifest = dir.manifest(&["src"]);
        let executable = dir.join("must-not-exist");
        dir.write(
            &format!("src/{checked}/Lens.ko"),
            &format!("package {checked}\n{PRODUCER}{CALLER}{ENTRY}"),
        );
        let unsupported_file = format!("src/{unchecked}/Lens.ko");
        dir.write(
            &unsupported_file,
            &format!("package {unchecked}\n{PRODUCER}"),
        );
        let entry = format!("{checked}.main");
        let output = run([
            OsStr::new("build"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new(&entry),
            OsStr::new("-o"),
            executable.as_os_str(),
        ]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let diagnostic = format!("error[L0164] {unsupported_file}:4:");
        assert!(
            std::str::from_utf8(&output.stderr)
                .unwrap()
                .lines()
                .any(|line| line.starts_with(&diagnostic)),
            "{output:?}"
        );
        assert!(!executable.exists(), "unproved unit emitted an executable");
    }
}

#[test]
fn indexed_borrow_return_does_not_admit_units_with_unrelated_type_errors() {
    const BAD: &str = "fun unrelated(): String = 1\n";
    for project in [false, true] {
        let dir = TestProject::create("indexed-borrow-invalid-unit");
        let executable = dir.join("must-not-exist");
        let (output, expected_file) = if project {
            let manifest = dir.manifest(&["src"]);
            dir.write(
                "src/app/Valid.ko",
                &format!("package app\n{PRODUCER}{CALLER}{ENTRY}"),
            );
            dir.write("src/app/Unrelated.ko", &format!("package app\n{BAD}"));
            (
                run([
                    OsStr::new("build"),
                    OsStr::new("--project"),
                    manifest.as_os_str(),
                    OsStr::new("--entry"),
                    OsStr::new("app.main"),
                    OsStr::new("-o"),
                    executable.as_os_str(),
                ]),
                String::from("src/app/Unrelated.ko:2:27-2:28:"),
            )
        } else {
            dir.write("borrow.ko", &format!("{PRODUCER}{CALLER}{ENTRY}{BAD}"));
            (
                run([
                    OsStr::new("build"),
                    dir.join("borrow.ko").as_os_str(),
                    OsStr::new("-o"),
                    executable.as_os_str(),
                ]),
                format!("{}:10:27-10:28:", dir.join("borrow.ko").display()),
            )
        };
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let diagnostic = format!("error[L0084] {expected_file}");
        assert!(
            std::str::from_utf8(&output.stderr)
                .unwrap()
                .lines()
                .any(|line| line.starts_with(&diagnostic)),
            "{output:?}"
        );
        assert!(
            !executable.exists(),
            "rejected unit emitted a native executable"
        );
    }
}

const OWN_FORMAL_CALLER: &str = r#"fun exercise(own source: List<Holder>): Unit {
    borrow val live = lens(source, 0)
    println(live)
}
"#;

const OWN_FORMAL_ENTRY: &str = r#"fun main(): Unit {
    exercise(listOf(Holder(Leaf("kept"), 0)))
}
"#;

const SHARED_FORMAL_CALLER: &str = r#"fun exercise(borrow source: List<Holder>): Unit {
    borrow val live = lens(source, 0)
    println(live)
}
"#;

const SHARED_FORMAL_ENTRY: &str = r#"fun main(): Unit {
    val xs = listOf(Holder(Leaf("kept"), 0))
    exercise(xs)
}
"#;

fn build_formal_fixture(
    dir: &TestProject,
    caller: &str,
    entry: &str,
    project: bool,
    output: &Path,
) -> Output {
    if project {
        let manifest = dir.manifest(&["src"]);
        dir.write("src/app/Lens.ko", &format!("package app\n{PRODUCER}"));
        dir.write(
            "src/app/Caller.ko",
            &format!("package app\n{caller}{entry}"),
        );
        project_build(&manifest, "app.main", output, None)
    } else {
        dir.write("borrow.ko", &format!("{PRODUCER}{caller}{entry}"));
        run([
            OsStr::new("build"),
            dir.join("borrow.ko").as_os_str(),
            OsStr::new("-o"),
            output.as_os_str(),
        ])
    }
}

#[test]
fn indexed_borrow_return_own_formal_uses_ordinary_single_file_and_project() {
    let dir = TestProject::create("indexed-borrow-own-single");
    let source = dir.join("borrow.ko");
    dir.write("borrow.ko", &format!("{PRODUCER}{OWN_FORMAL_CALLER}"));
    clean(run([OsStr::new("check"), source.as_os_str()]), b"");

    dir.write(
        "borrow.ko",
        &format!("{PRODUCER}{OWN_FORMAL_CALLER}{OWN_FORMAL_ENTRY}"),
    );
    clean(run([OsStr::new("run"), source.as_os_str()]), b"kept\n");

    for producer_file in ["AProducer.ko", "ZProducer.ko"] {
        let dir = TestProject::create("indexed-borrow-own-project");
        let manifest = dir.manifest(&["src"]);
        dir.write(
            &format!("src/app/{producer_file}"),
            &format!("package app\n{PRODUCER}"),
        );
        dir.write(
            "src/app/Work.ko",
            &format!("package app\n{OWN_FORMAL_CALLER}"),
        );
        clean(
            run([
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
            b"",
        );
        dir.write(
            "src/app/Entry.ko",
            &format!("package app\n{OWN_FORMAL_ENTRY}"),
        );
        clean(
            run([
                OsStr::new("run"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("app.main"),
            ]),
            b"kept\n",
        );
    }
}

#[test]
#[cfg(unix)]
fn indexed_borrow_return_own_formal_checks_bounds_and_rejects_still_live_and_wrong_root() {
    use std::os::unix::process::ExitStatusExt;

    let bounds_caller = OWN_FORMAL_CALLER.replacen("lens(source, 0)", "lens(source, 1)", 1);
    for project in [false, true] {
        let dir = TestProject::create("indexed-borrow-own-bounds");
        let executable = dir.join("app");
        clean(
            build_formal_fixture(&dir, &bounds_caller, OWN_FORMAL_ENTRY, project, &executable),
            b"",
        );
        let output = Command::new("bash")
            .args([
                "-c",
                "ulimit -c 0 || exit 125; exec \"$1\"",
                "indexed-bounds",
            ])
            .arg(&executable)
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert_eq!(
            output.status.signal(),
            Some(6),
            "project={project}: {output:?}"
        );
        assert!(
            output
                .stderr
                .starts_with(b"abort: index 2 out of bounds for size 1\n"),
            "project={project}: {output:?}"
        );
    }

    let live_caller = OWN_FORMAL_CALLER.replacen(
        "    println(live)\n",
        "    println(live)\n    val n = source.size\n",
        1,
    );
    let dir = TestProject::create("indexed-borrow-own-still-live");
    let executable = dir.join("must-not-exist");
    let output = build_formal_fixture(&dir, &live_caller, OWN_FORMAL_ENTRY, false, &executable);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("error[L0164]"),
        "{output:?}"
    );
    assert!(!executable.exists());

    for (checked, unchecked) in [("a", "z"), ("z", "a")] {
        let dir = TestProject::create("indexed-borrow-own-cross-file");
        let manifest = dir.manifest(&["src"]);
        let executable = dir.join("must-not-exist");
        dir.write(
            &format!("src/{checked}/Lens.ko"),
            &format!("package {checked}\n{PRODUCER}{OWN_FORMAL_CALLER}{OWN_FORMAL_ENTRY}"),
        );
        let unsupported = format!("src/{unchecked}/Lens.ko");
        dir.write(&unsupported, &format!("package {unchecked}\n{PRODUCER}"));
        let entry = format!("{checked}.main");
        let output = run([
            OsStr::new("build"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new(&entry),
            OsStr::new("-o"),
            executable.as_os_str(),
        ]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains(&format!("error[L0164] {unsupported}:4:")),
            "{output:?}"
        );
        assert!(!executable.exists());
    }

    let dir = TestProject::create("indexed-borrow-own-wrong-root");
    let manifest = dir.manifest(&["src"]);
    dir.write(
        "src/app/Valid.ko",
        &format!("package app\n{PRODUCER}{OWN_FORMAL_CALLER}{OWN_FORMAL_ENTRY}"),
    );
    dir.write(
        "src/app/Wrong.ko",
        r#"package app
fun wrong(borrow xs: List<Holder>, borrow other: List<Holder>, i: Int): borrow String from other =
    xs[i + i].nested.label
"#,
    );
    let output = run([
        OsStr::new("run"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("app.main"),
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("error[L0162] src/app/Wrong.ko:3:5-3:27"),
        "{output:?}"
    );
}

#[test]
fn indexed_borrow_return_shared_formal_uses_ordinary_single_file_and_project() {
    let dir = TestProject::create("indexed-borrow-shared-single");
    let source = dir.join("borrow.ko");
    dir.write("borrow.ko", &format!("{PRODUCER}{SHARED_FORMAL_CALLER}"));
    clean(run([OsStr::new("check"), source.as_os_str()]), b"");

    dir.write(
        "borrow.ko",
        &format!("{PRODUCER}{SHARED_FORMAL_CALLER}{SHARED_FORMAL_ENTRY}"),
    );
    clean(run([OsStr::new("run"), source.as_os_str()]), b"kept\n");

    for producer_file in ["AProducer.ko", "ZProducer.ko"] {
        let dir = TestProject::create("indexed-borrow-shared-project");
        let manifest = dir.manifest(&["src"]);
        dir.write(
            &format!("src/app/{producer_file}"),
            &format!("package app\n{PRODUCER}"),
        );
        dir.write(
            "src/app/Work.ko",
            &format!("package app\n{SHARED_FORMAL_CALLER}"),
        );
        clean(
            run([
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
            b"",
        );
        dir.write(
            "src/app/Entry.ko",
            &format!("package app\n{SHARED_FORMAL_ENTRY}"),
        );
        clean(
            run([
                OsStr::new("run"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("app.main"),
            ]),
            b"kept\n",
        );
    }
}

#[test]
#[cfg(unix)]
fn indexed_borrow_return_shared_formal_checks_bounds_and_rejects_cross_file_and_wrong_root() {
    use std::os::unix::process::ExitStatusExt;

    let bounds_caller = SHARED_FORMAL_CALLER.replacen("lens(source, 0)", "lens(source, 1)", 1);
    for project in [false, true] {
        let dir = TestProject::create("indexed-borrow-shared-bounds");
        let executable = dir.join("app");
        clean(
            build_formal_fixture(
                &dir,
                &bounds_caller,
                SHARED_FORMAL_ENTRY,
                project,
                &executable,
            ),
            b"",
        );
        let output = Command::new("bash")
            .args([
                "-c",
                "ulimit -c 0 || exit 125; exec \"$1\"",
                "indexed-bounds",
            ])
            .arg(&executable)
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert_eq!(
            output.status.signal(),
            Some(6),
            "project={project}: {output:?}"
        );
        assert!(
            output
                .stderr
                .starts_with(b"abort: index 2 out of bounds for size 1\n"),
            "project={project}: {output:?}"
        );
    }

    for (checked, unchecked) in [("a", "z"), ("z", "a")] {
        let dir = TestProject::create("indexed-borrow-shared-cross-file");
        let manifest = dir.manifest(&["src"]);
        let executable = dir.join("must-not-exist");
        dir.write(
            &format!("src/{checked}/Lens.ko"),
            &format!("package {checked}\n{PRODUCER}{SHARED_FORMAL_CALLER}{SHARED_FORMAL_ENTRY}"),
        );
        let unsupported = format!("src/{unchecked}/Lens.ko");
        dir.write(&unsupported, &format!("package {unchecked}\n{PRODUCER}"));
        let entry = format!("{checked}.main");
        let output = run([
            OsStr::new("build"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new(&entry),
            OsStr::new("-o"),
            executable.as_os_str(),
        ]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains(&format!("error[L0164] {unsupported}:4:")),
            "{output:?}"
        );
        assert!(!executable.exists());
    }

    let dir = TestProject::create("indexed-borrow-shared-wrong-root");
    let manifest = dir.manifest(&["src"]);
    dir.write(
        "src/app/Valid.ko",
        &format!("package app\n{PRODUCER}{SHARED_FORMAL_CALLER}{SHARED_FORMAL_ENTRY}"),
    );
    dir.write(
        "src/app/Wrong.ko",
        r#"package app
fun wrong(borrow xs: List<Holder>, borrow other: List<Holder>, i: Int): borrow String from other =
    xs[i + i].nested.label
"#,
    );
    let output = run([
        OsStr::new("run"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("app.main"),
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("error[L0162] src/app/Wrong.ko:3:5-3:27"),
        "{output:?}"
    );
}

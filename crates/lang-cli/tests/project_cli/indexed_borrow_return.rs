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

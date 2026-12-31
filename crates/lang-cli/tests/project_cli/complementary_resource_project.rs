//! Project entries preserve complementary resource cleanup and call identity.
use super::*;

const MAIN_SOURCE: &str = r#"class Guard(val label: String) { deinit() { println(this.label) } }
fun sink(own item: Guard): Unit { println("consume") }
fun work(takeFirst: Boolean): Unit {
    val first = Guard("first")
    val sentinel = Guard("sentinel")
    val second = Guard("second")
    if (takeFirst) { sink(first) } else { sink(second) }
    println("join")
    return
}
fun main(): Unit {
    work(false)
    work(true)
}
"#;
const SINK_DECLARATION: &str = "fun sink(own item: Guard): Unit { println(\"consume\") }\n";

#[test]
fn project_complementary_conditional_resource_keeps_lexical_exit_order() {
    let project = TestProject::create("cf01-project");
    let manifest = project.manifest(&["src"]);
    project.write("src/Main.ko", MAIN_SOURCE);
    assert_project_cleanup(&project, &manifest, SAME_SINK_OUTPUT);
}

#[test]
fn project_complementary_conditional_resource_resolves_sibling_sink() {
    let project = TestProject::create("cf01-project-sibling-sink");
    let manifest = project.manifest(&["src"]);
    let (before, after) = MAIN_SOURCE.split_once(SINK_DECLARATION).unwrap();
    project.write("src/Main.ko", &format!("{before}{after}"));
    project.write("src/Sink.ko", SINK_DECLARATION);
    assert_project_cleanup(&project, &manifest, SAME_SINK_OUTPUT);
}

const SAME_SINK_OUTPUT: &[u8] =
    b"consume\nsecond\njoin\nsentinel\nfirst\nconsume\nfirst\njoin\nsecond\nsentinel\n";

#[test]
fn project_complementary_conditional_resource_resolves_distinct_sibling_sinks() {
    let project = TestProject::create("cf01-project-distinct-sibling-sinks");
    let manifest = project.manifest(&["src"]);
    let (before, after) = MAIN_SOURCE.split_once(SINK_DECLARATION).unwrap();
    let after = after
        .replace("sink(first)", "sinkFirst(first)")
        .replace("sink(second)", "sinkSecond(second)");
    project.write("src/Main.ko", &format!("{before}{after}"));
    project.write(
        "src/Sink.ko",
        r#"fun sinkFirst(own item: Guard): Unit { println("take first") }
fun sinkSecond(own item: Guard): Unit { println("take second") }
"#,
    );
    assert_project_cleanup(
        &project,
        &manifest,
        b"take second\nsecond\njoin\nsentinel\nfirst\ntake first\nfirst\njoin\nsecond\nsentinel\n",
    );
}

fn assert_project_cleanup(project: &TestProject, manifest: &std::path::Path, stdout: &[u8]) {
    let output = run([
        OsStr::new("run"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("main"),
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(output.stdout, stdout);
    assert_no_build_temporaries(project.path());
}

fn split_sink_caller() -> String {
    MAIN_SOURCE
        .replace(SINK_DECLARATION, "")
        .replace("sink(first)", "sinkFirst(first)")
        .replace("sink(second)", "sinkSecond(second)")
}

fn write_split_sink_sources(project: &TestProject, caller: &str) {
    project.write("src/Main.ko", caller);
    project.write(
        "src/SinkFirst.ko",
        r#"fun sinkFirst(own item: Guard): Unit { println("take first") }
"#,
    );
    project.write(
        "src/SinkSecond.ko",
        r#"fun sinkSecond(own item: Guard): Unit { println("take second") }
"#,
    );
}

#[test]
fn project_complementary_conditional_resource_resolves_split_sibling_sinks() {
    let project = TestProject::create("cf01-project-split-sibling-sinks");
    let manifest = project.manifest(&["src"]);
    write_split_sink_sources(&project, &split_sink_caller());
    assert_project_cleanup(
        &project,
        &manifest,
        b"take second\nsecond\njoin\nsentinel\nfirst\ntake first\nfirst\njoin\nsecond\nsentinel\n",
    );
}

// Exercise both orientations of the existing complementary source proof:
// one selected declaration belongs to the caller and the other to its sibling.
fn assert_mixed_source_cleanup(name: &str, local: &str, sibling: &str) {
    let project = TestProject::create(name);
    let manifest = project.manifest(&["src"]);
    let caller = split_sink_caller();
    project.write("src/Main.ko", &format!("{caller}\n{local}"));
    project.write("src/Sink.ko", sibling);
    assert_project_cleanup(
        &project,
        &manifest,
        b"take second\nsecond\njoin\nsentinel\nfirst\ntake first\nfirst\njoin\nsecond\nsentinel\n",
    );
}

const MIXED_FIRST_SINK: &str = "fun sinkFirst(own item: Guard): Unit { println(\"take first\") }\n";
const MIXED_SECOND_SINK: &str =
    "fun sinkSecond(own item: Guard): Unit { println(\"take second\") }\n";

#[test]
fn project_complementary_conditional_resource_resolves_local_first_and_sibling_second() {
    assert_mixed_source_cleanup(
        "cf01-project-local-first",
        MIXED_FIRST_SINK,
        MIXED_SECOND_SINK,
    );
}

#[test]
fn project_complementary_conditional_resource_resolves_sibling_first_and_local_second() {
    assert_mixed_source_cleanup(
        "cf01-project-local-second",
        MIXED_SECOND_SINK,
        MIXED_FIRST_SINK,
    );
}

#[test]
fn project_complementary_split_sinks_still_reject_maybe_moved_roots() {
    for reuse in ["sinkFirst(first)", "sinkSecond(second)"] {
        let project = TestProject::create("cf01-project-split-sibling-maybe-moved");
        let manifest = project.manifest(&["src"]);
        let caller = split_sink_caller().replace("println(\"join\")", reuse);
        write_split_sink_sources(&project, &caller);
        let executable = project.join("must-not-build");
        for output in [
            run([
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
            project_build(&manifest, "main", &executable, None),
        ] {
            assert!(!output.status.success(), "{output:?}");
            assert!(
                String::from_utf8_lossy(&output.stderr).contains("L0131"),
                "{output:?}"
            );
        }
        assert!(!executable.exists());
        assert_no_build_temporaries(project.path());
    }
}

#[test]
fn project_complementary_triple_does_not_admit_unrelated_source() {
    for split in [true, false] {
        let project = TestProject::create("cf01-project-unrelated-source");
        let manifest = project.manifest(&["src"]);
        let caller = split_sink_caller();
        if split {
            write_split_sink_sources(&project, &caller);
        } else {
            project.write("src/Main.ko", &caller);
            project.write(
                "src/Sink.ko",
                r#"fun sinkFirst(own item: Guard): Unit { println("take first") }
fun sinkSecond(own item: Guard): Unit { println("take second") }
"#,
            );
        }
        project.write("src/Unrelated.ko", "fun unrelated(): Unit {}");
        let executable = project.join("must-not-build");
        let output = project_build(&manifest, "main", &executable, None);
        // SPEC-1576: conditional owner drop slots handle unrelated sources cleanly.
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "{output:?}"
        );
        assert!(executable.exists());
        assert_no_build_temporaries(project.path());
    }
}

// A strictly test-only neighbor of the existing three-source complementary
// case. The original inner control and both actual sibling declarations stay
// unchanged. The additional outer disabled path retains *both* owners, so it
// cannot be assumed to have the existing two-edge complementary receipt.
fn guarded_split_sink_caller() -> String {
    let caller = split_sink_caller();
    let signature = "fun work(takeFirst: Boolean): Unit";
    let inner = "if (takeFirst) { sinkFirst(first) } else { sinkSecond(second) }";
    let calls = "work(false)\n    work(true)";
    for exact in [signature, inner, calls] {
        assert_eq!(caller.matches(exact).count(), 1);
    }
    caller
        .replacen(signature, "fun work(enabled: Boolean, takeFirst: Boolean): Unit", 1)
        .replacen(inner, &format!("if (enabled) {{ {inner} }}"), 1)
        .replacen(calls, "work(false, false)\n    work(false, true)\n    work(true, false)\n    work(true, true)", 1)
}

#[test]
fn guarded_complementary_split_siblings_keep_both_or_retire_one() {
    let project = TestProject::create("cf01-project-guarded-split-siblings");
    let manifest = project.manifest(&["src"]);
    write_split_sink_sources(&project, &guarded_split_sink_caller());
    let executable = project.join("guarded");
    // First observe the actual public check and emit paths with no alternate
    // admission. Capture real diagnostics, or, only if both succeed, execute
    // the exact emitted artifact. A rejection must remain a failed positive
    // probe rather than being relabeled as a behavioral success.
    let checked = run([
        OsStr::new("--message-format=json"),
        OsStr::new("check"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    let built = project_build(&manifest, "main", &executable, Some("json"));
    println!(
        "guarded CF-01 actual check status={:?} stdout={} stderr={}",
        checked.status,
        String::from_utf8_lossy(&checked.stdout),
        String::from_utf8_lossy(&checked.stderr),
    );
    println!(
        "guarded CF-01 actual build status={:?} stdout={} stderr={}",
        built.status,
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr),
    );
    assert_no_build_temporaries(project.path());
    if !checked.status.success() || !built.status.success() {
        assert!(
            !built.status.success(),
            "unexpected build after failed check"
        );
        assert!(
            !executable.exists(),
            "failed Project admission left an artifact"
        );
        panic!(
            "guarded CF-01 rejected by actual ordinary Project check/build; not a contract pass"
        );
    }
    assert!(executable.is_file());
    assert!(checked.stderr.is_empty(), "{checked:?}");
    assert!(built.stderr.is_empty(), "{built:?}");
    let actual = Command::new(&executable)
        .output()
        .expect("actual Project artifact runs");
    assert_eq!(actual.status.code(), Some(0), "{actual:?}");
    assert!(actual.stderr.is_empty(), "{actual:?}");
    // Both disabled combinations keep both owners. Enabled combinations each
    // consume precisely one root at its real sink before the join, with
    // the remaining lexical owners retiring in reverse declaration order.
    assert_eq!(
        actual.stdout,
        b"join\nsecond\nsentinel\nfirst\njoin\nsecond\nsentinel\nfirst\ntake second\nsecond\njoin\nsentinel\nfirst\ntake first\nfirst\njoin\nsecond\nsentinel\n",
    );
}

#[test]
fn guarded_complementary_split_siblings_do_not_restore_maybe_moved_roots() {
    let caller = guarded_split_sink_caller();
    assert_eq!(caller.matches("println(\"join\")").count(), 1);
    for (reuse, root) in [
        ("sinkFirst(first)", "first"),
        ("sinkSecond(second)", "second"),
    ] {
        let source = caller.replacen("println(\"join\")", reuse, 1);
        let injected_start = caller.find("println(\"join\")").unwrap();
        let start = (injected_start + reuse.find('(').unwrap() + 1) as u64;
        let project = TestProject::create("cf01-project-guarded-split-maybe-moved");
        let manifest = project.manifest(&["src"]);
        write_split_sink_sources(&project, &source);
        let executable = project.join("must-not-build");
        for output in [
            run([
                OsStr::new("--message-format=json"),
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
            project_build(&manifest, "main", &executable, Some("json")),
        ] {
            assert_eq!(output.status.code(), Some(1), "{output:?}");
            assert!(output.stdout.is_empty(), "{output:?}");
            assert!(
                !executable.exists(),
                "rejected guarded source emitted an artifact"
            );
            assert_no_build_temporaries(project.path());
            let stderr = String::from_utf8(output.stderr).unwrap();
            let first_error = stderr
                .lines()
                .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
                .find(|diagnostic| diagnostic["severity"] == "error")
                .unwrap_or_else(|| panic!("missing actual diagnostic: {stderr}"));
            let primary = &first_error["primary"];
            assert!(
                first_error["code"] == "L0131"
                    && primary["source"].as_str().is_some_and(|source| {
                        std::path::Path::new(source).file_name() == Some(OsStr::new("Main.ko"))
                    })
                    && primary["byte_start"].as_u64() == Some(start)
                    && primary["byte_end"].as_u64() == Some(start + root.len() as u64),
                "expected first error L0131 on actual post-join {root} at Main.ko:{start}, got {stderr}",
            );
        }
        assert!(!executable.exists());
        assert_no_build_temporaries(project.path());
    }
}

fn mirrored_split_sink_caller() -> String {
    let source = split_sink_caller();
    let mirrored = source.replace(
        "sinkFirst(first) } else { sinkSecond(second)",
        "sinkSecond(second) } else { sinkFirst(first)",
    );
    assert_ne!(source, mirrored);
    mirrored
}

#[test]
fn mirrored_complementary_split_siblings_keep_lexical_exit_order_and_move_rejection() {
    let caller = mirrored_split_sink_caller();
    let project = TestProject::create("cf01-project-mirrored-split-siblings");
    let manifest = project.manifest(&["src"]);
    write_split_sink_sources(&project, &caller);
    // false consumes the older owner; true consumes the younger owner. The
    // independent sentinel must retire in lexical order, not arm order.
    assert_project_cleanup(
        &project,
        &manifest,
        b"take first\nfirst\njoin\nsecond\nsentinel\ntake second\nsecond\njoin\nsentinel\nfirst\n",
    );
    for reuse in ["sinkFirst(first)", "sinkSecond(second)"] {
        let negative = TestProject::create("cf01-project-mirrored-split-maybe-moved");
        let manifest = negative.manifest(&["src"]);
        write_split_sink_sources(&negative, &caller.replace("println(\"join\")", reuse));
        let executable = negative.join("must-not-build");
        for output in [
            run([
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
            project_build(&manifest, "main", &executable, None),
        ] {
            assert!(!output.status.success(), "{output:?}");
            assert!(
                String::from_utf8_lossy(&output.stderr).contains("L0131"),
                "{output:?}"
            );
        }
        assert!(!executable.exists());
        assert_no_build_temporaries(negative.path());
    }
}

// Future CF-X01/X02 observations, not additional SPEC-1437 admissions.
// Reuse the exact authored guarded sibling fixture and mutate one boundary.
const GUARDED_SPLIT: &str =
    "if (enabled) { if (takeFirst) { sinkFirst(first) } else { sinkSecond(second) } }";
const EMPTY_FALSE: &str = " else {}";
const RESOURCE_FALSE: &str = " else { val branch = Guard(\"branch\"); println(\"disabled\") }";
const THIRD_FALSE: &str = " else { sinkThird(third) }";
const THIRD_ROOT: &str = "    val third = Guard(\"third\")\n";
const THIRD_SINK: &str = "fun sinkThird(own item: Guard): Unit { println(\"take third\") }\n";

fn cf_residual_caller(other: &str) -> String {
    let caller = guarded_split_sink_caller();
    assert_eq!(caller.matches(GUARDED_SPLIT).count(), 1);
    let caller = caller.replacen(GUARDED_SPLIT, &format!("{GUARDED_SPLIT}{other}"), 1);
    if other == THIRD_FALSE {
        let anchor = "    val second = Guard(\"second\")\n";
        assert_eq!(caller.matches(anchor).count(), 1);
        caller.replacen(anchor, &format!("{anchor}{THIRD_ROOT}"), 1)
    } else {
        caller
    }
}

fn write_cf_residual(project: &TestProject, caller: &str, third: bool) {
    write_split_sink_sources(project, caller);
    if third {
        project.write("src/SinkThird.ko", THIRD_SINK);
    }
}

fn observe_cf_residual(caller: &str, third: bool, expected: &[u8]) -> bool {
    let project = TestProject::create("cf-residual-probe");
    let manifest = project.manifest(&["src"]);
    write_cf_residual(&project, caller, third);
    let executable = project.join("observe");
    let checked = run([
        OsStr::new("--message-format=json"),
        OsStr::new("check"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    let built = project_build(&manifest, "main", &executable, Some("json"));
    println!("CF observation check={checked:?} build={built:?}");
    assert_no_build_temporaries(project.path());
    if !checked.status.success() || !built.status.success() {
        assert!(!built.status.success());
        assert_eq!(
            std::fs::symlink_metadata(&executable).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
        println!(
            "UNRESOLVED: actual public rejection, no executable; no Refine or native acceptance"
        );
        return false;
    }
    assert!(executable.is_file() && checked.stderr.is_empty() && built.stderr.is_empty());
    let actual = Command::new(&executable)
        .output()
        .expect("actual emitted artifact");
    assert_eq!(actual.status.code(), Some(0));
    assert!(actual.stderr.is_empty(), "{actual:?}");
    assert_eq!(actual.stdout, expected);
    println!("NATIVE-OBSERVED: exact stdout on same artifact; route not inferred");
    true
}

fn cf_residual_moved_negatives(caller: &str, third: bool) {
    let mut moves = vec![
        ("sinkFirst(first)", "first"),
        ("sinkSecond(second)", "second"),
    ];
    if third {
        moves.push(("sinkThird(third)", "third"));
    }
    let anchor = "println(\"join\")";
    assert_eq!(caller.matches(anchor).count(), 1);
    for (reuse, root) in moves {
        let start = (caller.find(anchor).unwrap() + reuse.find('(').unwrap() + 1) as u64;
        let project = TestProject::create("cf-residual-moved-negative");
        let manifest = project.manifest(&["src"]);
        write_cf_residual(&project, &caller.replacen(anchor, reuse, 1), third);
        let executable = project.join("must-not-build");
        for output in [
            run([
                OsStr::new("--message-format=json"),
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
            project_build(&manifest, "main", &executable, Some("json")),
        ] {
            assert_eq!(output.status.code(), Some(1), "{output:?}");
            assert!(output.stdout.is_empty() && !executable.exists());
            assert_no_build_temporaries(project.path());
            let stderr = String::from_utf8(output.stderr).unwrap();
            let first = stderr
                .lines()
                .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
                .find(|d| d["severity"] == "error")
                .expect("actual diagnostic");
            let point = &first["primary"];
            assert!(
                first["code"] == "L0131"
                    && point["source"]
                        .as_str()
                        .is_some_and(|path| std::path::Path::new(path).file_name()
                            == Some(OsStr::new("Main.ko")))
                    && point["byte_start"].as_u64() == Some(start)
                    && point["byte_end"].as_u64() == Some(start + root.len() as u64),
                "{stderr}"
            );
        }
    }
}

#[test]
#[ignore = "CF-X01 actual future boundary observation; not delivery admission"]
fn cf_x01_explicit_false_and_branch_local_resource_observe_actual_project() {
    let empty = cf_residual_caller(EMPTY_FALSE);
    let empty_ok = observe_cf_residual(&empty, false, b"join\nsecond\nsentinel\nfirst\njoin\nsecond\nsentinel\nfirst\ntake second\nsecond\njoin\nsentinel\nfirst\ntake first\nfirst\njoin\nsecond\nsentinel\n");
    cf_residual_moved_negatives(&empty, false);
    let branch = cf_residual_caller(RESOURCE_FALSE);
    let branch_ok = observe_cf_residual(&branch, false, b"disabled\nbranch\njoin\nsecond\nsentinel\nfirst\ndisabled\nbranch\njoin\nsecond\nsentinel\nfirst\ntake second\nsecond\njoin\nsentinel\nfirst\ntake first\nfirst\njoin\nsecond\nsentinel\n");
    cf_residual_moved_negatives(&branch, false);
    assert!(
        empty_ok && branch_ok,
        "CF-X01 native acceptance remains unresolved"
    );
}

#[test]
fn cf_x02_three_distinct_sibling_sinks_and_sentinel_require_native_project() {
    let third = cf_residual_caller(THIRD_FALSE);
    assert!(observe_cf_residual(&third, true, b"take third\nthird\njoin\nsecond\nsentinel\nfirst\ntake third\nthird\njoin\nsecond\nsentinel\nfirst\ntake second\nsecond\njoin\nthird\nsentinel\nfirst\ntake first\nfirst\njoin\nthird\nsecond\nsentinel\n"));
    cf_residual_moved_negatives(&third, true);
}

// The same exact raw bytes as the already verified opt-in same-object observer.
// Ordinary CLI regression does not enable the route-observation feature or
// reconstruct a second object to infer the route.
const CF_X03_MAIN: &str = include_str!("../../src/frozen_project_routes/cf_x03/Main.ko.in");
const CF_X03_SINK: &str = include_str!("../../src/frozen_project_routes/cf_x03/Sink.ko.in");
const CF_X03_MANIFEST: &str =
    include_str!("../../src/frozen_project_routes/cf_x03/project.toml.in");
const CF_X03_SINGLE: &str = include_str!("../../src/frozen_project_routes/cf_x03/single.ko.in");
const CF_X03_OUTPUT: &[u8] =
    include_bytes!("../../src/frozen_project_routes/cf_x03/expected.stdout.in");

fn write_cf_x03(project: &TestProject, main: &str, sink: &str) -> PathBuf {
    project.write("project.toml", CF_X03_MANIFEST);
    project.write("src/Main.ko", main);
    project.write("src/Sink.ko", sink);
    assert_eq!(
        fs::read(project.join("project.toml")).unwrap(),
        CF_X03_MANIFEST.as_bytes()
    );
    assert_eq!(
        fs::read(project.join("src/Main.ko")).unwrap(),
        main.as_bytes()
    );
    assert_eq!(
        fs::read(project.join("src/Sink.ko")).unwrap(),
        sink.as_bytes()
    );
    project.join("project.toml")
}

#[test]
fn cf_x03_factory_pair_builds_and_runs_exact_ordinary_project() {
    assert_eq!(
        (
            CF_X03_MAIN.len(),
            CF_X03_SINK.len(),
            CF_X03_MANIFEST.len(),
            CF_X03_OUTPUT.len()
        ),
        (356, 168, 115, 77)
    );
    let project = TestProject::create("cf-x03-ordinary");
    let manifest = write_cf_x03(&project, CF_X03_MAIN, CF_X03_SINK);
    let checked = run([
        OsStr::new("check"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    assert_eq!(checked.status.code(), Some(0), "{checked:?}");
    assert!(
        checked.stdout.is_empty() && checked.stderr.is_empty(),
        "{checked:?}"
    );
    let executable = project.join("program");
    let built = project_build(&manifest, "main", &executable, None);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    assert!(
        built.stdout.is_empty() && built.stderr.is_empty(),
        "{built:?}"
    );
    assert!(executable.is_file());
    let before = fs::read(&executable).unwrap();
    assert!(
        !before.is_empty(),
        "the actual build publishes an executable"
    );
    let output = Command::new(&executable)
        .current_dir(project.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(output.stdout, CF_X03_OUTPUT);
    assert_eq!(fs::read(&executable).unwrap(), before);
    assert_no_build_temporaries(project.path());
}

fn cf_x03_rejected(output: Output, expected: &str, project: &TestProject, executable: &Path) {
    assert!(!output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(expected),
        "{output:?}"
    );
    assert!(!executable.exists());
    assert!(!project.join("program.dSYM").exists());
    assert_no_build_temporaries(project.path());
}

fn cf_x03_alternate_checked(output: Output, project: &TestProject, executable: &Path) {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        output.stdout.is_empty() && output.stderr.is_empty(),
        "{output:?}"
    );
    assert!(!executable.exists());
    assert_no_build_temporaries(project.path());
}

fn cf_x03_alternate_built(output: Output, project: &TestProject, executable: &Path) {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        output.stdout.is_empty() && output.stderr.is_empty(),
        "{output:?}"
    );
    assert!(executable.is_file());
    let before = fs::read(executable).unwrap();
    assert!(!before.is_empty());
    let actual = Command::new(executable)
        .current_dir(project.path())
        .output()
        .unwrap();
    assert_eq!(actual.status.code(), Some(0), "{actual:?}");
    assert!(actual.stderr.is_empty(), "{actual:?}");
    assert_eq!(actual.stdout, CF_X03_OUTPUT);
    assert_eq!(fs::read(executable).unwrap(), before);
    assert_no_build_temporaries(project.path());
}

#[test]
fn cf_x03_factory_pair_preserves_exact_narrow_refusal_boundaries() {
    // SPEC-1576 permits the four unchanged neighboring sources through
    // independently checked conditional ownership, not the CF factory grant.
    let single = TestProject::create("cf-x03-ordinary-single");
    assert_eq!(CF_X03_SINGLE.len(), 524);
    single.write("main.ko", CF_X03_SINGLE);
    let source = single.join("main.ko");
    let exe = single.join("program");
    assert_eq!(fs::read(&source).unwrap(), CF_X03_SINGLE.as_bytes());
    cf_x03_alternate_checked(
        run([OsStr::new("check"), source.as_os_str()]),
        &single,
        &exe,
    );
    cf_x03_alternate_built(
        run([
            OsStr::new("build"),
            source.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("main"),
            OsStr::new("-o"),
            exe.as_os_str(),
        ]),
        &single,
        &exe,
    );

    let second = CF_X03_MAIN.replacen(
        "val second = Guard(\"second\")",
        "val second = makeSecond()",
        1,
    );
    assert_ne!(second, CF_X03_MAIN);
    let second_sink = format!("{CF_X03_SINK}fun makeSecond(): Guard = Guard(\"second\")\n");
    let block = CF_X03_SINK.replacen("= Guard(\"first\")", "{ return Guard(\"first\") }", 1);
    assert_ne!(block, CF_X03_SINK);
    for (label, main, sink, third, expected) in [
        (
            "cf-x03-third",
            CF_X03_MAIN.to_owned(),
            CF_X03_SINK.to_owned(),
            true,
            None,
        ),
        ("cf-x03-second-factory", second, second_sink, false, None),
        ("cf-x03-block", CF_X03_MAIN.to_owned(), block, false, None),
        (
            "cf-x03-moved-first",
            CF_X03_MAIN.replacen("println(\"join\")", "sinkFirst(first)", 1),
            CF_X03_SINK.to_owned(),
            false,
            Some("L0131"),
        ),
        (
            "cf-x03-moved-second",
            CF_X03_MAIN.replacen("println(\"join\")", "sinkSecond(second)", 1),
            CF_X03_SINK.to_owned(),
            false,
            Some("L0131"),
        ),
    ] {
        let project = TestProject::create(label);
        let manifest = write_cf_x03(&project, &main, &sink);
        if third {
            project.write("src/Unrelated.ko", "fun unrelated(): Unit {}\n");
        }
        let exe = project.join("program");
        let checked = run([
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ]);
        if let Some(expected) = expected {
            cf_x03_rejected(checked, expected, &project, &exe);
            cf_x03_rejected(
                project_build(&manifest, "main", &exe, None),
                expected,
                &project,
                &exe,
            );
        } else {
            cf_x03_alternate_checked(checked, &project, &exe);
            cf_x03_alternate_built(project_build(&manifest, "main", &exe, None), &project, &exe);
        }
    }
}

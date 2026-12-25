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
        assert!(!output.status.success(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("ownership analysis contains deferred codegen facts"),
            "{output:?}"
        );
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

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

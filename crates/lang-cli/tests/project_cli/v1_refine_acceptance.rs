//! Verify specific Refine delivery cases through both ordinary CLI entries.
use super::*;

const QUERY: &str = include_str!("../../../../conformance/programs/query_pipeline/main.ko");
const QUERY_STDOUT: &[u8] =
    include_bytes!("../../../../conformance/programs/query_pipeline/expected.txt");
const STACK: &str = include_str!("../../../../conformance/programs/linked_stack/main.ko");
const STACK_STDOUT: &[u8] =
    include_bytes!("../../../../conformance/programs/linked_stack/expected.txt");

fn assert_run(label: &str, stdout: &[u8], output: Output) {
    assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
    assert_eq!(output.stdout, stdout, "{label}: {output:?}");
    assert!(output.stderr.is_empty(), "{label}: {output:?}");
}

fn verify_both(name: &str, source: &str, stdout: &[u8]) {
    let dir = TestProject::create(name);
    dir.write("src/main.ko", source);
    let path = dir.join("src/main.ko");
    let manifest = dir.manifest(&["src"]);
    let single = dir.join("single-bin");
    let project = dir.join("project-bin");
    let built = run([
        OsStr::new("build"),
        path.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("main"),
        OsStr::new("-o"),
        single.as_os_str(),
    ]);
    assert_run("single build", b"", built);
    assert_run(
        "project build",
        b"",
        project_build(&manifest, "main", &project, None),
    );
    assert_run(
        "single execution",
        stdout,
        Command::new(single).output().unwrap(),
    );
    assert_run(
        "project execution",
        stdout,
        Command::new(project).output().unwrap(),
    );
}

#[test]
fn query_pipeline_with_named_function_value_runs_on_both_default_entries() {
    // The frozen original retains the reference syntax for the v1 integration
    // branch. Main exercises the same program and oracle with its existing
    // named function value contract, not a second function-reference route.
    let reference = "::isHigh";
    assert_eq!(QUERY.matches(reference).count(), 1);
    let accepted = QUERY.replacen(reference, "isHigh", 1);
    verify_both("query-pipeline-named-function", &accepted, QUERY_STDOUT);
}

#[test]
fn narrowed_linked_stack_runs_on_both_default_entries() {
    // Keep the frozen source and its diagnostic intact. Only the legal
    // acceptance variant uses the while-guard smart cast.
    let spelling = "val node = rest!!";
    assert_eq!(STACK.matches(spelling).count(), 1);
    let accepted = STACK.replacen(spelling, "val node = rest", 1);
    verify_both("linked-stack-narrowed", &accepted, STACK_STDOUT);
}

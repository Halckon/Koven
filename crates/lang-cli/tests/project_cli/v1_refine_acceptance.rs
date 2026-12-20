//! Verify specific Refine delivery cases through both ordinary CLI entries.
use super::*;

#[path = "v1_refine_acceptance/thin_owned_move_callback.rs"]
mod thin_owned_move_callback;

#[path = "../../../lang-codegen/tests/fixtures/v1_refine_sources.rs"]
mod v1_refine_sources;
const QUERY_STDOUT: &[u8] =
    include_bytes!("../../../../conformance/programs/query_pipeline/expected.txt");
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
fn frozen_query_pipeline_with_function_reference_runs_on_both_default_entries() {
    // The frozen original, including `::isHigh`, is the accepted program; no substitution.
    let accepted = v1_refine_sources::query_source();
    verify_both("query-pipeline-frozen", &accepted, QUERY_STDOUT);
}

#[test]
fn narrowed_linked_stack_runs_on_both_default_entries() {
    // SPEC-0910: the frozen source itself now uses the while-guard smart cast.
    let accepted = v1_refine_sources::stack_source();
    verify_both("linked-stack-narrowed", &accepted, STACK_STDOUT);
}

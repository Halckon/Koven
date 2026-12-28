//! Both entry points must use the very same compiler and project graph.
use std::path::Path;
use std::process::{Command, Output};

const KOVEN: &str = env!("CARGO_BIN_EXE_koven");
const KOVENC: &str = env!("CARGO_BIN_EXE_kovenc");

fn invoke(tool: &str, args: &[&str]) -> Output {
    Command::new(tool)
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/local-workspace"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn workspace_graph_is_the_compilers_project_graph() {
    let args = [
        "source-set",
        "--workspace",
        "project.toml",
        "--member",
        "report",
        "--graph",
    ];
    let expected = invoke(KOVENC, &args);
    assert!(expected.status.success(), "{expected:?}");
    assert!(!expected.stdout.is_empty());
    assert_eq!(invoke(KOVEN, &args), expected);
}

#[test]
fn compiler_diagnostics_and_exit_status_survive_forwarding() {
    let args = [
        "--message-format=json",
        "check",
        "--project",
        "missing/project.toml",
    ];
    let expected = invoke(KOVENC, &args);
    assert_eq!(expected.status.code(), Some(2));
    assert!(!expected.stderr.is_empty());
    assert_eq!(invoke(KOVEN, &args), expected);
}

#[test]
fn project_with_path_dependency_runs_through_both_tools() {
    let args = [
        "run",
        "--project",
        "apps/report/project.toml",
        "--entry",
        "report.main",
    ];
    let expected = invoke(KOVENC, &args);
    assert!(expected.status.success(), "{expected:?}");
    assert_eq!(expected.stdout, b"first\n");
    assert_eq!(invoke(KOVEN, &args), expected);
}

#[test]
fn missing_sibling_never_falls_back_to_a_different_toolchain() {
    let dir = std::env::temp_dir().join(format!("koven tool {}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let isolated = dir.join("koven");
    std::fs::copy(KOVEN, &isolated).unwrap();
    let output = Command::new(&isolated)
        .env("PATH", Path::new(KOVENC).parent().unwrap())
        .arg("help")
        .output()
        .unwrap();
    std::fs::remove_file(isolated).unwrap();
    std::fs::remove_dir(dir).unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("bundled kovenc"));
}

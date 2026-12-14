//! Workspace membership selects projects, while dependency edges control what each project can see.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "koven-workspace-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        fs::write(
            dir.join("project.toml"),
            "schema='koven.project'\nversion=1\n[workspace]\nmembers=['app','lib','other']\n",
        )
        .unwrap();
        Self(dir)
    }

    fn project(&self, name: &str, dependencies: &str, source: &str) {
        let folder = self.0.join(name);
        fs::create_dir_all(folder.join("src").join(name)).unwrap();
        fs::write(folder.join("project.toml"), format!("schema='koven.project'\nversion=1\n[project]\nname='{name}'\nlanguage-version='1'\nsource-roots=['src']\n{dependencies}")).unwrap();
        fs::write(
            folder.join("src").join(name).join("Main.ko"),
            format!("package {name}\n{source}\n"),
        )
        .unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap()
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn assert_code(result: &Output, expected: i32) {
    assert_eq!(
        result.status.code(),
        Some(expected),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn workspace_commands_select_independent_compilation_roots() {
    let w = Workspace::new();
    w.project(
        "app",
        "test-roots=['tests']\n[dependencies]\nlib={path='../lib'}",
        "import lib.word\nfun main(): Unit { println(word()) }",
    );
    w.project(
        "lib",
        "test-roots=['tests']",
        "public fun word(): String = \"shared\"",
    );
    // Reading either test root would fail before production compilation or graph export.
    for member in ["app", "lib"] {
        let tests = w.0.join(member).join("tests");
        fs::create_dir(&tests).unwrap();
        fs::write(tests.join("Bad.ko"), [0xff]).unwrap();
    }
    w.project(
        "other",
        "",
        "import lib.word\nfun main(): Unit { println(word()) }",
    );

    assert_code(&w.run(&["check", "--workspace", "project.toml"]), 1);
    let graph = w.run(&[
        "source-set",
        "--workspace",
        "project.toml",
        "--member",
        "app",
        "--graph",
    ]);
    assert_code(&graph, 0);
    let graph: serde_json::Value = serde_json::from_slice(&graph.stdout).unwrap();
    assert_eq!(graph["sources"].as_array().unwrap().len(), 2);
    assert_code(
        &w.run(&["check", "--workspace", "project.toml", "--member", "app"]),
        0,
    );
    assert_code(
        &w.run(&["check", "--workspace", "project.toml", "--member", "absent"]),
        2,
    );
    assert_code(
        &w.run(&[
            "build",
            "--workspace",
            "project.toml",
            "--entry",
            "app.main",
            "-o",
            "program",
        ]),
        2,
    );
    let r = w.run(&[
        "run",
        "--workspace",
        "project.toml",
        "--member",
        "app",
        "--entry",
        "app.main",
    ]);
    assert_code(&r, 0);
    assert_eq!(r.stdout, b"shared\n");
    assert_code(
        &w.run(&[
            "build",
            "--workspace",
            "project.toml",
            "--member",
            "app",
            "--entry",
            "app.main",
            "-o",
            "program",
        ]),
        0,
    );
    assert!(w.0.join(Path::new("program")).is_file());
    let blocked = w.run(&[
        "build",
        "--workspace",
        "project.toml",
        "--member",
        "app",
        "--entry",
        "app.main",
        "-o",
        "lib/tests/Generated.ko",
    ]);
    assert!(String::from_utf8_lossy(&blocked.stderr).contains("next source discovery"));
    assert!(!blocked.status.success() && !w.0.join("lib/tests/Generated.ko").exists());
}

#[test]
fn graph_protocol_preserves_owners_and_unambiguous_roots() {
    let w = Workspace::new();
    w.project("app", "[dependencies]\nlib={path='../lib'}", "");
    w.project("lib", "", "");
    let old = w.run(&["source-set", "--project", "app/project.toml"]);
    assert_code(&old, 1);
    assert!(old.stdout.is_empty());
    assert!(String::from_utf8_lossy(&old.stderr).contains("--graph"));
    let args = ["source-set", "--project", "app/project.toml", "--graph"];
    let wire = w.run(&args);
    assert_code(&wire, 0);
    assert_eq!(w.run(&args).stdout, wire.stdout);
    let graph: serde_json::Value = serde_json::from_slice(&wire.stdout).unwrap();
    assert_eq!(graph["schema"], "koven.project.source-graph");
    assert_eq!(graph["version"], 1);
    assert_eq!(graph["rootProject"], "app");
    assert_eq!(graph["projects"][0]["name"], "lib");
    assert_eq!(
        graph["projects"][1]["dependencies"],
        serde_json::json!(["lib"])
    );
    assert!(
        graph["projects"][0]["manifestUri"]
            .as_str()
            .unwrap()
            .ends_with("/lib/project.toml")
    );
    for s in graph["sources"].as_array().unwrap() {
        assert_eq!(s["root"]["project"], s["project"]);
        assert_eq!(s["root"]["path"], "src");
        assert!(s["uri"].as_str().unwrap().ends_with("/Main.ko"));
    }
    assert_eq!(graph["sources"].as_array().unwrap().len(), 2);
}

#[test]
fn workspace_graph_selects_one_project_and_only_its_dependency_closure() {
    let w = Workspace::new();
    w.project("app", "[dependencies]\nlib={path='../lib'}", "");
    w.project("lib", "", "");
    w.project("other", "", "");
    // The first project name sorts last by directory.
    fs::rename(w.0.join("app"), w.0.join("z")).unwrap();
    let workspace = "schema='koven.project'\nversion=1\n[workspace]\nmembers=['lib','other','z']\n";
    fs::write(w.0.join("project.toml"), workspace).unwrap();
    let default = ["source-set", "--workspace", "project.toml", "--graph"];
    let project_graph = |manifest: &str| {
        let result = w.run(&["source-set", "--project", manifest, "--graph"]);
        assert_code(&result, 0);
        result.stdout
    };
    let graph = w.run(&default);
    assert_code(&graph, 0);
    assert_eq!(graph.stdout, project_graph("z/project.toml"));

    fs::create_dir(w.0.join("src")).unwrap();
    fs::write(
        w.0.join("project.toml"),
        format!("{workspace}[project]\nname='root'\nlanguage-version='1'\nsource-roots=['src']\n"),
    )
    .unwrap();
    let graph = w.run(&default);
    assert_code(&graph, 0);
    assert_eq!(graph.stdout, project_graph("project.toml"));
    let selected = |member: &str| {
        w.run(&[
            "source-set",
            "--workspace",
            "project.toml",
            "--member",
            member,
            "--graph",
        ])
    };
    let graph = selected("lib");
    assert_code(&graph, 0);
    assert_eq!(graph.stdout, project_graph("lib/project.toml"));
    let missing = selected("absent");
    assert_code(&missing, 2);
    assert!(missing.stdout.is_empty());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("unknown workspace member"));
    for args in [
        vec!["source-set", "--workspace", "project.toml"],
        vec![
            "source-set",
            "--workspace",
            "project.toml",
            "--member",
            "app",
        ],
    ] {
        let result = w.run(&args);
        assert_code(&result, 2);
        assert!(result.stdout.is_empty());
    }
}

#[test]
fn aggregate_diagnostics_identify_members_with_identical_source_paths() {
    let w = Workspace::new();
    for name in ["app", "lib", "other"] {
        w.project(name, "", "");
        fs::write(
            w.0.join(name).join("src/Main.ko"),
            "fun main() { missing() }",
        )
        .unwrap();
    }
    for args in [
        vec!["check", "--workspace", "project.toml"],
        vec![
            "--message-format=json",
            "check",
            "--workspace",
            "project.toml",
        ],
    ] {
        let r = w.run(&args);
        assert_code(&r, 1);
        let diagnostics = String::from_utf8(r.stderr).unwrap();
        for name in ["app", "lib", "other"] {
            assert!(
                diagnostics.contains(&format!("{name}:src/Main.ko")),
                "{diagnostics}"
            );
        }
    }
}

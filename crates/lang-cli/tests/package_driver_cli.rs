//! Real project selection and the bundled compiler, without a public network.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const TOOL: &str = env!("CARGO_BIN_EXE_koven");
const PROJECT: &str = "report/project.toml";
const EDGE: &str = "textkit={git='https://example.org/tools.git',branch='main',subdir='textkit'}";

struct App(PathBuf);
impl Drop for App {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn write(path: &Path, data: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}
fn fails(out: Output, message: &str) {
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(
        out.stdout.is_empty() && String::from_utf8_lossy(&out.stderr).contains(message),
        "{out:?}"
    );
}
impl App {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "koven-p05-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let app = Self(dir);
        write(
            &app.0.join("project.toml"),
            "schema='koven.project'\nversion=1\n[workspace]\nmembers=['report']\n",
        );
        app.declare(EDGE);
        write(
            &app.0.join("report/src/report/Main.ko"),
            "package report\nimport textkit.message\nfun main(): Unit { println(message()) }\n",
        );
        app
    }
    fn declare(&self, edge: &str) {
        write(
            &self.0.join(PROJECT),
            format!(
                "schema='koven.project'\nversion=1\n[project]\nname='report'\nlanguage-version='1'\nsource-roots=['src']\n[dependencies]\n{edge}\n"
            ),
        );
    }
    fn invoke(&self, tool: &str, args: &[&str]) -> Output {
        Command::new(tool)
            .current_dir(&self.0)
            .args(args)
            .env("KOVEN_HOME", self.0.join("home"))
            .output()
            .unwrap()
    }
    fn run(&self, args: &[&str]) -> Output {
        self.invoke(TOOL, args)
    }
}

#[test]
fn only_explicit_resolution_can_create_a_lock() {
    let app = App::new();
    for cmd in ["check", "fetch"] {
        fails(app.run(&[cmd, "--project", PROJECT]), "koven resolve");
    }
    fails(
        app.run(&[
            "build",
            "--project",
            PROJECT,
            "--entry",
            "report.main",
            "-o",
            "out",
        ]),
        "koven resolve",
    );
    assert!(!app.0.join("home").exists());
    assert!(!app.0.join("report/koven.lock").exists());
    assert!(!app.0.join("out").exists());
}

const COMPILER: &str = env!("CARGO_BIN_EXE_kovenc");
const GIT: &str = "https://example.org/tools.git";
const PRIVATE: &str = "https://private.example.org";
const RESOLVE: &[&str] = &["resolve", "--project", PROJECT];
const FETCH: &[&str] = &["fetch", "--project", PROJECT];
const GRAPH: &[&str] = &["source-set", "--project", PROJECT, "--graph"];
const CHECK: &[&str] = &["check", "--project", PROJECT];
fn ok(out: Output) -> Vec<u8> {
    assert!(out.status.success(), "{out:?}");
    out.stdout
}
fn library(name: &str, version: &str, edges: &str) -> String {
    format!(
        "schema='koven.project'\nversion=1\n[project]\nname='{name}'\n{version}language-version='1'\nsource-roots=['src']\n[dependencies]\n{edges}\n"
    )
}
const LIB: &str = "package textkit\nimport codec.word\npublic fun message(): String = word()\n";
impl App {
    fn git(&self, args: &[&str]) {
        ok(Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.org"])
            .args(args)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .current_dir(self.0.join("repo"))
            .output()
            .unwrap());
    }
    fn commit(&self, value: &str) {
        write(
            &self.0.join("repo/codec/src/codec/Codec.ko"),
            format!("package codec\npublic fun word(): String = \"{value}\"\n"),
        );
        self.git(&["add", "."]);
        self.git(&["commit", "-qm", value]);
    }
    fn upstream(&self) {
        let repo = self.0.join("repo");
        write(&repo.join("codec/project.toml"), library("codec", "", ""));
        write(
            &repo.join("textkit/project.toml"),
            library("textkit", "", "codec={path='../codec'}"),
        );
        write(&repo.join("textkit/src/textkit/Lib.ko"), LIB);
        self.git(&["init", "--quiet", "--template=", "--initial-branch=main"]);
        self.commit("first");
        write(
            &self.0.join("home/sources.toml"),
            format!(
                "[git]\n'{GIT}'='{}'\n[registry]\n'{PRIVATE}'='{}'\n",
                repo.display(),
                self.0.join("private").display()
            ),
        );
    }
    fn lock(&self) -> String {
        fs::read_to_string(self.0.join("report/koven.lock")).unwrap()
    }
    fn build(&self, offline: bool, expected: &str) {
        let mut args = vec![
            "build",
            "--workspace",
            "project.toml",
            "--member",
            "report",
            "--entry",
            "report.main",
            "-o",
            "exe",
        ];
        if offline {
            args.insert(1, "--offline");
        }
        ok(self.run(&args));
        let exe = self.0.join("exe");
        assert_eq!(
            ok(Command::new(&exe).output().unwrap()),
            format!("{expected}\n").as_bytes()
        );
        fs::remove_file(exe).unwrap();
        let debug = self.0.join("exe.dSYM");
        if debug.exists() {
            fs::remove_dir_all(debug).unwrap();
        }
    }
}

#[test]
fn cold_build_fetches_the_locked_commit_and_workspace_keeps_direct_edges() {
    let app = App::new();
    app.upstream();
    ok(app.run(&[
        "resolve",
        "--workspace",
        "project.toml",
        "--member",
        "report",
    ]));
    let first = app.lock();
    assert!(!first.contains(app.0.to_str().unwrap()));
    assert!(!app.0.join("koven.lock").exists());
    app.commit("second");
    let cache = app.0.join("home/git");
    fs::remove_dir_all(&cache).unwrap();
    for tool in [TOOL, COMPILER] {
        fails(app.invoke(tool, CHECK), "koven fetch");
        let graph = app.invoke(tool, GRAPH);
        assert_eq!(graph.status.code(), Some(1));
        assert!(
            graph.stdout.is_empty()
                && String::from_utf8_lossy(&graph.stderr).contains("koven fetch")
        );
    }
    // Offline mode is forwarded to the compiler's read-only project loader.
    let offline = app.run(&[
        "build",
        "--offline",
        "--project",
        PROJECT,
        "--entry",
        "report.main",
        "-o",
        "exe",
    ]);
    assert_eq!(
        offline,
        app.invoke(
            COMPILER,
            &[
                "build",
                "--project",
                PROJECT,
                "--entry",
                "report.main",
                "-o",
                "exe"
            ]
        )
    );
    assert_eq!(offline.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&offline.stderr).contains("koven fetch"));
    assert!(!cache.exists());
    app.build(false, "first");
    let graph = ok(app.run(GRAPH));
    assert_eq!(
        ok(app.invoke(
            COMPILER,
            &[
                "source-set",
                "--workspace",
                "project.toml",
                "--member",
                "report",
                "--graph"
            ]
        )),
        graph
    );
    let graph: serde_json::Value = serde_json::from_slice(&graph).unwrap();
    assert_eq!(
        graph["projects"][2]["dependencies"],
        serde_json::json!(["textkit"])
    );
    assert_eq!(
        graph["projects"][1]["dependencies"],
        serde_json::json!(["codec"])
    );
    ok(app.run(RESOLVE));
    assert_eq!(first, app.lock());
    ok(app.run(&["update", "textkit", "--project", PROJECT]));
    let second = app.lock();
    assert_ne!(first, second);
    fs::remove_dir_all(app.0.join("repo")).unwrap();
    app.build(true, "second");
    ok(app.run(FETCH));
    app.declare(&EDGE.replace("main", "other"));
    fails(app.run(FETCH), "koven resolve");
    fails(app.run(RESOLVE), "Git");
    assert_eq!(second, app.lock());
}

#[test]
fn a_local_consumer_exports_no_remote_edges_to_its_parent() {
    let app = App::new();
    app.upstream();
    app.declare("bridge={path='../bridge'}");
    write(
        &app.0.join("bridge/project.toml"),
        library("bridge", "", EDGE),
    );
    write(
        &app.0.join("bridge/koven.lock"),
        "ignored invalid dependency lock",
    );
    write(
        &app.0.join("bridge/src/bridge/Bridge.ko"),
        "package bridge\nimport textkit.message\npublic fun ping(): String = message()\n",
    );
    ok(app.run(RESOLVE));
    let result = app.run(CHECK);
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    assert!(String::from_utf8_lossy(&result.stderr).contains("L0174"));
    write(
        &app.0.join("report/src/report/Main.ko"),
        "package report\nimport bridge.ping\nfun main(): Unit { println(ping()) }\n",
    );
    ok(app.run(CHECK));
    write(
        &app.0.join("bridge/project.toml"),
        library("bridge", "", &EDGE.replace("main", "other")),
    );
    fails(app.run(CHECK), "koven resolve");
}

fn release(app: &App, name: &str, version: &str, source: &str, edges: &str) -> String {
    use sha2::{Digest, Sha256};
    let manifest = library(name, &format!("version='{version}'\n"), edges);
    let mut archive = tar::Builder::new(Vec::new());
    let file = format!("src/{name}/Lib.ko");
    for (path, body) in [("project.toml", manifest.as_str()), (&file, source)] {
        let mut h = tar::Header::new_ustar();
        h.set_size(body.len() as u64);
        h.set_mode(0o644);
        h.set_cksum();
        archive.append_data(&mut h, path, body.as_bytes()).unwrap();
    }
    let bytes = archive.into_inner().unwrap();
    use std::fmt::Write;
    let mut sha = String::new();
    for byte in Sha256::digest(&bytes) {
        write!(sha, "{byte:02x}").unwrap();
    }
    write(&app.0.join(format!("private/{sha}.tar")), bytes);
    format!(
        "[[release]]\nname='{name}'\nversion='{version}'\nlanguage-version='1'\nyanked=false\nsha256='{sha}'\ndownload='{PRIVATE}/{sha}.tar'\ndependencies={{ {edges} }}\n"
    )
}

fn bridge(app: &App, dep: &str) {
    write(
        &app.0.join("bridge/project.toml"),
        library("bridge", "", dep),
    );
    write(
        &app.0.join("bridge/src/bridge/Bridge.ko"),
        "package bridge\npublic fun id(): Int = 1\n",
    );
}

#[test]
fn removing_a_live_local_edge_frees_the_old_transitive_origin() {
    let app = App::new();
    app.upstream();
    let direct = "bridge={path='../bridge'}";
    app.declare(&format!("{direct}\n{EDGE}"));
    bridge(&app, &EDGE.replace("textkit", "codec"));
    ok(app.run(RESOLVE));
    let old = app.lock();
    let edge = format!("codec={{registry='{PRIVATE}',version='1'}}");
    let toolkit = release(&app, "textkit", "1.0.0", LIB, &edge);
    let codec = release(
        &app,
        "codec",
        "1.0.0",
        "package codec\npublic fun word(): String = \"new\"\n",
        "",
    );
    write(
        &app.0.join("private/index.toml"),
        format!("schema='koven.registry'\nversion=1\nregistry='{PRIVATE}'\n{toolkit}{codec}"),
    );
    app.declare(&format!("{direct}\n{}", edge.replace("codec", "textkit")));
    // The existing bridge -> codec edge must still protect its live Git origin.
    fails(app.run(RESOLVE), "codec");
    assert_eq!(app.lock(), old);
    bridge(&app, "");
    for args in [RESOLVE, &["update", "textkit", "--project", PROJECT]] {
        write(&app.0.join("report/koven.lock"), &old);
        ok(app.run(args));
        assert!(!app.lock().contains(GIT));
        ok(app.run(CHECK));
    }
}

#[test]
fn switching_a_git_root_to_a_local_project_releases_exclusive_descendants() {
    let app = App::new();
    app.upstream();
    ok(app.run(RESOLVE));
    app.declare("textkit={path='../textkit'}");
    let edge = format!("codec={{registry='{PRIVATE}',version='1'}}");
    write(
        &app.0.join("textkit/project.toml"),
        library("textkit", "", &edge),
    );
    write(&app.0.join("textkit/src/textkit/Lib.ko"), LIB);
    let codec = release(
        &app,
        "codec",
        "1.0.0",
        "package codec\npublic fun word(): String = \"local\"\n",
        "",
    );
    write(
        &app.0.join("private/index.toml"),
        format!("schema='koven.registry'\nversion=1\nregistry='{PRIVATE}'\n{codec}"),
    );
    ok(app.run(RESOLVE));
    assert!(!app.lock().contains(GIT));
    ok(app.run(CHECK));
}

#[test]
fn adding_an_identical_git_request_reuses_the_locked_snapshot() {
    let app = App::new();
    app.upstream();
    ok(app.run(RESOLVE));
    let original = lang_cli::package::Lock::parse(&app.lock()).unwrap();
    app.commit("moved");
    app.declare(&format!("{EDGE}\nbridge={{path='../bridge'}}"));
    bridge(&app, EDGE);
    ok(app.run(RESOLVE));
    let pinned = lang_cli::package::Lock::parse(&app.lock()).unwrap();
    assert_eq!(
        pinned.dependencies["textkit"],
        original.dependencies["textkit"]
    );
    let local = pinned.packages.iter().find(|p| p.name == "bridge").unwrap();
    assert_eq!(
        local.dependencies["textkit"],
        original.dependencies["textkit"]
    );
    // A new consumer can also be the only one. No ref lookup is needed.
    app.declare("bridge={path='../bridge'}");
    write(
        &app.0.join("report/koven.lock"),
        original.to_toml().unwrap(),
    );
    fs::remove_dir_all(app.0.join("repo")).unwrap();
    ok(app.run(RESOLVE));
}

#[test]
fn explicit_git_to_private_migration_reuses_imports_and_offline_build() {
    let app = App::new();
    app.upstream();
    ok(app.run(RESOLVE));
    let old = app.lock();
    let index = app.0.join("private/index.toml");
    app.declare(&format!("textkit={{registry='{PRIVATE}',version='1'}}"));
    fails(app.run(FETCH), "koven resolve");
    fails(app.run(RESOLVE), "registry");
    assert_eq!(app.lock(), old);
    let toolkit = release(
        &app,
        "textkit",
        "1.0.0",
        LIB,
        &format!("codec={{registry='{PRIVATE}',version='1'}}"),
    );
    let codec = release(
        &app,
        "codec",
        "1.0.0",
        "package codec\npublic fun word(): String = \"private\"\n",
        "",
    );
    let base = format!("schema='koven.registry'\nversion=1\nregistry='{PRIVATE}'\n{toolkit}");
    write(&index, &base);
    fails(app.run(RESOLVE), "codec");
    assert_eq!(app.lock(), old);
    write(&index, format!("{base}{codec}"));
    ok(app.run(&["update", "textkit", "--project", PROJECT]));
    let new = app.lock();
    assert!(!new.contains(GIT));
    assert!(new.contains(PRIVATE));
    fs::remove_dir_all(app.0.join("home/registry")).unwrap();
    // Fetch sees textkit first. Its valid release must not authorize a changed transitive pin.
    let mut altered = codec.parse::<toml::Table>().unwrap();
    altered["release"][0]["sha256"] = "0".repeat(64).into();
    write(
        &index,
        format!("{base}{}", toml::to_string(&altered).unwrap()),
    );
    fails(app.run(FETCH), "disagrees with lock");
    assert_eq!(app.lock(), new);
    write(&index, format!("{base}{codec}"));
    ok(app.run(FETCH));
    fs::remove_dir_all(app.0.join("private")).unwrap();
    fs::remove_dir_all(app.0.join("repo")).unwrap();
    fs::remove_file(app.0.join("home/sources.toml")).unwrap();
    app.build(true, "private");
    assert_eq!(app.lock(), new);
}

// The surviving lock is a valid DAG. Only the provider manifest proves the lost edge.
#[test]
fn deleting_a_transitive_node_and_all_its_edges_does_not_authorize_a_partial_build() {
    let app = App::new();
    app.upstream();
    ok(app.run(RESOLVE));
    let mut lock = lang_cli::package::Lock::parse(&app.lock()).unwrap();
    assert_eq!(lock.packages.remove(0).name, "codec");
    lock.packages[0].dependencies.clear();
    let forged = lock.to_toml().unwrap();
    write(&app.0.join("report/koven.lock"), &forged);
    fs::remove_dir_all(app.0.join("home/git")).unwrap();
    fails(app.run(FETCH), "disagrees");
    fails(app.run(CHECK), "disagrees");
    assert_eq!(app.lock(), forged);
}

#[test]
fn invalid_selectors_never_reach_transport_or_disclose_credentials() {
    let app = App::new();
    for edge in [
        "textkit={git='https://leak:secret@example.org/lib',branch='dev'}",
        "textkit={registry='https://example.org?secret',version='1'}",
        "textkit={git='https://example.org/lib',branch='dev',tag='v2'}",
        "textkit={git='https://example.org/lib',commit='1234abcd'}",
        "textkit={git='https://example.org/lib',tag='v1:main'}",
        "textkit={git='https://example.org/lib',branch='dev',subdir='../lib'}",
        "textkit={path='../repo',registry='https://example.org',version='1'}",
    ] {
        app.declare(edge);
        let out = app.run(CHECK);
        assert_eq!(out.status.code(), Some(2));
        assert!(!String::from_utf8_lossy(&out.stderr).contains("secret"));
        assert!(!app.0.join("home").exists());
    }
}

#[test]
fn changing_one_git_project_moves_only_its_coupled_snapshot_edges() {
    use lang_cli::package::{Lock, Source};
    let app = App::new();
    app.upstream();
    write(
        &app.0.join("repo/util/project.toml"),
        library("util", "", ""),
    );
    write(
        &app.0.join("repo/util/src/util/Util.ko"),
        "package util\npublic fun answer():Int = 42\n",
    );
    app.commit("base");
    app.declare(&format!(
        "{EDGE}\n{}\n{}",
        EDGE.replace("textkit", "codec"),
        EDGE.replace("textkit", "util")
    ));
    ok(app.run(RESOLVE));
    let pins = || {
        Lock::parse(&app.lock())
            .unwrap()
            .packages
            .into_iter()
            .map(|p| {
                let Source::Git { commit, .. } = p.source else {
                    panic!("expected Git")
                };
                (p.name, commit)
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let original = pins();
    assert_eq!(original["codec"], original["textkit"]);
    for (target, update) in [("textkit", "two"), ("codec", "three")] {
        app.commit(update);
        let before = pins();
        ok(app.run(&["update", target, "--project", PROJECT]));
        let after = pins();
        assert_eq!(after["codec"], after["textkit"]);
        assert_ne!(before[target], after[target]);
        assert_eq!(after["util"], original["util"]);
    }
    // A new upstream release can replace a dependency. Follow its new direct
    // edges, while leaving the old, now independent project at its old pin.
    let before = pins();
    write(
        &app.0.join("repo/textkit/project.toml"),
        library("textkit", "", "util={path='../util'}"),
    );
    write(
        &app.0.join("repo/textkit/src/textkit/Lib.ko"),
        "package textkit\npublic fun message(): String = \"new\"\n",
    );
    app.commit("four");
    ok(app.run(&["update", "textkit", "--project", PROJECT]));
    let after = pins();
    assert_ne!(before["textkit"], after["textkit"]);
    assert_eq!(after["util"], after["textkit"]);
    assert_eq!(after["codec"], before["codec"]);
}

#[test]
fn local_build_errors_are_still_compiler_errors() {
    let app = App::new();
    app.declare("textkit={path='../missing'}");
    for selection in [
        vec!["--project", PROJECT],
        vec!["--workspace", "project.toml", "--member", "report"],
    ] {
        let mut args = vec!["build"];
        args.extend(selection);
        args.extend(["--entry", "report.main", "-o", "out"]);
        let expected = app.invoke(COMPILER, &args);
        assert_eq!(expected.status.code(), Some(1));
        assert_eq!(app.run(&args), expected);
    }
    assert!(!app.0.join("home").exists());
}

#[test]
fn git_mirrors_bind_exact_origins_and_build_roots_keep_separate_locks() {
    let a = App::new();
    let b = App::new();
    a.upstream();
    b.upstream();
    b.commit("second");
    let other = "https://example.org/tools.git.backup";
    let repo = b.0.join("repo");
    let settings = format!(
        "[git]\n'{GIT}'='{}'\n'{other}'='{}'\n",
        a.0.join("repo").display(),
        repo.display()
    );
    write(&a.0.join("home/sources.toml"), settings);
    ok(a.run(RESOLVE));
    let first = a.lock();
    b.declare(&EDGE.replace(GIT, other));
    let resolve_b = || {
        Command::new(TOOL)
            .current_dir(&b.0)
            .env("KOVEN_HOME", a.0.join("home"))
            .args(RESOLVE)
            .output()
            .unwrap()
    };
    ok(resolve_b());
    let lock = b.lock();
    let rev = |bytes: &str| {
        lang_cli::package::Lock::parse(bytes).unwrap().packages[0]
            .sha256
            .clone()
    };
    assert_ne!(rev(&first), rev(&lock));
    assert!(lock.contains(other));
    assert_eq!(a.lock(), first);
    assert_eq!(fs::read_dir(a.0.join("home/git")).unwrap().count(), 2);
}

#[test]
fn local_cycles_are_reported_before_trying_a_git_origin() {
    let app = App::new();
    app.declare(&format!("{EDGE}\nbridge={{path='../bridge'}}"));
    write(
        &app.0.join("bridge/project.toml"),
        library("bridge", "", "report={path='../report'}"),
    );
    write(
        &app.0.join("home/sources.toml"),
        format!("[git]\n'{GIT}'='{}'\n", app.0.join("absent").display()),
    );
    fails(app.run(RESOLVE), "dependency cycle");
    assert!(!app.0.join("home/git").exists());
}

#[test]
fn unchanged_git_target_cannot_unlock_a_consumer_that_moved_upstream() {
    let app = App::new();
    app.upstream();
    app.git(&["tag", "stable"]);
    app.declare(&format!(
        "{EDGE}\n{}",
        EDGE.replace("textkit", "codec")
            .replace("branch='main'", "tag='stable'")
    ));
    ok(app.run(RESOLVE));
    let before = app.lock();
    write(
        &app.0.join("repo/textkit/project.toml"),
        library("textkit", "", ""),
    );
    app.commit("unrelated");
    ok(app.run(&["update", "codec", "--project", PROJECT]));
    assert_eq!(app.lock(), before);
}

#[path = "package_driver_cli/preflight.rs"]
mod preflight;

#[path = "package_driver_cli/vendor.rs"]
mod vendor;

#[path = "package_driver_cli/publication.rs"]
mod publication;

#[test]
fn future_test_roots_use_the_target_filesystems_unicode_name_rules() {
    for alias in ["épreuves", "E\u{301}preuves", "e\u{301}preuves", "autre"] {
        let app = App::new();
        let probe = app.0.join("probe");
        fs::create_dir_all(probe.join("Épreuves")).unwrap();
        let equivalent = probe.join(alias).try_exists().unwrap();
        let project = app.0.join("report");
        write(
            &app.0.join(PROJECT),
            library("report", "test-roots=['Épreuves/tests']\n", ""),
        );
        let destination = format!("report/{alias}");
        let result = app.run(&["vendor", "--project", PROJECT, "-o", &destination]);
        if equivalent {
            fails(result, "overlap");
            assert!(!project.join(alias).exists());
        } else {
            ok(result);
            assert!(project.join(alias).is_dir());
        }
        assert!(!project.join("Épreuves").exists());
    }
}

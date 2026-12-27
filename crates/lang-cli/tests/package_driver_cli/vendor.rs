use super::*;
use std::os::unix::fs::symlink;

const VENDOR: &[&str] = &["vendor", "--project", PROJECT, "-o", "vendor"];

fn only_child(path: &Path) -> PathBuf {
    let mut entries = fs::read_dir(path).unwrap();
    let entry = entries.next().unwrap().unwrap().path();
    assert!(entries.next().is_none(), "{path:?}");
    entry
}

fn mixed() -> App {
    let app = App::new();
    app.upstream();
    let dep = format!("prefix={{registry='{PRIVATE}',version='1'}}");
    let label = release(
        &app,
        "label",
        "1.0.0",
        "package label\nimport prefix.mark\npublic fun title(): String = mark()\n",
        &dep,
    );
    let mark = "package prefix\npublic fun mark(): String = \"private\"\n";
    let prefix = release(&app, "prefix", "1.0.0", mark, "");
    let spare = release(&app, "prefix", "2.0.0", mark, "");
    write(
        &app.0.join("private/index.toml"),
        format!(
            "schema='koven.registry'\nversion=1\nregistry='{PRIVATE}'\n# secret\n{spare}{label}{prefix}"
        ),
    );
    bridge(&app, &dep.replace("prefix", "label"));
    write(
        &app.0.join("bridge/src/bridge/Bridge.ko"),
        "package bridge\nimport label.title\npublic fun badge(): String = title()\n",
    );
    app.declare(&format!("{EDGE}\nbridge={{path='../bridge'}}"));
    let manifest = fs::read_to_string(app.0.join(PROJECT)).unwrap();
    write(
        &app.0.join(PROJECT),
        manifest.replace("[dependencies]", "test-roots=['tests']\n[dependencies]"),
    );
    write(
        &app.0.join("report/src/report/Main.ko"),
        "package report\nimport bridge.badge\nimport textkit.message\nfun main(): Unit { println(message())\nprintln(badge()) }\n",
    );
    write(
        &app.0.join("report/tests/report/Test.ko"),
        "package report\nfun testOffline(): Unit { main() }\n",
    );
    ok(app.run(RESOLVE));
    app
}

// After moving the project, only presentation URIs may change.
fn logical_graph(graph: &[u8]) -> serde_json::Value {
    let mut value: serde_json::Value = serde_json::from_slice(graph).unwrap();
    for (key, uri) in [("projects", "manifestUri"), ("sources", "uri")] {
        for item in value[key].as_array_mut().unwrap() {
            item.as_object_mut().unwrap().remove(uri).unwrap();
        }
    }
    value
}

fn copy_tree(source: &Path, target: &Path) {
    let kind = source.symlink_metadata().unwrap().file_type();
    if kind.is_dir() {
        fs::create_dir(target).unwrap();
        for entry in source.read_dir().unwrap() {
            let entry = entry.unwrap();
            copy_tree(&entry.path(), &target.join(entry.file_name()));
        }
    } else {
        assert!(kind.is_file());
        fs::copy(source, target).unwrap();
    }
}

#[test]
fn mixed_lock_survives_a_clean_copy_without_providers_or_transport() {
    let app = mixed();
    let lock = app.lock();
    let expected = logical_graph(&ok(app.run(GRAPH)));
    for dir in ["repo", "private"] {
        fs::remove_dir_all(app.0.join(dir)).unwrap();
    }
    let home = app.0.join("home");
    let registry = only_child(&home.join("registry"));
    for bundle in bundles(&registry) {
        write(&bundle.join("credentials"), "secret");
    }
    for name in [
        "sources.toml",
        "credentials",
        "git/spare/key",
        "registry/spare/key",
    ] {
        write(&home.join(name), "secret");
    }
    let offline = |dir: &Path, tool: &str, home: &Path, args: &[&str]| {
        Command::new(tool)
            .current_dir(dir)
            .args(args)
            .env("KOVEN_HOME", home)
            .env("PATH", dir.join("bin"))
            .output()
            .unwrap()
    };
    ok(offline(
        &app.0,
        TOOL,
        &home,
        &[
            "vendor",
            "--workspace",
            "project.toml",
            "--member",
            "report",
            "-o",
            "vendor",
        ],
    ));
    assert_eq!(app.lock(), lock);
    let clean = app.0.with_extension("copy");
    fs::create_dir(&clean).unwrap();
    let clean = App(clean);
    for item in ["project.toml", "report", "bridge", "vendor"] {
        copy_tree(&app.0.join(item), &clean.0.join(item));
    }
    drop(app);
    // Allow the Linux native linker and assembler only. Git and curl are absent.
    fs::create_dir(clean.0.join("bin")).unwrap();
    for tool in ["as", "ld"] {
        symlink(format!("/usr/bin/{tool}"), clean.0.join("bin").join(tool)).unwrap();
    }
    let vendor = clean.0.join("vendor");
    assert_eq!(vendor.read_dir().unwrap().count(), 2);
    let git = only_child(&vendor.join("git"));
    let registry = only_child(&vendor.join("registry"));
    assert_eq!(registry.read_dir().unwrap().count(), 3);
    for bundle in bundles(&registry) {
        assert_eq!(bundle.read_dir().unwrap().count(), 2);
    }
    let index = fs::read_to_string(registry.join("index.toml")).unwrap();
    assert!(!index.contains("secret") && !index.contains("2.0.0"));
    let run = |args: &[&str]| offline(&clean.0, TOOL, &vendor, args);
    ok(run(CHECK));
    let graph = ok(run(GRAPH));
    assert_eq!(logical_graph(&graph), expected);
    assert_eq!(
        graph,
        ok(offline(
            &clean.0,
            COMPILER,
            &vendor,
            &[
                "source-set",
                "--workspace",
                "project.toml",
                "--member",
                "report",
                "--graph"
            ]
        ))
    );
    ok(run(&[
        "build",
        "--offline",
        "--project",
        PROJECT,
        "--entry",
        "report.main",
        "-o",
        "out",
    ]));
    assert_eq!(
        ok(Command::new(clean.0.join("out")).output().unwrap()),
        b"first\nprivate\n"
    );
    let tests = ok(run(&[
        "--message-format=json",
        "test",
        "--workspace",
        "project.toml",
        "--member",
        "report",
    ]));
    let event: serde_json::Value =
        serde_json::from_slice(tests.split(|&b| b == b'\n').next().unwrap()).unwrap();
    assert_eq!(event["stdout"], "first\nprivate\n");
    let tar = bundles(&registry).next().unwrap().join("source.tar");
    let bytes = fs::read(&tar).unwrap();
    write(&tar, "damaged");
    fails(run(CHECK), "SHA-256");
    write(&tar, bytes);
    fs::remove_dir_all(&git).unwrap();
    fails(run(CHECK), "missing Git snapshot");
    assert!(!git.exists());
    assert_eq!(clean.lock(), lock);
}

fn bundles(registry: &Path) -> impl Iterator<Item = PathBuf> {
    registry
        .read_dir()
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
}

#[test]
fn a_live_mirror_cannot_repair_or_hide_a_missing_archive_or_link() {
    let app = mixed();
    let lock = app.lock();
    let registry = only_child(&app.0.join("home/registry"));
    let tar = bundles(&registry).next().unwrap().join("source.tar");
    let saved = app.0.join("saved.tar");
    fs::rename(&tar, &saved).unwrap();
    fails(app.run(VENDOR), "registry cache disagrees");
    assert!(!tar.exists());
    symlink(&saved, &tar).unwrap();
    fails(app.run(VENDOR), "cannot access private registry");
    assert!(tar.is_symlink());
    fs::remove_file(&tar).unwrap();
    fs::rename(saved, tar).unwrap();
    let git = only_child(&app.0.join("home/git"));
    symlink(app.0.join("home/sources.toml"), git.join("link")).unwrap();
    fails(app.run(VENDOR), "unsafe entry");
    assert!(!app.0.join("vendor").exists());
    assert_eq!(app.lock(), lock);
}

#[test]
fn incomplete_or_stale_inputs_never_publish_or_repair() {
    let app = App::new();
    fails(app.run(VENDOR), "koven resolve");
    app.upstream();
    ok(app.run(RESOLVE));
    let lock = app.lock();
    app.declare(&EDGE.replace("main", "other"));
    fails(app.run(VENDOR), "stale koven.lock");
    app.declare(EDGE);
    let git = only_child(&app.0.join("home/git"));
    write(&git.join("codec/project.toml"), "damaged");
    fails(app.run(VENDOR), "SHA-256");
    fs::remove_dir_all(&git).unwrap();
    fails(app.run(VENDOR), "missing Git snapshot");
    assert!(!git.exists());
    assert!(!app.0.join("vendor").exists());
    assert_eq!(app.lock(), lock);
}

#[test]
fn outputs_cannot_replace_existing_entries_or_pollute_sources_and_cache() {
    let app = mixed();
    let target = app.0.join("vendor");
    fs::create_dir(&target).unwrap();
    fails(app.run(VENDOR), "already exists");
    fs::remove_dir(&target).unwrap();
    symlink("absent", &target).unwrap();
    fails(app.run(VENDOR), "already exists");
    assert!(target.is_symlink());
    for dir in ["report/tests", "bridge/src", "home/git"] {
        let out = format!("{dir}/output");
        fails(
            app.run(&["vendor", "--project", PROJECT, "-o", &out]),
            "overlap",
        );
        assert!(!app.0.join(out).exists());
    }
}

#[test]
fn local_export_rejects_a_missing_dependency_source_root_before_publication() {
    let app = App::new();
    app.declare("bridge={path='../bridge'}");
    bridge(&app, "");
    fs::remove_dir_all(app.0.join("bridge/src")).unwrap();
    fails(app.run(VENDOR), "bridge/src");
    assert!(!app.0.join("vendor").exists());
    assert!(!app.0.join("report/koven.lock").exists());
    assert!(!app.0.join("home").exists());
}

#[test]
fn local_graph_needs_neither_lock_nor_home() {
    let app = App::new();
    app.declare("bridge={path='../bridge'}");
    bridge(&app, "");
    ok(Command::new(TOOL)
        .current_dir(&app.0)
        .args(VENDOR)
        .env_remove("KOVEN_HOME")
        .env_remove("HOME")
        .output()
        .unwrap());
    assert_eq!(app.0.join("vendor").read_dir().unwrap().count(), 0);
    assert!(!app.0.join("report/koven.lock").exists());
}

#[test]
fn local_only_export_must_not_write_inside_an_existing_remote_snapshot() {
    let app = mixed();
    let home = app.0.join("home");
    let git = only_child(&home.join("git"));
    let registry = only_child(&home.join("registry"));
    symlink(&git, app.0.join("git-alias")).unwrap();
    symlink(&home, app.0.join("home-alias")).unwrap();
    app.declare("");
    fs::remove_file(home.join("sources.toml")).unwrap();
    fails(
        Command::new(TOOL)
            .current_dir(&app.0)
            .env("KOVEN_HOME", app.0.join("home-alias"))
            .args(["vendor", "--project", PROJECT, "-o"])
            .arg(git.join("output"))
            .output()
            .unwrap(),
        "overlap",
    );
    for parent in [git, registry, app.0.join("git-alias")] {
        let output = parent.join("output");
        fails(
            app.run(&[
                "vendor",
                "--project",
                PROJECT,
                "-o",
                output.to_str().unwrap(),
            ]),
            "overlap",
        );
        assert!(!output.exists());
    }
    fails(
        app.run(&[
            "vendor",
            "--project",
            PROJECT,
            "-o",
            "home-alias/sources.toml",
        ]),
        "overlap",
    );
    assert!(!home.join("sources.toml").exists());
}

#[test]
fn local_export_protects_future_lock_and_nested_test_roots() {
    let app = App::new();
    app.declare("bridge={path='../bridge'}");
    bridge(&app, "");
    write(
        &app.0.join("bridge/project.toml"),
        library("bridge", "test-roots=['future/tests']\n", ""),
    );
    for out in [
        "report/koven.lock",
        "bridge/koven.lock.tmp",
        "bridge/KOVEN.LOCK.TMP",
        "bridge/future",
    ] {
        fails(
            app.run(&["vendor", "--project", PROJECT, "-o", out]),
            "overlap",
        );
        assert!(!app.0.join(out).exists());
    }
}

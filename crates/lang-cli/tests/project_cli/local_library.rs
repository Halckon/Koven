//! One library checkout feeds two independently selected executables.
use super::*;

fn member(tree: &TestProject, name: &str, dependencies: &str) -> PathBuf {
    let file = format!("{name}/project.toml");
    tree.write(&file, &format!(
        "schema = 'koven.project'\nversion = 1\n[project]\nname = '{name}'\nlanguage-version = '1'\nsource-roots = ['src']\n{dependencies}"
    ));
    tree.join(&file)
}

const DEP: &str = "[dependencies]\nkit = { path = '../kit' }\n";

#[test]
fn both_apps_build_and_run_against_the_same_live_library() {
    let tree = TestProject::create("one-lib-two-apps");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/local-workspace");
    let library = "libs/textkit/src/textkit/Message.ko";
    for file in [
        "project.toml",
        "apps/report/project.toml",
        "apps/report/src/report/Main.ko",
        "apps/audit/project.toml",
        "apps/audit/src/audit/Main.ko",
        "libs/textkit/project.toml",
        library,
    ] {
        tree.write(file, &fs::read_to_string(fixture.join(file)).unwrap());
    }
    for revision in ["first", "second"] {
        if revision == "second" {
            let source = fs::read_to_string(tree.join(library)).unwrap();
            tree.write(library, &source.replace("\"first\"", "\"second\""));
        }
        for app in ["report", "audit"] {
            let manifest = tree.join(&format!("apps/{app}/project.toml"));
            let entry = format!("{app}.main");
            let executable = tree.join(&format!("{app}-{revision}"));
            let built = project_build(&manifest, &entry, &executable, None);
            assert!(built.status.success(), "{built:?}");
            let launched = run([
                OsStr::new("run"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new(&entry),
            ]);
            for output in [launched, Command::new(executable).output().unwrap()] {
                assert!(output.status.success(), "{output:?}");
                assert_eq!(output.stdout, format!("{revision}\n").as_bytes());
            }
        }
    }
}

#[test]
fn dependency_cannot_supply_the_entry_or_receive_a_discoverable_output() {
    let tree = TestProject::create("library-boundaries");
    member(&tree, "kit", "");
    let manifest = member(&tree, "app", DEP);
    tree.write("kit/src/kit/Lib.ko", "package kit\nfun start(): Unit {}");
    tree.write("app/src/app/Main.ko", "package app\nfun start(): Unit {}");
    let executable = tree.join("foreign-entry");
    let rejected = project_build(&manifest, "kit.start", &executable, None);
    assert!(!rejected.status.success());
    assert!(
        String::from_utf8_lossy(&rejected.stderr).contains("entry"),
        "{rejected:?}"
    );
    assert!(!executable.exists());
    let inside_lib = tree.join("kit/src/Injected.ko");
    let rejected = project_build(&manifest, "app.start", &inside_lib, None);
    assert!(!rejected.status.success());
    assert!(
        String::from_utf8_lossy(&rejected.stderr).contains("source discovery"),
        "{rejected:?}"
    );
    assert!(!inside_lib.exists());
}

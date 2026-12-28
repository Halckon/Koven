//! BR-X02: a stable ordinary borrow-val field chain and the already enabled
//! direct-place borrow-var cursor in separate lexical regions of one callable.
//! Neither the pending BorrowCall rebind nor arbitrary borrow escaping is used.
use super::{Command, Path, TempDir, bounded_iteration_run as bounded, fs};

const SOURCE: &str = r#"class Node(val value: Int, var next: Node?)
class Branch(val child: Node)
class Chain(val branch: Branch, var head: Node?)
fun consume(own list: Chain): Unit { println("consumed") }
fun main(): Unit {
    val list = Chain(Branch(Node(9, null)), Node(1, Node(2, null)))
    block {
        borrow val a = list.branch
        borrow val b = a.child
        println("${b.value}")
    }
    borrow var cur = list.head
    while (cur != null) {
        println("${cur.value}")
        cur = cur.next
    }
    consume(list)
}
"#;
const MANIFEST: &str = "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"cursor-plain-alias\"\nsource-roots = [\"src\"]\n";

fn prepare(dir: &Path, source: &str) {
    fs::create_dir(dir.join("src")).unwrap();
    fs::write(dir.join("src/main.ko"), source).unwrap();
    fs::write(dir.join("project.toml"), MANIFEST).unwrap();
}

fn invoke(dir: &Path, project: bool, phase: &str, json: bool) -> std::process::Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kovenc"));
    cmd.current_dir(dir);
    if json {
        cmd.arg("--message-format=json");
    }
    cmd.arg(phase);
    if project {
        cmd.args(["--project", "project.toml"]);
        if phase == "build" {
            cmd.args(["--entry", "main"]);
        }
    } else {
        cmd.arg("src/main.ko");
    }
    if phase == "build" {
        cmd.args(["-o", "program"]);
    }
    cmd.output().unwrap()
}

#[test]
#[ignore = "BR-X02 ordinary val lineage + direct cursor actual public path probe; not yet measured"]
fn plain_borrow_val_chain_coexists_with_direct_cursor() {
    for project in [false, true] {
        let dir = TempDir::new();
        prepare(dir.path(), SOURCE);
        for phase in ["check", "build"] {
            let out = invoke(dir.path(), project, phase, false);
            assert!(
                out.status.success() && out.stdout.is_empty() && out.stderr.is_empty(),
                "{project}/{phase}: {out:?}"
            );
        }
        let result = bounded::run(&dir.path().join("program"));
        assert_eq!(
            result.status.code(),
            Some(0),
            "project={project}: {result:?}"
        );
        assert_eq!(result.stdout, b"9\n1\n2\nconsumed\n");
        assert!(result.stderr.is_empty());
    }
}

#[test]
#[ignore = "BR-X02 actual live child same-root L0135 negative; not yet measured"]
fn plain_borrow_val_child_keeps_root_frozen_before_cursor() {
    let original = "        println(\"${b.value}\")\n    }";
    assert_eq!(SOURCE.matches(original).count(), 1);
    let source = SOURCE.replacen(
        original,
        "        consume(list)\n        println(\"${b.value}\")\n    }",
        1,
    );
    let start = source.find("consume(list)").unwrap() + "consume(".len();
    for project in [false, true] {
        let dir = TempDir::new();
        prepare(dir.path(), &source);
        for phase in ["check", "build"] {
            let out = invoke(dir.path(), project, phase, true);
            assert_eq!(out.status.code(), Some(1), "{project}/{phase}: {out:?}");
            assert!(out.stdout.is_empty());
            let stderr = String::from_utf8(out.stderr).unwrap();
            let first = stderr
                .lines()
                .map(|s| serde_json::from_str::<serde_json::Value>(s).unwrap())
                .find(|r| r["severity"] == "error")
                .expect("actual structured error");
            assert_eq!(first["code"], "L0135", "{stderr}");
            let primary = &first["primary"];
            assert_eq!(primary["byte_start"].as_u64(), Some(start as u64));
            assert_eq!(
                primary["byte_end"].as_u64(),
                Some((start + "list".len()) as u64)
            );
            assert!(
                primary["source"].as_str().is_some_and(
                    |p| Path::new(p).file_name() == Some(std::ffi::OsStr::new("main.ko"))
                )
            );
            let mut names = fs::read_dir(dir.path())
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect::<Vec<_>>();
            names.sort();
            assert_eq!(names, ["project.toml", "src"].map(std::ffi::OsString::from));
        }
    }
}

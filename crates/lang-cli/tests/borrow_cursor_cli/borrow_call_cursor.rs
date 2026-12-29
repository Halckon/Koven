//! Narrow SPEC-1381 completion: one ordinary static Borrow formal, a direct
//! owned field-chain return and assignment to the active same-root cursor.
use super::{PRE, TempDir, bounded_iteration_run};
use std::{fs, path::Path, process::Command};

const MANIFEST: &str = "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"cursor-call\"\nsource-roots = [\"src\"]\n";

// The original formerly unsupported body is deliberately unchanged.
#[test]
fn original_borrow_call_rebind_is_supported() {
    let body =
        "val list = make(); borrow var cur = list.head; while (cur != null) { cur = next(cur) }";
    assert_both_entries(&format!("{PRE}fun main() {{ {body} }}\n"), b"");
}

// Same next declaration and cur = next(cur) shape as the original.
// Only add observable visits and lexical drops: zero rounds, two/three
// nodes, repeated Borrow-root walk and an independent owned local root.
const WALK: &str = r#"class Node(val value: Int, var next: Node?) { deinit() { println("drop ${value}") } }
class Chain(var head: Node?, var other: Node?) { deinit() { println("drop chain") } }
fun next(node: Node): borrow Node? from node = node.next
fun walk(list: Chain): Int {
    var total = 0
    borrow var cur = list.head
    while (cur != null) {
        total = total + cur.value
        cur = next(cur)
    }
    return total
}
fun local(): Unit {
    val list = Chain(Node(4, Node(5, null)), null)
    var total = 0
    borrow var cur = list.head
    while (cur != null) {
        total = total + cur.value
        cur = next(cur)
    }
    println("local ${total}")
}
fun main(): Unit {
    val empty = Chain(null, null)
    println("empty ${walk(empty)}")
    val chain = Chain(Node(1, Node(2, Node(3, null))), null)
    println("borrow ${walk(chain)}")
    println("again ${walk(chain)}")
    local()
    println("done")
}
"#;

const EXPECTED: &str = r#"empty 0
borrow 6
again 6
local 9
drop chain
drop 4
drop 5
done
drop chain
drop 1
drop 2
drop 3
drop chain
"#;

#[test]
fn borrow_call_rebind_walks_owned_and_borrow_roots() {
    assert_both_entries(WALK, EXPECTED.as_bytes());
}

// Share only local files with no dependencies or lock; both native entry
// paths use the ordinary executable publication API.
fn inputs(dir: &Path, source: &str) {
    fs::create_dir(dir.join("src")).unwrap();
    fs::write(dir.join("src/main.ko"), source).unwrap();
    fs::write(dir.join("project.toml"), MANIFEST).unwrap();
}

fn compiler(dir: &Path, project: bool, command: &str, json: bool) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kovenc"));
    cmd.current_dir(dir);
    if json {
        cmd.arg("--message-format=json");
    }
    cmd.arg(command);
    if project {
        cmd.args(["--project", "project.toml"]);
        if command == "build" {
            cmd.args(["--entry", "main"]);
        }
    } else {
        cmd.arg("src/main.ko");
    }
    if command == "build" {
        cmd.args(["-o", "program"]);
    }
    cmd
}

fn assert_both_entries(source: &str, expected: &[u8]) {
    for project in [false, true] {
        let dir = TempDir::new();
        inputs(dir.path(), source);
        let built = compiler(dir.path(), project, "build", false)
            .output()
            .unwrap();
        assert_eq!(built.status.code(), Some(0), "project={project}: {built:?}");
        assert!(
            built.stdout.is_empty() && built.stderr.is_empty(),
            "{built:?}"
        );
        let result = bounded_iteration_run::run(&dir.path().join("program"));
        assert_eq!(
            result.status.code(),
            Some(0),
            "project={project}: {result:?}"
        );
        assert_eq!(result.stdout, expected, "project={project}");
        assert!(result.stderr.is_empty(), "{result:?}");
    }
}

fn assert_no_output(dir: &Path) {
    // The only root entries are the authored manifest and source directory.
    // No executable, dSYM, staging directory or other entry may remain.
    let mut names = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(names, ["project.toml", "src"].map(std::ffi::OsString::from));
    let source_entries = fs::read_dir(dir.join("src"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect::<Vec<_>>();
    assert_eq!(source_entries, [std::ffi::OsString::from("main.ko")]);
}

#[test]
fn borrow_call_rebind_does_not_admit_other_call_sources() {
    // Existing frontend permits this non-field/multi-argument borrow source,
    // but the narrow native completion is only direct owned field chains.
    let after = "fun after(node: Node?, extra: Int): borrow Node? from node = node\n";
    let nonfield = format!(
        "{PRE}{after}fun main() {{ val list = make(); borrow var cur = list.head; cur = after(cur, 1); if (cur != null) {{ println(\"read\") }} }}\n"
    );
    for source in [
        nonfield,
        format!(
            "{PRE}fun after(node: Node, extra: Int): borrow Node? from node = node.next\nfun main() {{ val node = Node(1, null); borrow var cur = after(node, 1); if (cur != null) {{ println(\"read\") }} }}\n"
        ),
        format!(
            "{PRE}fun walk(node: Node): Unit {{ borrow var cur = next(node); if (cur != null) {{ println(\"read\") }} }}\nfun main() {{ val node = Node(1, null); walk(node) }}\n"
        ),
    ] {
        for project in [false, true] {
            let dir = TempDir::new();
            inputs(dir.path(), &source);
            let out = compiler(dir.path(), project, "build", false)
                .output()
                .unwrap();
            let stderr = String::from_utf8_lossy(&out.stderr);
            // Native operational failure is 2; the ordinary Project
            // command renders the same lowering failure as status 1.
            assert_eq!(
                out.status.code(),
                Some(if project { 1 } else { 2 }),
                "project={project}: {stderr}"
            );
            assert!(out.stdout.is_empty());
            assert!(stderr.contains("UnsupportedNode"), "{stderr}");
            assert_no_output(dir.path());
        }
    }
}

// Byte-identical former UnsupportedNode input, then observable nullable
// payload reads/destruction; the original root stays frozen until the cursor ends.
#[test]
fn borrow_call_initializer_forms_fresh_cursor_both_entries() {
    let original = include_str!("call_initializer.ko.in");
    assert_eq!(original.len(), 320);
    let observed = original.replace("class Node(val value: Int, var next: Node?)", "class Node(val value: Int, var next: Node?) { deinit() { println(\"drop ${value}\") } }")
        .replace("println(\"read\")", "println(\"${cur.value}\")");
    let empty = observed.replace(
        "val node = Node(1, Node(2, null))",
        "val node = Node(1, null)",
    );
    for (source, expected) in [
        (original, b"read\n".as_slice()),
        (observed.as_str(), b"2\ndrop 1\ndrop 2\n".as_slice()),
        (empty.as_str(), b"drop 1\n".as_slice()),
    ] {
        for project in [false, true] {
            let dir = TempDir::new();
            inputs(dir.path(), source);
            let check = compiler(dir.path(), project, "check", false)
                .output()
                .unwrap();
            assert_eq!(check.status.code(), Some(0), "{check:?}");
            assert!(
                check.stdout.is_empty() && check.stderr.is_empty(),
                "{check:?}"
            );
        }
        assert_both_entries(source, expected);
    }
}

#[test]
fn borrow_call_rebind_different_root_keeps_l0162() {
    let after = "fun after(node: Node?, extra: Int): borrow Node? from node = node\n";
    // The first is the existing different-root FE control. The second uses
    // the exact field-return callee with a different non-null root.
    for (formals, call) in [
        ("a: Chain, b: Chain", "after(b.head, 1)"),
        ("a: Chain, b: Node", "next(b)"),
    ] {
        let text = format!(
            "{PRE}{after}fun reject({formals}): Unit {{ borrow var cur = a.head; cur = {call}; if (cur != null) {{ println(\"read\") }} }}\nfun main(): Unit {{}}\n"
        );
        assert_eq!(text.matches(call).count(), 1);
        let start = text.find(call).unwrap() as u64;
        for project in [false, true] {
            let dir = TempDir::new();
            inputs(dir.path(), &text);
            for command in ["check", "build"] {
                let out = compiler(dir.path(), project, command, true)
                    .output()
                    .unwrap();
                assert_eq!(out.status.code(), Some(1), "{out:?}");
                assert!(out.stdout.is_empty(), "{out:?}");
                let stderr = String::from_utf8(out.stderr).unwrap();
                let first = stderr
                    .lines()
                    .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
                    .find(|row| row["severity"] == "error")
                    .expect("actual error diagnostic");
                let primary = &first["primary"];
                assert!(
                    first["code"] == "L0162"
                        && primary["source"].as_str().is_some_and(|path| {
                            Path::new(path).file_name() == Some(std::ffi::OsStr::new("main.ko"))
                        })
                        && primary["byte_start"].as_u64() == Some(start)
                        && primary["byte_end"].as_u64() == Some(start + call.len() as u64),
                    "project={project} {command}: {stderr}"
                );
                assert_no_output(dir.path());
            }
        }
    }
}

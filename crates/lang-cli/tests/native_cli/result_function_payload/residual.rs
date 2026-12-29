//! RCB-02/03: original SPEC-1383 deferred source forms, now pinned independently.
//! Guide 10 authorizes consuming a single active MoveOnly payload in an owned
//! subject; conditional owned captures must preserve exact branch custody.
//! Opt-in until actual ordinary acceptance. A failed build never counts as support.
use super::*;
use crate::bounded_iteration_run;
use std::path::Path;

const TAKE: &str = r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(ok: Boolean, own d: D): Result<move () -> Int, String> {
    if (!ok) { return Err("bad") }
    return Ok(move { d.n })
}
fun show(ok: Boolean, n: Int): Unit {
    val m = make(ok, D(n))
    when (m) {
        is Ok -> { val g = m.success
            println("g ${g()} ${g()}")
            println("arm")
        }
        is Err -> println("err ${m.error}")
    }
    println("tail")
}
fun main(): Unit { show(true, 7); show(false, 8) }
"#;
const TAKE_OUTPUT: &[u8] = b"g 7 7\narm\ndrop 7\ntail\ndrop 8\nerr bad\ntail\n";

const CHOICE: &str = r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(c: Boolean, own a: D, own b: D): Result<move () -> Int, String> {
    return Ok(if (c) { move { a.n } } else { move { b.n } })
}
fun show(c: Boolean): Unit {
    val m = make(c, D(1), D(2))
    when (m) {
        is Ok -> println("chosen ${m.success()} ${m.success()}")
        is Err -> println("err")
    }
    println("tail")
}
fun main(): Unit { show(true); show(false) }
"#;
const CHOICE_OUTPUT: &[u8] =
    b"drop 2\nchosen 1 1\ntail\ndrop 1\ndrop 1\nchosen 2 2\ntail\ndrop 2\n";

fn fixture(text: &str) -> TestDirectory {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    fs::write(directory.join("src/main.ko"), text).unwrap();
    fs::write(
        directory.join("project.toml"),
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"result-callback-residual\"\nsource-roots = [\"src\"]\n",
    ).unwrap();
    directory
}

fn invoke(directory: &TestDirectory, project: bool, build: bool) -> std::process::Output {
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    let executable = directory.join(if project {
        "project-entry"
    } else {
        "single-entry"
    });
    let json = OsStr::new("--message-format=json");
    let command = OsStr::new(if build { "build" } else { "check" });
    let project_flag = OsStr::new("--project");
    let output = OsStr::new("-o");
    match (project, build) {
        (false, false) => run([json, command, source.as_os_str()]),
        (false, true) => run([
            json,
            command,
            source.as_os_str(),
            output,
            executable.as_os_str(),
        ]),
        (true, false) => run([json, command, project_flag, manifest.as_os_str()]),
        (true, true) => run([
            json,
            command,
            project_flag,
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("main"),
            output,
            executable.as_os_str(),
        ]),
    }
}

fn no_artifact(directory: &TestDirectory, project: bool) {
    let name = if project {
        "project-entry"
    } else {
        "single-entry"
    };
    assert!(!directory.join(name).exists(), "unexpected output {name}");
    assert!(!directory.join(&format!("{name}.dSYM")).exists());
    for dir in [directory.0.clone(), directory.join("src")] {
        assert!(
            fs::read_dir(dir).unwrap().all(|record| !record
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains(".kovenc-")),
            "failure left staging files"
        );
    }
}

fn require_legal_pair(name: &str, text: &str, stdout: &[u8]) {
    let directory = fixture(text);
    let mut blocked = Vec::new();
    println!("{name} exact source:\n{text}");
    for project in [false, true] {
        let label = if project { "project" } else { "single" };
        let checked = invoke(&directory, project, false);
        println!(
            "{name} {label} check status={:?} stdout={:?} stderr={:?}",
            checked.status,
            String::from_utf8_lossy(&checked.stdout),
            String::from_utf8_lossy(&checked.stderr)
        );
        no_artifact(&directory, project);
        let built = invoke(&directory, project, true);
        println!(
            "{name} {label} build status={:?} stdout={:?} stderr={:?}",
            built.status,
            String::from_utf8_lossy(&built.stdout),
            String::from_utf8_lossy(&built.stderr)
        );
        if !built.status.success() {
            no_artifact(&directory, project);
        }
        if !checked.status.success() || !built.status.success() {
            blocked.push(label);
            continue;
        }
        assert!(checked.stdout.is_empty() && checked.stderr.is_empty());
        assert!(built.stdout.is_empty() && built.stderr.is_empty());
        let executable = directory.join(if project {
            "project-entry"
        } else {
            "single-entry"
        });
        assert!(executable.is_file());
        let native = bounded_iteration_run::run(&executable);
        assert_eq!(native.status.code(), Some(0), "{name}/{label}: {native:?}");
        assert_eq!(native.stdout, stdout, "{name}/{label}");
        assert!(native.stderr.is_empty(), "{name}/{label}: {native:?}");
    }
    assert!(
        blocked.is_empty(),
        "{name}: unresolved actual entries {blocked:?}"
    );
}

#[test]
#[ignore = "RCB-02 archived SPEC-1383 deferred; strict actual check/build/native observation"]
fn active_result_closure_payload_moves_to_a_lexical_local() {
    require_legal_pair("rcb02", TAKE, TAKE_OUTPUT);
}

#[test]
#[ignore = "RCB-03 archived SPEC-1383 deferred; strict actual check/build/native observation"]
fn same_layout_result_closure_choice_retires_the_unchosen_root() {
    require_legal_pair("rcb03", CHOICE, CHOICE_OUTPUT);
}

fn require_source_rejection(name: &str, text: &str, code: &str, anchor: &str, operand: &str) {
    assert_eq!(text.matches(anchor).count(), 1);
    let offset = text.find(anchor).unwrap() + anchor.find(operand).unwrap();
    let end = offset + operand.len();
    let directory = fixture(text);
    for project in [false, true] {
        for build in [false, true] {
            let actual = invoke(&directory, project, build);
            let stderr = String::from_utf8_lossy(&actual.stderr);
            println!(
                "{name}: project={project} build={build} status={:?} stderr={stderr}",
                actual.status
            );
            assert!(!actual.status.success(), "{name}: accepted invalid source");
            assert!(actual.stdout.is_empty());
            no_artifact(&directory, project);
            let diagnostic = stderr
                .lines()
                .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
                .find(|record| record["severity"] == "error")
                .expect("actual first source diagnostic, not an operational deferred error");
            let primary = &diagnostic["primary"];
            assert_eq!(diagnostic["code"], code, "{name}: {stderr}");
            assert!(
                primary["source"]
                    .as_str()
                    .is_some_and(|path| Path::new(path).file_name() == Some(OsStr::new("main.ko"))),
                "{name}: {diagnostic:?}"
            );
            assert_eq!(
                primary["byte_start"].as_u64(),
                Some(offset as u64),
                "{name}: {diagnostic:?}"
            );
            assert_eq!(
                primary["byte_end"].as_u64(),
                Some(end as u64),
                "{name}: {diagnostic:?}"
            );
        }
    }
}

#[test]
#[ignore = "RCB-02 source-local ownership controls, not native support"]
fn active_result_closure_take_keeps_moved_and_borrowed_subject_diagnostics() {
    let before = "            println(\"arm\")";
    assert_eq!(TAKE.matches(before).count(), 1);
    let moved = TAKE.replace(
        before,
        "            val again = m\n            println(\"arm\")",
    );
    require_source_rejection("rcb02-moved", &moved, "L0131", "val again = m", "m");
    let borrowed = r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(own d: D): Result<move () -> Int, String> { return Ok(move { d.n }) }
fun show(m: Result<move () -> Int, String>): Unit {
    when (m) {
        is Ok -> { val g = m.success; println("${g()}") }
        is Err -> println(m.error)
    }
}
fun main(): Unit { val m = make(D(7)); show(m) }
"#;
    require_source_rejection(
        "rcb02-borrowed",
        borrowed,
        "L0133",
        "val g = m.success",
        "success",
    );
}

#[test]
#[ignore = "RCB-03 source-local maybe-moved roots, not native support"]
fn conditional_result_closure_choice_does_not_restore_either_maybe_moved_root() {
    let before = "    return Ok(if (c) { move { a.n } } else { move { b.n } })";
    assert_eq!(CHOICE.matches(before).count(), 1);
    for root in ["a", "b"] {
        let original_rhs = before.strip_prefix("    return ").unwrap();
        let replacement = format!(
            "    val result: Result<move () -> Int, String> = {original_rhs}\n    val again = {root}\n    return result"
        );
        let moved = CHOICE.replace(before, &replacement);
        // A unique suffix beginning at the assignment rather than a name
        // avoids matching the root letter inside the declaration spelling.
        let marker = format!("= {root}\n    return result");
        assert_eq!(moved.matches(&marker).count(), 1);
        require_source_rejection("rcb03-maybe-moved", &moved, "L0131", &marker, root);
    }
}

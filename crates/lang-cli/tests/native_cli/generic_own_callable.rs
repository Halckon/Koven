//! RCB-05: separate the mandated Guide 07 inference rejection from the
//! archived SPEC-1383 concrete generic-own callable implementation gap.
use super::{OsStr, TestDirectory, fs, run};
use crate::bounded_iteration_run;
use std::path::Path;

const SOURCE: &str = r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun <T> id(own x: T): T { return x }
fun main(): Unit {
    block {
        val d = D(7)
        val f: move () -> Int = id(move { d.n })
        println("${f()} ${f()}")
    }
    println("tail")
}
"#;
const EXPECTED: &[u8] = b"7 7\ndrop 7\ntail\n";

fn fixture(text: &str) -> TestDirectory {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    fs::write(directory.join("src/main.ko"), text).unwrap();
    fs::write(
        directory.join("project.toml"),
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"generic-own-callable\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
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
    assert!(!directory.join(name).exists());
    assert!(!directory.join(&format!("{name}.dSYM")).exists());
    for dir in [directory.0.clone(), directory.join("src")] {
        assert!(fs::read_dir(dir).unwrap().all(|record| {
            !record
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains(".kovenc-")
        }));
    }
}

fn source_span(location: &serde_json::Value, start: usize, end: usize) {
    assert!(
        location["source"]
            .as_str()
            .is_some_and(|path| Path::new(path).file_name() == Some(OsStr::new("main.ko")))
    );
    assert_eq!(location["byte_start"].as_u64(), Some(start as u64));
    assert_eq!(location["byte_end"].as_u64(), Some(end as u64));
}

#[test]
fn generic_own_identity_bare_lambda_inference_requires_l0140() {
    // The original 262-byte source is unchanged. The actual L0140 is
    // correct: T is not a Function-shaped formal and cannot be inferred
    // from the lambda literal or the result's expected type.
    assert_eq!(SOURCE.len(), 262);
    assert_eq!(SOURCE.matches("id(move").count(), 1);
    let call = SOURCE.find("id(move").unwrap();
    let declaration = SOURCE.find("<T>").unwrap() + 1;
    let directory = fixture(SOURCE);
    for project in [false, true] {
        for build in [false, true] {
            let actual = invoke(&directory, project, build);
            println!("RCB05 bare-T project={project} build={build}: {actual:?}");
            assert!(!actual.status.success());
            assert!(actual.stdout.is_empty());
            no_artifact(&directory, project);
            let stderr = String::from_utf8_lossy(&actual.stderr);
            let diagnostic = stderr
                .lines()
                .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
                .find(|record| record["severity"] == "error")
                .expect("actual primary source diagnostic");
            assert_eq!(diagnostic["code"], "L0140", "{stderr}");
            source_span(&diagnostic["primary"], call, call + 2);
            let [label] = diagnostic["details"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|detail| detail["kind"] == "label")
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual unresolved type parameter label");
            };
            source_span(&label["location"], declaration, declaration + 1);
        }
    }
}

fn legal_control(name: &str, replacement: &str) {
    // Both versions use exactly the same class, generic declaration,
    // captured resource, call count and expected native cleanup order.
    const ORIGINAL: &str = "val f: move () -> Int = id(move { d.n })";
    assert_eq!(SOURCE.matches(ORIGINAL).count(), 1);
    let source = SOURCE.replace(ORIGINAL, replacement);
    legal_source(name, &source);
}

fn legal_source(name: &str, source: &str) {
    assert_ne!(source, SOURCE);
    println!("RCB05 {name} exact source:\n{source}");
    let directory = fixture(source);
    let mut blocked = Vec::new();
    for project in [false, true] {
        let checked = invoke(&directory, project, false);
        println!("RCB05 {name} project={project} check: {checked:?}");
        no_artifact(&directory, project);
        let built = invoke(&directory, project, true);
        println!("RCB05 {name} project={project} build: {built:?}");
        if !built.status.success() {
            no_artifact(&directory, project);
        }
        if !checked.status.success() || !built.status.success() {
            blocked.push(project);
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
        assert_eq!(
            native.status.code(),
            Some(0),
            "{name}/{project}: {native:?}"
        );
        assert_eq!(native.stdout, EXPECTED, "{name}/{project}");
        assert!(native.stderr.is_empty(), "{name}/{project}: {native:?}");
    }
    assert!(
        blocked.is_empty(),
        "{name}: unresolved actual entries: {blocked:?}"
    );
}

#[test]
fn generic_own_identity_explicit_move_callable_type_first_gate() {
    // Guide 03 permits function types in any type_ref; Guide 07 permits
    // explicit complete callable type arguments.
    legal_control(
        "explicit",
        "val f: move () -> Int = id<move () -> Int>(move { d.n })",
    );
}

#[test]
fn generic_own_identity_prebound_move_callable_first_gate() {
    // Guide 07 infers from already-typed non-lambda arguments, including
    // function values. This is ordinary owning Value delivery of a place.
    legal_control(
        "prebound",
        "val payload: move () -> Int = move { d.n }\n        val f: move () -> Int = id(payload)",
    );
}

#[test]
fn generic_own_identity_expression_body_move_callable_first_gate() {
    let source = SOURCE
        .replace(
            "fun <T> id(own x: T): T { return x }",
            "fun <T> id(own x: T): T = x",
        )
        .replace("id(move { d.n })", "id<move () -> Int>(move { d.n })");
    assert!(source.contains("fun <T> id(own x: T): T = x"));
    legal_source("expression-body", &source);
}

#[test]
fn generic_own_identity_legal_adjacent_is_not_admitted() {
    let exact = SOURCE.replace("id(move { d.n })", "id<move () -> Int>(move { d.n })");
    for (name, changed) in [
        ("computed-constructor", exact.replace("D(7)", "D(7 + 0)")),
        (
            "different-output",
            exact.replace("${f()} ${f()}", "${f()}-${f()}"),
        ),
    ] {
        assert_ne!(changed, exact);
        let directory = fixture(&changed);
        for project in [false, true] {
            let checked = invoke(&directory, project, false);
            assert!(
                checked.status.success(),
                "legal {name}/{project}: {checked:?}"
            );
            assert!(checked.stdout.is_empty() && checked.stderr.is_empty());
            no_artifact(&directory, project);
            let built = invoke(&directory, project, true);
            assert!(
                !built.status.success(),
                "out-of-contract {name}/{project} unexpectedly built"
            );
            assert!(built.stdout.is_empty());
            assert!(
                String::from_utf8_lossy(&built.stderr).contains("UnsupportedNode"),
                "{built:?}"
            );
            no_artifact(&directory, project);
        }
    }
}

// TM03b original generic nullable-container body; only the concrete seed is
// String. The ordinary caller must transfer that fresh owner to the worker.
#[test]
#[ignore = "TM03b public dual entry, explicit serialized acceptance"]
fn tm03b_string_nullable_array_on_both_native_entries() {
    super::assert_both_native_entries(
        r#"fun <T> nullable(own x: T): Int {
    val absent: T? = null
    val present: T? = x
    val empty: Array<T> = arrayOf()
    if (absent != null || present == null) { error("nullable presence mismatch") }
    return empty.size
}
fun main(): Unit {
    if (nullable<String>("fresh") == 0) { println("nullable-container-ok") }
}"#,
        b"nullable-container-ok\n",
    );
}

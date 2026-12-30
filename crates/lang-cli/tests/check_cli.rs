//! SPEC-0349 `kovenc check` 与 `kovenc --help` 的真实进程验收。

use std::{
    ffi::OsStr,
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn create() -> Self {
        let path = std::env::temp_dir().join(format!(
            "koven check cli test-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("test directory must be creatable");
        Self(path)
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn entries(&self) -> Vec<PathBuf> {
        let mut entries = fs::read_dir(&self.0)
            .expect("test directory listing")
            .map(|entry| entry.expect("directory entry").path())
            .collect::<Vec<_>>();
        entries.sort();
        entries
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("owned test directory must be removable");
    }
}

fn kovenc<const N: usize>(arguments: [&OsStr; N]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .args(arguments)
        .output()
        .expect("kovenc process must start")
}

const CLEAN: &str = "fun f(): Result<Int, String> = Ok(1)\n\
fun g(flag: Boolean): Result<Int, String> = if (flag) Result.Ok(2) else Err(\"bad\")\n\
fun score(result: Result<Int, String>): Int = when (result) {\n\
    is Ok -> result.success\n\
    is Err -> 0\n\
}\n\
fun main(): Unit {\n\
    val r = g(false)\n\
    if (r is Err) { println(\"err\") }\n\
    if (score(f()) == 1) { println(\"ok\") }\n\
}\n";

#[test]
fn interpolation_checks_the_canonical_display_interface() {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"display\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    for (text, errors) in [
        (
            r#"class Example() : Display {
    override fun toString(): String = "example"
}
fun <T : Display> format(value: T): String = "${value}"
fun main(): Unit { println(format(Example())); println(format(7)) }"#,
            0,
        ),
        (
            r#"class Plain() { fun toString(): String = "plain" }
fun <T> unbounded(value: T): String = "${value}"
fun tick(): Unit {}
fun main(): Unit {
    val callback: () -> Int = { 1 }
    println("${Plain()} ${callback} ${tick()}")
}"#,
            4,
        ),
        (
            r#"interface Display { fun toString(): String }
class Shadow() : Display {
    override fun toString(): String = "shadow"
}
fun main(): Unit { println("${Shadow()}") }"#,
            1,
        ),
        (r#"fun stop(): Int { println("${return 7}") }"#, 0),
    ] {
        fs::write(&source, text).unwrap();
        for output in [
            kovenc([OsStr::new("check"), source.as_os_str()]),
            kovenc([
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
        ] {
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert_eq!(
                output.status.code(),
                Some(i32::from(errors != 0)),
                "{text}\n{stderr}"
            );
            assert_eq!(
                stderr.matches("error[L0085]").count(),
                errors,
                "{text}\n{stderr}"
            );
            assert_eq!(stderr.matches("error[").count(), errors, "{text}\n{stderr}");
        }
    }
}

#[test]
fn clean_single_file_exits_zero_without_output_or_artifacts() {
    let directory = TestDirectory::create();
    let source = directory.join("clean.ko");
    fs::write(&source, CLEAN).expect("source write");
    let before = directory.entries();
    for format in ["--message-format=human", "--message-format=json"] {
        let output = kovenc([OsStr::new(format), OsStr::new("check"), source.as_os_str()]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
    let rooted = kovenc([
        OsStr::new("check"),
        source.as_os_str(),
        OsStr::new("--source-root"),
        directory.0.as_os_str(),
    ]);
    assert_eq!(rooted.status.code(), Some(0), "{rooted:?}");
    // check 不选择入口：没有 main 的文件同样通过。
    let library = directory.join("library.ko");
    fs::write(&library, "fun helper(): Result<Int, Int> = Err(2)\n").expect("source write");
    let library_output = kovenc([OsStr::new("check"), library.as_os_str()]);
    assert_eq!(library_output.status.code(), Some(0), "{library_output:?}");
    let mut expected = before;
    expected.push(library);
    expected.sort();
    assert_eq!(
        directory.entries(),
        expected,
        "check must not write artifacts"
    );
}

#[test]
fn long_short_circuit_condition_checks_in_both_source_modes() {
    let condition = format!("flag{}", " || flag".repeat(512));
    assert_short_circuit_condition_in_both_source_modes(&condition);
}

#[test]
fn grouped_left_short_circuit_condition_checks_in_both_source_modes() {
    let condition = format!("{}flag{} || flag", "(".repeat(128), " || flag)".repeat(128));
    assert_short_circuit_condition_in_both_source_modes(&condition);
}

#[test]
fn grouped_right_short_circuit_condition_checks_in_both_source_modes() {
    let condition = format!("{}flag{}", "flag || (".repeat(192), ")".repeat(192));
    assert_short_circuit_condition_in_both_source_modes(&condition);
}

fn assert_short_circuit_condition_in_both_source_modes(condition: &str) {
    let directory = TestDirectory::create();
    let program =
        format!("fun probe(flag: Boolean): Int {{ if ({condition}) {{ return 1 }}; return 0 }}\n");
    let single = directory.join("single.ko");
    fs::write(&single, &program).expect("single source write");
    fs::create_dir_all(directory.join("src/app")).expect("project source root");
    fs::write(
        directory.join("src/app/Main.ko"),
        format!("package app\n{program}"),
    )
    .expect("project source write");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"short-circuit\"\nsource-roots = [\"src\"]\n",
    )
    .expect("project manifest write");
    let outputs = [
        ("single", kovenc([OsStr::new("check"), single.as_os_str()])),
        (
            "project",
            kovenc([
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
        ),
    ];
    for (mode, output) in outputs {
        assert_eq!(
            output.status.code(),
            Some(0),
            "{mode}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty() && output.stderr.is_empty(),
            "{mode}: {output:?}"
        );
    }
}

#[test]
fn diagnostics_exit_one_and_render_like_build() {
    let directory = TestDirectory::create();
    let source = directory.join("broken.ko");
    fs::write(&source, "fun main(): Unit { missing }\n").expect("source write");
    let human = kovenc([OsStr::new("check"), source.as_os_str()]);
    assert_eq!(human.status.code(), Some(1), "{human:?}");
    assert!(human.stdout.is_empty());
    let human_text = String::from_utf8(human.stderr.clone()).expect("UTF-8 diagnostics");
    assert!(human_text.starts_with("error[L0080] "), "{human_text}");

    let built = kovenc([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        directory.join("program").as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(1), "{built:?}");
    assert_eq!(
        built.stderr, human.stderr,
        "check renders exactly like build"
    );

    let json = kovenc([
        OsStr::new("--message-format=json"),
        OsStr::new("check"),
        source.as_os_str(),
    ]);
    assert_eq!(json.status.code(), Some(1), "{json:?}");
    let records = String::from_utf8(json.stderr)
        .expect("JSON Lines")
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("JSON record"))
        .collect::<Vec<_>>();
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0]["code"], "L0080");

    let conflict = directory.join("conflict.ko");
    fs::write(&conflict, "fun Ok(): Unit {}\n").expect("source write");
    let conflicted = kovenc([OsStr::new("check"), conflict.as_os_str()]);
    assert_eq!(conflicted.status.code(), Some(1), "{conflicted:?}");
    assert!(
        String::from_utf8_lossy(&conflicted.stderr).starts_with("error[L0150] "),
        "{conflicted:?}"
    );
    assert!(!directory.join("program").exists());
}

#[test]
fn usage_and_operational_errors_exit_two() {
    let directory = TestDirectory::create();
    for arguments in [
        vec![OsStr::new("check")],
        vec![OsStr::new("check"), OsStr::new("--unknown")],
        vec![OsStr::new("check"), OsStr::new("--project")],
        vec![
            OsStr::new("check"),
            OsStr::new("a.ko"),
            OsStr::new("--entry"),
            OsStr::new("main"),
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .args(&arguments)
            .output()
            .expect("kovenc process must start");
        assert_eq!(output.status.code(), Some(2), "{arguments:?}: {output:?}");
        assert!(output.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("usage: kovenc check"),
            "{output:?}"
        );
    }
    let missing = directory.join("missing.ko");
    let unreadable = kovenc([OsStr::new("check"), missing.as_os_str()]);
    assert_eq!(unreadable.status.code(), Some(2), "{unreadable:?}");
    assert!(
        String::from_utf8_lossy(&unreadable.stderr).starts_with("error: check failed: cannot read"),
        "{unreadable:?}"
    );
    let manifest = directory.join("missing.toml");
    let project = kovenc([
        OsStr::new("check"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    assert_eq!(project.status.code(), Some(2), "{project:?}");
    assert!(
        String::from_utf8_lossy(&project.stderr)
            .starts_with("error: check failed: project load failed"),
        "{project:?}"
    );
}

#[test]
fn project_mode_checks_the_whole_unit() {
    let directory = TestDirectory::create();
    fs::create_dir_all(directory.join("src/app")).expect("project source root");
    fs::write(
        directory.join("src/app/Main.ko"),
        format!("package app\n{CLEAN}"),
    )
    .expect("project source write");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"check-project\"\nsource-roots = [\"src\"]\n",
    )
    .expect("project manifest write");
    let clean = kovenc([
        OsStr::new("check"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    assert_eq!(clean.status.code(), Some(0), "{clean:?}");
    assert!(
        clean.stdout.is_empty() && clean.stderr.is_empty(),
        "{clean:?}"
    );

    fs::write(
        directory.join("src/app/Other.ko"),
        "package app\nenum class Result { Only }\n",
    )
    .expect("conflicting source write");
    let conflicted = kovenc([
        OsStr::new("--message-format=json"),
        OsStr::new("check"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    assert_eq!(conflicted.status.code(), Some(1), "{conflicted:?}");
    let records = String::from_utf8(conflicted.stderr)
        .expect("JSON Lines")
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("JSON record"))
        .collect::<Vec<_>>();
    assert!(
        records.iter().any(|record| record["code"] == "L0150"),
        "{records:?}"
    );
}

#[test]
fn reviewed_frontend_contracts_reach_both_public_check_entries() {
    for (text, expected_code) in [
        ("fun missing(): Int { ({ -> return }) }", Some("L0088")),
        (
            "fun bad(flag: Boolean): Int { var x: Int? = 1;\n\
             if (x != null) { if (flag) { x = null; ({ -> return }) }; return x }; return 0 }",
            Some("L0084"),
        ),
        (
            "class Resource {\n\
             own fun consume(): Unit {}\n\
             own fun run(flag: Boolean): Unit { while (flag) { consume() } }\n\
             }",
            Some("L0131"),
        ),
        ("fun bad(): Unit { super<I>.async }", Some("L0002")),
        ("fun bad(): Unit { val x = 1 val y = 2 }", Some("L0169")),
        ("fun reject(value: List<Nothing>): Unit {}", Some("L0125")),
        ("fun reject(value: List<Copyable>): Unit {}", Some("L0125")),
        (
            r#"interface Action {
    fun <X> apply(): Int = 1
    fun toString(): String = "${this.apply<Nothing>()}"
}
class Actual(): Display, Action {
    override fun <Y> apply(): Int { val items = listOf<Y>(); return 2 }
}
fun <T: Display> show(value: T): String = "${value}"
fun main(): Unit { println(show(Actual())) }
"#,
            Some("L0125"),
        ),
        (
            "fun <T> fail(): List<T> = error(\"never\")\nfun entry(): Unit { fail<Nothing>() }",
            Some("L0125"),
        ),
        (
            "fun reject(value: List<Rc<Copyable>>): Unit {}",
            Some("L0125"),
        ),
        (
            "class Factory { fun <T> create(): Unit { val payload: List<T>? = null } }\nfun entry(): Unit { Factory().create<Nothing>() }",
            Some("L0125"),
        ),
        (
            "class Factory<T>(val payload: List<T>?)\nfun entry(): Unit { Factory<Nothing>(null) }",
            Some("L0125"),
        ),
        (
            "class Rotate<A, B, C>(val next: Rotate<B, C, List<A>>?)\nfun inspect(value: Rotate<Int, Int, Nothing>): Unit {}",
            Some("L0125"),
        ),
        (
            "class Phantom<T>(val value: Int)\nfun inspect(xs: List<Phantom<Nothing>>): Unit {}\nfun entry(): Unit { inspect(listOf(Phantom<Nothing>(1))) }",
            None,
        ),
        (
            "fun apply(action: (Int) -> Unit, value: Int): Unit { action(value) }\n\
             fun main(): Unit { var sum = 0; apply({ value -> sum = sum + value }, 1) }",
            None,
        ),
        (
            include_str!("fixtures/simple-assignment-0325/assignment_capture_conflict.ko"),
            Some("L0135"),
        ),
        (
            r#"fun clear(inout slot: String?): String { slot = null; return "text".clone() }
fun compare(inout slot: String?): Unit {
    when (slot) { null -> {}; else -> { if ((slot) == clear(&slot)) { println("same") } } }
}"#,
            Some("L0135"),
        ),
        (
            r#"fun clear(inout slot: String?): String { slot = null; return "text".clone() }
fun compare(inout slot: String?): Boolean { return (slot) == clear(&slot) }"#,
            Some("L0135"),
        ),
        (
            r#"class Inner(var text: String?)
class Outer(val inner: Inner)
fun view(borrow owner: Outer): borrow Outer from owner = owner
fun clear(inout owner: Outer): Nothing? { owner.inner.text = null; return null }
fun compare(): Boolean {
    var owner = Outer(Inner(null))
    borrow val alias = view(owner)
    return alias.inner.text == clear(&owner)
}"#,
            Some("L0135"),
        ),
        (
            r#"fun clear(inout slot: String?): Nothing? { slot = null; return null }
fun compare(inout slot: String?): Boolean { return (slot) == clear(&slot) }"#,
            Some("L0135"),
        ),
        (
            r#"fun view(borrow source: String?): borrow String? from source = source
fun conflict(inout slot: String?): Boolean {
    borrow val result = view(slot)
    slot = null
    return result != null
}"#,
            Some("L0135"),
        ),
        ("class R { own fun noop(): Unit {} }", None),
    ] {
        let directory = TestDirectory::create();
        fs::create_dir(directory.join("src")).unwrap();
        let source = directory.join("src/main.ko");
        fs::write(&source, text).unwrap();
        let manifest = directory.join("project.toml");
        fs::write(
            &manifest,
            "schema = \"koven.project\"\nversion = 1\n\
             [project]\nlanguage-version = \"1\"\nname = \"review\"\nsource-roots = [\"src\"]\n",
        )
        .unwrap();
        let before = directory.entries();
        for project in [false, true] {
            let output = if project {
                kovenc([
                    OsStr::new("--message-format=json"),
                    OsStr::new("check"),
                    OsStr::new("--project"),
                    manifest.as_os_str(),
                ])
            } else {
                kovenc([
                    OsStr::new("--message-format=json"),
                    OsStr::new("check"),
                    source.as_os_str(),
                ])
            };
            assert_eq!(
                output.status.code(),
                Some(i32::from(expected_code.is_some())),
                "{text}: {output:?}"
            );
            assert!(output.stdout.is_empty(), "{output:?}");
            let codes: Vec<_> = String::from_utf8(output.stderr)
                .unwrap()
                .lines()
                .map(|line| {
                    serde_json::from_str::<serde_json::Value>(line).unwrap()["code"].clone()
                })
                .collect();
            let expected: Vec<_> = expected_code
                .into_iter()
                .map(serde_json::Value::from)
                .collect();
            assert_eq!(codes, expected, "project={project}: {text}");
        }
        assert_eq!(
            directory.entries(),
            before,
            "check must not publish artifacts"
        );
        let source_entries = fs::read_dir(directory.join("src"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        assert_eq!(source_entries.as_slice(), std::slice::from_ref(&source));
        assert_eq!(fs::read(&source).unwrap(), text.as_bytes());
    }
}

#[test]
fn help_prints_full_usage_to_stdout() {
    for spelling in ["--help", "-h", "help"] {
        let output = kovenc([OsStr::new(spelling)]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        let text = String::from_utf8(output.stdout).expect("UTF-8 usage");
        assert!(text.starts_with("usage: kovenc"), "{text}");
        for form in [
            "kovenc check <source.ko> [--source-root <dir>]",
            "kovenc check --project <project.toml>",
            "kovenc build --project <project.toml>",
            "kovenc run <source.ko>",
            "kovenc format [--check] <path>",
        ] {
            assert!(text.contains(form), "{form}: {text}");
        }
    }
    let unknown = kovenc([OsStr::new("unknown")]);
    assert_eq!(unknown.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&unknown.stderr).contains(
        "expected `format`, `check`, `build`, `run`, `test`, `doc`, `source-set` or `help`"
    ));
}

#[test]
fn project_standard_source_key_collision_reports_user_diagnostic() {
    let directory = TestDirectory::create();
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        concat!(
            "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\n",
            "name = \"standard-collision\"\nsource-roots = [\"koven-std\"]\n",
        ),
    )
    .unwrap();
    let source = directory.join("koven-std/koven/core/result.ko");
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::write(
        &source,
        "package koven.core\nfun probe(): Unit { missing }\n",
    )
    .unwrap();
    let output = kovenc([
        OsStr::new("check"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "error[L0080] koven-std/koven/core/result.ko:2:21-2:28: unresolved name\n"
    );
}

#[test]
fn missing_pattern_closer_stops_single_and_project_before_recovery_and_output() {
    // Original ownership_structural source, unchanged. Recovery may retain L0080,
    // but both strict user entry points stop at the aggregated parser/name gate.
    let text = "value class Vault(private val hidden: Int, val open: Int)\n\
         fun reject(v: Vault): Int { val (open, hidden = v; return open }";
    let directory = TestDirectory::create();
    let root = directory.join("src");
    fs::create_dir(&root).unwrap();
    let source = root.join("broken.ko");
    fs::write(&source, text).unwrap();
    let manifest = directory.join("project.toml");
    let manifest_text = "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"missing-closer\"\nsource-roots = [\"src\"]\n";
    fs::write(&manifest, manifest_text).unwrap();
    let before = directory.entries();
    let mut common = None;
    for project in [false, true] {
        for build in [false, true] {
            let output = directory.join("program");
            let mut args = vec![
                OsStr::new("--message-format=json"),
                OsStr::new(if build { "build" } else { "check" }),
            ];
            if project {
                args.extend([OsStr::new("--project"), manifest.as_os_str()]);
            } else {
                args.push(source.as_os_str());
            }
            if build {
                args.extend([
                    OsStr::new("--entry"),
                    OsStr::new("absent"),
                    OsStr::new("-o"),
                    output.as_os_str(),
                ]);
            }
            let result = Command::new(env!("CARGO_BIN_EXE_kovenc"))
                .args(args)
                .output()
                .unwrap();
            assert_eq!(result.status.code(), Some(1), "{result:?}");
            assert!(result.stdout.is_empty());
            let stderr = String::from_utf8(result.stderr).unwrap();
            let mut records = stderr
                .lines()
                .map(|line| {
                    serde_json::from_str::<serde_json::Value>(line)
                        .expect("only structured language diagnostics, not InternalError")
                })
                .collect::<Vec<_>>();
            assert_eq!(records.len(), 1, "{stderr}");
            assert_eq!(records[0]["schema"], "koven.diagnostic");
            assert_eq!(records[0]["code"], "L0010");
            assert_eq!(records[0]["severity"], "error");
            // Primary/related source spelling differs between single/project; compare all
            // remaining fields, including byte range and diagnostic details.
            assert!(
                records[0]["primary"]["source"]
                    .as_str()
                    .unwrap()
                    .ends_with("broken.ko")
            );
            let source_name = records[0]["primary"]["source"].clone();
            let expected_source = if project {
                "src/broken.ko".to_owned()
            } else {
                assert!(source.is_absolute());
                source.to_string_lossy().into_owned()
            };
            assert_eq!(source_name, expected_source);

            assert_eq!(records[0]["primary"]["byte_start"], 104);
            assert_eq!(records[0]["primary"]["byte_end"], 104);
            let details = records[0]["details"].as_array_mut().unwrap();
            assert_eq!(details.len(), 1);
            assert_eq!(details[0]["kind"], "label");
            assert_eq!(details[0]["location"]["source"], source_name);
            assert_eq!(details[0]["location"]["byte_start"], 90);
            assert_eq!(details[0]["location"]["byte_end"], 91);
            details[0]["location"]["source"] = serde_json::Value::String("broken.ko".into());
            records[0]["primary"]["source"] = serde_json::Value::String("broken.ko".into());
            if let Some(expected) = &common {
                assert_eq!(&records, expected);
            } else {
                common = Some(records);
            }
            assert_eq!(
                directory.entries(),
                before,
                "no final staging or output in fixture directory"
            );
            assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
            assert_eq!(fs::read(&source).unwrap(), text.as_bytes());
            assert_eq!(fs::read(&manifest).unwrap(), manifest_text.as_bytes());
            assert!(!output.exists());
        }
    }
}

#[test]
fn discarded_result_reports_the_same_error_in_single_and_project_check() {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"must-use\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    for (statement, rejected) in [("make()", true), ("val ignored = make()", false)] {
        fs::write(
            &source,
            format!(
                "fun make(): Result<Int, String> = Ok(1)\nfun main() {{\n    {statement}\n}}\n"
            ),
        )
        .unwrap();
        for output in [
            kovenc([OsStr::new("check"), source.as_os_str()]),
            kovenc([
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
        ] {
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert_eq!(output.status.code(), Some(i32::from(rejected)), "{stderr}");
            assert!(output.stdout.is_empty());
            if rejected {
                assert_eq!(stderr.matches("error[").count(), 1, "{stderr}");
                assert!(
                    stderr.starts_with("error[L0171] ")
                        && stderr.contains("main.ko:3:5-3:11: Result value must be used"),
                    "{stderr}"
                );
                assert!(
                    stderr.contains(
                        "propagate with `?`, handle with `when`, or bind to a local `val`"
                    ),
                    "{stderr}"
                );
            } else {
                assert!(stderr.is_empty(), "{stderr}");
            }
        }
    }
}

#[test]
fn result_propagation_keeps_the_generic_sequence_layout_boundary() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(
        &source,
        r#"fun <T: Copyable> count(own result: Result<List<T>, String>): Result<Int, String> {
    val values = result?
    return Ok(values.size)
}"#,
    )
    .unwrap();
    let output = kovenc([OsStr::new("check"), source.as_os_str()]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(stderr.matches("error[").count(), 1, "{stderr}");
    assert!(
        stderr.contains("error[L0165]") && stderr.contains("error propagation"),
        "{stderr}"
    );
}

#[test]
fn float_compound_assignment_admits_a_captured_binding() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(
        &source,
        r#"fun main(): Unit {
    var outer = 2.0
    val retained = { outer += 1.0; println("capture") }
    val local = { var inner = 4.0; inner += 2.0; println("local") }
}
"#,
    )
    .unwrap();
    let output = kovenc([OsStr::new("check"), source.as_os_str()]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.is_empty(), "{stderr}");
}

/// SPEC-0923（E1b）：用户可见的 `kovenc check` 对解构 `Nothing` 源类型报 L0172，
/// 不再泄漏最终准入的兜底诊断 L0165；E1b 原见证（全分支 return 的局部初始化）通过。
#[test]
fn destructuring_a_nothing_initializer_reports_l0172_instead_of_l0165() {
    let directory = TestDirectory::create();
    let source = directory.join("destructure.ko");
    fs::write(
        &source,
        "fun test(flag: Boolean): Int {\n    val (a, b) = if (flag) return 1 else return 2\n}\n",
    )
    .expect("source write");
    let output = kovenc([OsStr::new("check"), source.as_os_str()]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_ne!(output.status.code(), Some(0), "{output:?}");
    assert!(stderr.starts_with("error[L0172] "), "{stderr}");
    assert!(!stderr.contains("L0165"), "{stderr}");

    let witness = directory.join("witness.ko");
    fs::write(
        &witness,
        "fun test(flag: Boolean): Int { val result = if (flag) return 1 else return 2 }\n",
    )
    .expect("source write");
    let output = kovenc([OsStr::new("check"), witness.as_os_str()]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
}

/// SPEC-0924：内建标量与可空源类型的解构同样报 L0172，不再泄漏兜底 L0165。
#[test]
fn destructuring_a_componentless_source_reports_l0172_instead_of_l0165() {
    let directory = TestDirectory::create();
    let source = directory.join("componentless.ko");
    fs::write(
        &source,
        "fun test(n: Int, s: String?) {\n    val (a, b) = n\n    val (c, d) = s\n}\n",
    )
    .expect("source write");
    let output = kovenc([OsStr::new("check"), source.as_os_str()]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_ne!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stderr.matches("error[L0172]").count(), 2, "{stderr}");
    assert!(!stderr.contains("L0165"), "{stderr}");
}

/// SPEC-1195（N03）：可空 `String?` / `Int?` 安全调用不存在的内建成员时报 L0080，
/// 不再泄漏最终准入的兜底诊断 L0165；`Int?` 上真实存在的 `toLong` 已在 SPEC-1196 中打通并检查通过。
/// SPEC-1407 起 `String?.length` 是内建安全成员，所以缺失成员改用 `missing`，`length` 移到正例。
#[test]
fn safe_call_missing_builtin_member_reports_l0080_instead_of_l0165() {
    let directory = TestDirectory::create();
    let missing = directory.join("missing.ko");
    fs::write(
        &missing,
        "fun a(s: String?): Int = s?.missing ?: -1\nfun b(s: String?): Int = s?.len() ?: -1\nfun c(x: Int?): Int = x?.missing ?: -1\n",
    )
    .expect("source write");
    let output = kovenc([OsStr::new("check"), missing.as_os_str()]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(stderr.matches("error[L0080]").count(), 3, "{stderr}");
    assert!(stderr.contains("receiver has no such member"), "{stderr}");
    assert!(!stderr.contains("L0165"), "{stderr}");

    let to_long = directory.join("tolong.ko");
    fs::write(
        &to_long,
        "fun f(x: Int?): Int { val a = x?.toLong() ?: -1L; return a.toInt() }\nfun g(s: String?): Int = s?.length ?: -1\n",
    )
    .expect("source write");
    let output = kovenc([OsStr::new("check"), to_long.as_os_str()]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
}

/// SPEC-1335：内建类型、类型参数上不存在的关联成员是用户错误（退出 1），不是内部错误（退出 2）；
/// 类型不匹配的 label 使用源码类型名，不输出内部编号。
#[test]
fn missing_associated_members_and_mismatches_are_reported_in_source_terms() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(
        &source,
        "class Cell<T>(val v: T)\n\
         fun <T> f(value: T): Unit { val a = T.of(1) }\n\
         fun main(): Unit {\n    val m = Int.MAX_VALUE\n    val l = List.of(1)\n    \
         val b: List<Cell<Int>> = 3\n}\n",
    )
    .expect("source write");
    let output = kovenc([OsStr::new("check"), source.as_os_str()]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    for position in ["2:39-2:41", "4:17-4:26", "5:18-5:20"] {
        assert!(
            stderr.contains(&format!("{position}: unresolved qualified name")),
            "{stderr}"
        );
    }
    assert_eq!(stderr.matches("error[").count(), 4, "{stderr}");
    assert!(
        stderr.contains("expected List<Cell<Int>>, found Int"),
        "{stderr}"
    );
}

/// SPEC-1335 P3：内建函数与重载组裸写、取成员、作值都是用户错误（退出 1），不是内部错误（退出 2）。
#[test]
fn bare_builtin_callables_are_reported_as_user_errors() {
    const MESSAGE: &str =
        "this function cannot be used as a value here; call it directly, as in `name(...)`";
    let directory = TestDirectory::create();
    for (index, body) in [
        "println",
        "mutableListOf",
        "val x = println.x",
        "val f = println",
        "val x = listOf.size",
        "val x: (String) -> Unit = println",
        "(println)(\"line\")",
        "listOf = 1",
        "println += 1",
        "val f = { println }",
        "val x = listOf(println)",
        "for (x in println) {}",
        "when (println) { else -> {} }",
        "println(\"${println}\")",
        "choose",
        "val x = choose.x",
    ]
    .into_iter()
    .enumerate()
    {
        let source = directory.join(&format!("case{index}.ko"));
        fs::write(
            &source,
            format!("fun choose(a: Int): Unit {{}}\nfun choose(a: String): Unit {{}}\nfun main(): Unit {{ {body} }}\n"),
        )
        .expect("source write");
        let output = kovenc([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{body}: {stderr}");
        assert!(stderr.contains("error[L"), "{body}: {stderr}");
        // 用户要能从文字看出写的是函数、需要调用。
        assert!(
            !stderr.contains("L0165") || stderr.contains(MESSAGE),
            "{body}: {stderr}"
        );
        if ["println", "val f = println", "val x = listOf.size"].contains(&body) {
            assert!(stderr.contains("error[L0165]"), "{body}: {stderr}");
        }
    }
}

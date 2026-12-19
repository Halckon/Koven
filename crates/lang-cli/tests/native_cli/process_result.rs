//! SPEC-0859 native process entry coverage, including the branches with no stdout operation.
use super::*;

#[test]
fn process_result_scalar_errors_use_existing_display_in_both_entries() {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).expect("project source root");
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"scalar-display\"\nsource-roots = [\"src\"]\n",
    )
    .expect("scalar Result project manifest");

    for (ty, error, expected) in [
        ("Byte", "(-128).toByte()", "-128"),
        ("Short", "(-32768).toShort()", "-32768"),
        ("Int", "-2147483647 - 1", "-2147483648"),
        ("Long", "-9223372036854775807L - 1L", "-9223372036854775808"),
        ("UByte", "255u.toUByte()", "255"),
        ("UShort", "65535u.toUShort()", "65535"),
        ("UInt", "4294967295u", "4294967295"),
        ("ULong", "18446744073709551615uL", "18446744073709551615"),
        // Float must round-trip at its own width even though the formatter accepts double.
        ("Float", "0.1f", "0.1"),
        ("Float", "-0.0f", "-0.0"),
        ("Float", "1.0f / 0.0f", "Infinity"),
        ("Double", "0.1 + 0.2", "0.30000000000000004"),
        ("Double", "10000000.0", "1.0E7"),
        ("Double", "0.0 / 0.0", "NaN"),
        ("Boolean", "true", "true"),
        ("Boolean", "false", "false"),
        ("Char", "'🚲'", "🚲"),
        ("Char", "'\\0'", "\0"),
    ] {
        fs::write(
            &source,
            format!("fun main(): Result<Unit, {ty}> {{ return Err({error}) }}\n"),
        )
        .expect("scalar Result source");
        let single = run([OsStr::new("run"), source.as_os_str()]);
        let project = run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("main"),
        ]);
        for (mode, result) in [("single", single), ("project", project)] {
            assert_eq!(result.status.code(), Some(1), "{ty} {mode}: {result:?}");
            assert!(result.stdout.is_empty(), "{ty} {mode}: {result:?}");
            assert_eq!(
                result.stderr,
                format!("error: {expected}\n").as_bytes(),
                "{ty} {mode}"
            );
        }
    }
}

#[test]
fn process_result_scalar_entry_cleans_up_locals_and_only_formats_err() {
    use std::{io::Read as _, process::Stdio};

    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).expect("project source root");
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"scalar-exit\"\nsource-roots = [\"src\"]\n",
    )
    .expect("scalar Result project manifest");
    fs::write(
        &source,
        r#"class Guard(val marker: String) {
    deinit() { println(this.marker) }
}

fun main(args: Array<String>): Result<Unit, Int> {
    val guard = Guard("drop")
    if (args.size == 0) { return Ok(println("body")) }
    println("body")
    return Err(-2147483647 - 1)
}
"#,
    )
    .expect("scalar Result source with local cleanup");

    for (project, mode) in [(false, "single"), (true, "project")] {
        let executable = directory.join(mode);
        let mut arguments = vec![OsStr::new("build")];
        if project {
            arguments.extend([
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("main"),
            ]);
        } else {
            arguments.push(source.as_os_str());
        }
        arguments.extend([OsStr::new("-o"), executable.as_os_str()]);
        let built = Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .args(arguments)
            .output()
            .expect("build scalar Result process");
        assert!(built.status.success(), "{mode}: {built:?}");

        for (args, code, expected) in [
            (&[][..], 0, b"body\ndrop\n".as_slice()),
            (
                &["error"][..],
                1,
                b"body\ndrop\nerror: -2147483648\n".as_slice(),
            ),
        ] {
            let (mut reader, writer) = std::io::pipe().expect("combined output pipe");
            let mut child = Command::new(&executable)
                .args(args)
                .stdout(Stdio::from(writer.try_clone().expect("stdout pipe")))
                .stderr(Stdio::from(writer))
                .spawn()
                .expect("run scalar Result process");
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).expect("read process output");
            let status = child.wait().expect("wait for scalar Result process");
            assert_eq!(status.code(), Some(code), "{mode}");
            assert_eq!(bytes, expected, "{mode}");
        }
    }
}

#[test]
fn process_result_unit_success_and_owned_error_preserve_streams() {
    let directory = TestDirectory::create();
    let source_root = directory.join("src");
    fs::create_dir(&source_root).expect("source root");
    let source = source_root.join("main.ko");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"process-result\"\nsource-roots = [\"src\"]\n",
    )
    .expect("Result project manifest");
    fs::write(
        &source,
        r#"fun evaluated(): Unit { println("success payload evaluated") }
fun main(): Result<Unit, String> = Ok(evaluated())
private fun selected(): Result<Unit, String> {
    println("stdout before error")
    return Err("界\0🦀".clone())
}
"#,
    )
    .expect("Result process source");
    let single = run([OsStr::new("run"), source.as_os_str()]);
    let project = run([
        OsStr::new("run"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("main"),
    ]);
    for success in [single, project] {
        assert_eq!(success.status.code(), Some(0), "{success:?}");
        assert_eq!(success.stdout, b"success payload evaluated\n");
        assert!(success.stderr.is_empty(), "{success:?}");
    }

    let failed = run([
        OsStr::new("run"),
        source.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("selected"),
    ]);
    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
    assert_eq!(failed.stdout, b"stdout before error\n");
    assert_eq!(failed.stderr, "error: 界\0🦀\n".as_bytes());

    let executable = directory.join("err-with-stderr-pipe");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("selected"),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert!(built.status.success(), "{built:?}");
    let (reader, writer) = std::io::pipe().expect("stderr pipe");
    drop(reader);
    let broken_stderr = Command::new(executable)
        .stderr(std::process::Stdio::from(writer))
        .output()
        .expect("launch with a broken stderr pipe");
    assert_eq!(broken_stderr.status.code(), Some(1), "{broken_stderr:?}");
    assert_eq!(broken_stderr.stdout, b"stdout before error\n");
}

#[test]
fn process_result_borrowed_argv_works_in_project_and_single_file() {
    let directory = TestDirectory::create();
    let root = directory.join("src");
    fs::create_dir_all(root.join("app")).expect("project source root");
    let source = root.join("app/Main.ko");
    fs::write(
        &source,
        r#"package app
internal fun main(args: Array<String>): Result<Unit, String> {
    println(args[0])
    return Err(args[1].clone())
}
"#,
    )
    .expect("Result argv source");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"process-result\"\nsource-roots = [\"src\"]\n",
    ).expect("project manifest write");
    let single = run([
        OsStr::new("run"),
        source.as_os_str(),
        OsStr::new("--source-root"),
        root.as_os_str(),
        OsStr::new("--"),
        OsStr::new("first"),
        OsStr::new("第二"),
    ]);
    let project = run([
        OsStr::new("run"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("app.main"),
        OsStr::new("--"),
        OsStr::new("first"),
        OsStr::new("第二"),
    ]);
    for output in [single, project] {
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert_eq!(output.stdout, b"first\n");
        assert_eq!(output.stderr, "error: 第二\n".as_bytes());
    }
}

#[test]
fn process_result_shape_requires_a_real_result_unit_and_display() {
    let directory = TestDirectory::create();
    for (name, text) in [
        (
            "wrong-success",
            "fun main(): Result<Int, String> = Err(\"error\")\n",
        ),
        (
            "no-display",
            "class Opaque()\nfun main(): Result<Unit, Opaque> = Err(Opaque())\n",
        ),
        (
            "lookalike",
            "enum class Outcome<T, E> { Good(value: T), Bad(error: E) }\nfun main(): Outcome<Unit, String> = Outcome.Bad(\"error\")\n",
        ),
    ] {
        let source = directory.join(&format!("{name}.ko"));
        fs::write(&source, text).expect("wrong Result process signature");
        let output = run([OsStr::new("run"), source.as_os_str()]);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("no supported conventional shape"),
            "{output:?}"
        );
    }
}

#[test]
fn process_result_nominal_display_borrows_owned_error_until_formatting_returns() {
    use std::{io::Read, process::Stdio};

    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).expect("project source root");
    let source = directory.join("src/main.ko");
    fs::write(
        &source,
        r#"class Trace(val label: String) : Display {
    override fun toString(): String {
        println("format")
        return label.clone()
    }
    deinit() { println("drop") }
}

fun main(): Result<Unit, Trace> {
    println("entry")
    return Err(Trace("错\0🦀".clone()))
}

fun success(): Result<Unit, Trace> = Ok(println("success"))
"#,
    )
    .expect("nominal Result process source");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"nominal-display\"\nsource-roots = [\"src\"]\n",
    )
    .expect("nominal Result project manifest");

    for (name, code, expected) in [
        ("main", 1, "entry\nformat\nerror: 错\0🦀\ndrop\n"),
        ("success", 0, "success\n"),
    ] {
        for project in [false, true] {
            let executable = directory.join(&format!("{name}-{project}"));
            let mut args = vec![OsStr::new("build")];
            if project {
                args.extend([OsStr::new("--project"), manifest.as_os_str()]);
            } else {
                args.push(source.as_os_str());
            }
            if project || name != "main" {
                args.extend([OsStr::new("--entry"), OsStr::new(name)]);
            }
            args.extend([OsStr::new("-o"), executable.as_os_str()]);
            let built = Command::new(env!("CARGO_BIN_EXE_kovenc"))
                .args(args)
                .output()
                .expect("build nominal Result process");
            assert!(
                built.status.success(),
                "{name}, project={project}: {built:?}"
            );

            let (mut reader, writer) = std::io::pipe().expect("combined output pipe");
            let mut child = Command::new(executable)
                .stdout(Stdio::from(writer.try_clone().expect("stdout pipe")))
                .stderr(Stdio::from(writer))
                .spawn()
                .expect("run nominal Result process");
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).expect("read process output");
            let status = child.wait().expect("wait for nominal Result process");
            assert_eq!(status.code(), Some(code), "{name}, project={project}");
            assert_eq!(bytes, expected.as_bytes(), "{name}, project={project}");
        }
    }
}

#[test]
fn process_result_copyable_enum_display_uses_the_err_tag_in_both_entries() {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).expect("project source root");
    let source = directory.join("src/main.ko");
    fs::write(
        &source,
        r#"enum class Label : Display {
    Item(value: Int), Other;
    override fun toString(): String {
        println("format")
        return "copyable enum"
    }
}

fun main(): Result<Unit, Label> {
    println("entry")
    return Err(Label.Item(7))
}

fun success(): Result<Unit, Label> = Ok(println("success"))
"#,
    )
    .expect("Copyable enum Result process source");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"enum-display\"\nsource-roots = [\"src\"]\n",
    ).expect("Copyable enum Result project manifest");
    for (entry, exit, stdout, stderr) in [
        (
            "main",
            1,
            &b"entry\nformat\n"[..],
            &b"error: copyable enum\n"[..],
        ),
        ("success", 0, &b"success\n"[..], &b""[..]),
    ] {
        for project in [false, true] {
            let args = if project {
                vec![OsStr::new("--project"), manifest.as_os_str()]
            } else {
                vec![source.as_os_str()]
            };
            let output = Command::new(env!("CARGO_BIN_EXE_kovenc"))
                .arg("run")
                .args(args)
                .args(["--entry", entry])
                .output()
                .expect("run Copyable enum Result process");
            assert_eq!(
                output.status.code(),
                Some(exit),
                "{entry}, project={project}: {output:?}"
            );
            assert_eq!(output.stdout, stdout, "{entry}, project={project}");
            assert_eq!(output.stderr, stderr, "{entry}, project={project}");
        }
    }
}

#[test]
fn process_result_move_only_enum_displays_then_drops_only_the_active_payload() {
    use std::{io::Read, process::Stdio};

    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).expect("project source root");
    let source = directory.join("src/main.ko");
    fs::write(
        &source,
        r#"class IssueTrail(val message: String) {
    deinit() { println(message) }
}

enum class Issue : Display {
    Message(detail: String, trail: IssueTrail), Code(code: Int);
    override fun toString(): String {
        println("format")
        return "owned 枚举\0".clone()
    }
}

fun main(): Result<Unit, Issue> {
    println("entry")
    return Err(Issue.Message("kept".clone(), IssueTrail("drop issue".clone())))
}

fun codeError(): Result<Unit, Issue> = Err(Issue.Code(7))
fun success(): Result<Unit, Issue> = Ok(println("success"))
"#,
    )
    .expect("MoveOnly enum Result process source");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"owned-enum-display\"\nsource-roots = [\"src\"]\n",
    )
    .expect("MoveOnly enum Result project manifest");

    for (entry, code, expected) in [
        (
            "main",
            1,
            "entry\nformat\nerror: owned 枚举\0\ndrop issue\n",
        ),
        ("codeError", 1, "format\nerror: owned 枚举\0\n"),
        ("success", 0, "success\n"),
    ] {
        for project in [false, true] {
            let executable = directory.join(&format!("{entry}-{project}"));
            let selector = if project {
                vec![OsStr::new("--project"), manifest.as_os_str()]
            } else {
                vec![source.as_os_str()]
            };
            let built = Command::new(env!("CARGO_BIN_EXE_kovenc"))
                .arg("build")
                .args(selector)
                .args([OsStr::new("--entry"), OsStr::new(entry)])
                .args([OsStr::new("-o"), executable.as_os_str()])
                .output()
                .expect("build MoveOnly enum Result process");
            assert!(
                built.status.success(),
                "{entry}, project={project}: {built:?}"
            );

            let (mut reader, writer) = std::io::pipe().expect("combined output pipe");
            let mut child = Command::new(executable)
                .stdout(Stdio::from(writer.try_clone().expect("stdout pipe")))
                .stderr(Stdio::from(writer))
                .spawn()
                .expect("run MoveOnly enum Result process");
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).expect("read process output");
            let status = child.wait().expect("wait for MoveOnly enum Result process");
            assert_eq!(status.code(), Some(code), "{entry}, project={project}");
            assert_eq!(bytes, expected.as_bytes(), "{entry}, project={project}");
        }
    }
}

#[test]
fn process_result_returns_whole_owned_carrier_from_active_when_arms() {
    let directory = TestDirectory::create();
    let source_root = directory.join("src");
    fs::create_dir(&source_root).expect("project source root");
    let source = source_root.join("main.ko");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        r#"schema = "koven.project"
version = 1
[project]
language-version = "1"
name = "active-result-return"
source-roots = ["src"]
"#,
    )
    .expect("project manifest");
    fs::write(
        &source,
        r#"class Issue(val message: String) : Display {
    override fun toString(): String {
        println("format issue")
        return message.clone()
    }
    deinit() { println("drop issue") }
}
class Guard(val label: String) { deinit() { println(this.label) } }

fun source(ok: Boolean): Result<Unit, Issue> {
    if (ok) { return Ok(println("select ok")) }
    return Err(Issue("original"))
}

fun forward(own result: Result<Unit, Issue>): Result<Unit, Issue> {
    val outer = Guard("drop outer")
    when (result) {
        is Ok -> {
            val branch = Guard("drop ok")
            println("ok arm")
            return (result)
        }
        is Err -> {
            val branch = Guard("drop err")
            println("err arm")
            return result
        }
    }
}

fun main(args: Array<String>): Result<Unit, Issue> = forward(source(args.size > 0))
"#,
    )
    .expect("Result with two returning active arms");
    use std::io::Read;
    use std::process::Stdio;
    for project in [false, true] {
        let executable = directory.join(if project {
            "project-entry"
        } else {
            "single-entry"
        });
        let selector = if project {
            vec![
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("main"),
            ]
        } else {
            vec![source.as_os_str()]
        };
        let built = Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .arg("build")
            .args(selector)
            .arg("-o")
            .arg(&executable)
            .output()
            .expect("build active Result return");
        assert!(built.status.success(), "project={project}: {built:?}");

        for (args, status, expected) in [
            (
                &[][..],
                1,
                &b"err arm\ndrop err\ndrop outer\nformat issue\nerror: original\ndrop issue\n"[..],
            ),
            (
                &["ok"][..],
                0,
                &b"select ok\nok arm\ndrop ok\ndrop outer\n"[..],
            ),
        ] {
            let (mut reader, writer) = std::io::pipe().expect("combined output pipe");
            let mut child = Command::new(&executable)
                .args(args)
                .stdout(Stdio::from(writer.try_clone().expect("stdout pipe")))
                .stderr(Stdio::from(writer))
                .spawn()
                .expect("run active Result branch");
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).expect("read merged output");
            assert_eq!(
                child.wait().expect("wait Result branch").code(),
                Some(status)
            );
            assert_eq!(bytes, expected);
        }
    }
}

#[test]
fn process_result_direct_display_on_active_error_keeps_the_original_owner() {
    let directory = TestDirectory::create();
    let source_root = directory.join("src");
    fs::create_dir(&source_root).expect("project source root");
    let source = source_root.join("main.ko");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"active-error-display\"\nsource-roots = [\"src\"]\n",
    )
    .expect("project manifest");
    fs::write(
        &source,
        r#"class Issue(val message: String) : Display {
    override fun toString(): String {
        println("format issue")
        return message.clone()
    }
    deinit() { println("drop issue") }
}
class Guard(val label: String) { deinit() { println(this.label) } }

fun source(ok: Boolean): Result<Unit, Issue> {
    if (ok) { return Ok(println("select ok")) }
    return Err(Issue("original"))
}

fun forward(own result: Result<Unit, Issue>): Result<Unit, Issue> {
    val outer = Guard("drop outer")
    when (result) {
        is Ok -> {
            val branch = Guard("drop ok")
            println("ok arm")
        }
        is Err -> {
            val branch = Guard("drop err")
            println(result.error.toString())
        }
    }
    return result
}

fun main(args: Array<String>): Result<Unit, Issue> = forward(source(args.size > 0))
"#,
    )
    .expect("direct Display on active Result error");
    let single = [source.as_os_str()].to_vec();
    let project = vec![
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("main"),
    ];
    for selector in [single, project] {
        let failed = Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .arg("run")
            .args(&selector)
            .output()
            .expect("run active error branch");
        assert_eq!(failed.status.code(), Some(1), "{failed:?}");
        assert_eq!(
            failed.stdout,
            b"format issue\noriginal\ndrop err\ndrop outer\nformat issue\ndrop issue\n"
        );
        assert_eq!(failed.stderr, b"error: original\n");

        let ok = Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .arg("run")
            .args(&selector)
            .args(["--", "ok"])
            .output()
            .expect("run active success branch");
        assert_eq!(ok.status.code(), Some(0), "{ok:?}");
        assert_eq!(ok.stdout, b"select ok\nok arm\ndrop ok\ndrop outer\n");
        assert!(ok.stderr.is_empty(), "{ok:?}");
    }
}

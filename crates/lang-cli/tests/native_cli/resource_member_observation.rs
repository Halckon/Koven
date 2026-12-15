use super::{OsStr, TestDirectory, fs, run};

const PROGRAM: &str = r#"
class Failure(val code: Int)
class Guard(val label: String) { deinit() { println(this.label) } }
value class Request(val observationFails: Boolean)
value class Lease(private val guard: Guard, private val observationFails: Boolean) {
    companion {
        fun acquire(request: Request): Result<Lease, Failure> =
            Ok(Lease(Guard("release"), request.observationFails))
    }
    fun inspect(): Result<Int, Failure> {
        if (this.observationFails) { return Err(Failure(11)) }
        return Ok(3)
    }
    own fun close(fail: Boolean): Result<Unit, Failure> {
        if (fail) { return Err(Failure(7)) }
        return Ok(println("close"))
    }
}
fun work(request: Request, move: Boolean, fail: Boolean): Result<Unit, Failure> {
    val lease = Lease.acquire(request)?
    val read = lease.inspect()?
    if (move) { lease.close(fail)? } else { println("retain") }
    return Ok(println("join"))
}
fun show(outcome: Result<Unit, Failure>): Unit {
    when (outcome) {
        is Ok -> println("ok")
        is Err -> println("err ${outcome.error.code}")
    }
}
fun main(): Unit {
    show(work(Request(true), true, false))
    show(work(Request(false), false, false))
    show(work(Request(false), true, false))
    show(work(Request(false), true, true))
}
"#;

fn ordinary_entries(program: &str, verb: &str) -> [std::process::Output; 2] {
    let dir = TestDirectory::create();
    let single = dir.join("single.ko");
    fs::write(&single, program).unwrap();
    fs::create_dir_all(dir.join("src/app")).unwrap();
    let (declarations, caller) = program.split_once("fun work(").unwrap();
    fs::write(
        dir.join("src/app/Types.ko"),
        format!("package app\n{declarations}"),
    )
    .unwrap();
    fs::write(
        dir.join("src/app/Main.ko"),
        format!("package app\nfun work({caller}"),
    )
    .unwrap();
    let manifest = dir.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"member-observation\"\nsource-roots = [\"src\"]\n",
    ).unwrap();
    let single = run([OsStr::new(verb), single.as_os_str()]);
    let project = if verb == "run" {
        run([
            OsStr::new(verb),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ])
    } else {
        run([
            OsStr::new(verb),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ])
    };
    [single, project]
}

#[test]
fn conditional_resource_fallible_member_observation_cleans_each_error_edge() {
    for output in ordinary_entries(PROGRAM, "run") {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(
            output.stdout,
            b"release\nerr 11\nretain\njoin\nrelease\nok\nclose\nrelease\njoin\nok\nrelease\nerr 7\n",
            "{output:?}"
        );
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}

#[test]
fn conditional_resource_continuation_preserves_errors_and_drop_order() {
    let program = PROGRAM
        .replace(
            "fun work(",
            "fun finish(move: Boolean): Unit { println(\"done ${move}\") }\nfun work(",
        )
        .replace(
            "lease.close(fail)? }",
            "lease.close(fail)?; println(\"closed early\") }",
        )
        .replace(
            "return Ok(println(\"join\"))",
            "println(\"end\")\n    return Ok(finish(move))",
        );
    for output in ordinary_entries(&program, "run") {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(
            output.stdout,
            b"release\nerr 11\nretain\nend\ndone false\nrelease\nok\nclose\nrelease\nclosed early\nend\ndone true\nok\nrelease\nerr 7\n",
            "{output:?}"
        );
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}

#[test]
fn conditional_resource_fallible_member_observation_does_not_permit_reuse_after_move() {
    let moved = PROGRAM.replace("return Ok(println(\"join\"))", "return lease.close(fail)");
    for output in ordinary_entries(&moved, "check") {
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("L0131"),
            "{output:?}"
        );
    }
}

#[test]
fn conditional_resource_nested_request_preserves_release_and_excludes_effectful_inputs() {
    let nested = PROGRAM
        .replace(
            "value class Request(",
            "enum class Shape { V4(a: UByte, b: UByte) }\nvalue class Request(val origin: Shape, ",
        )
        .replace("work(request: Request", "work(request: Boolean")
        .replace(
            "Lease.acquire(request)",
            "Lease.acquire(Request(Shape.V4(1u, 2u), request))",
        )
        .replace("work(Request(true)", "work(true")
        .replace("work(Request(false)", "work(false");
    for output in ordinary_entries(&nested, "run") {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(output.stdout, b"release\nerr 11\nretain\njoin\nrelease\nok\nclose\nrelease\njoin\nok\nrelease\nerr 7\n", "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
    let effect = nested
        .replace(
            "fun work(",
            "fun side(): UByte { println(\"side\"); return 1u }\nfun work(",
        )
        .replace("Shape.V4(1u,", "Shape.V4(side(),");
    for output in ordinary_entries(&effect, "check") {
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("deferred codegen facts"),
            "{output:?}"
        );
    }
}

#[test]
fn conditional_resource_user_source_named_like_standard_is_not_trusted() {
    let dir = TestDirectory::create();
    fs::create_dir_all(dir.join("koven-std/koven/net/demo")).unwrap();
    let source = dir.join("koven-std/koven/net/demo/net.ko");
    let program = PROGRAM.replace("Lease", "TcpListener");
    fs::write(&source, format!("package koven.net.demo\n{program}")).unwrap();
    let manifest = dir.join("project.toml");
    fs::write(&manifest, "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"not-standard\"\nsource-roots = [\"koven-std\"]\n").unwrap();
    let single = run([OsStr::new("check"), source.as_os_str()]);
    assert!(single.status.success(), "{single:?}");
    let project = run([
        OsStr::new("check"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    assert_eq!(project.status.code(), Some(2), "{project:?}");
    assert!(
        String::from_utf8_lossy(&project.stderr).contains("deferred codegen facts"),
        "{project:?}"
    );
}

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

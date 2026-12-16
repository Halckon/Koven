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

#[test]
fn conditional_resource_scalar_read_spans_either_side_of_if() {
    for position in ["if (move)", "return Ok(println(\"join\"))"] {
        let program = PROGRAM
            .replace(position, &format!("val n = 1; {position}"))
            .replace(
                "return Ok(println(\"join\"))",
                r#"println("count ${n}"); return Ok(println("join"))"#,
            );
        for output in ordinary_entries(&program, "run") {
            assert_eq!(output.status.code(), Some(0), "{position}: {output:?}");
            assert_eq!(
                output.stdout,
                b"release\nerr 11\nretain\ncount 1\njoin\nrelease\nok\nclose\nrelease\ncount 1\njoin\nok\nrelease\nerr 7\n",
                "{position}: {output:?}"
            );
            assert!(output.stderr.is_empty(), "{position}: {output:?}");
        }
    }
}

#[test]
fn conditional_resource_scalar_read_must_match_the_actual_binding() {
    let program = PROGRAM.replace(
        "return Ok(println(\"join\"))",
        r#"val n = 1; println("count ${read}"); return Ok(println("join"))"#,
    );
    for output in ordinary_entries(&program, "check") {
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("deferred codegen facts"),
            "{output:?}"
        );
    }
}

#[test]
fn conditional_resource_accepts_only_a_checked_pure_nullary_request() {
    let one = PROGRAM
        .replace("Lease.acquire(request)?", "Lease.acquire(prepared())?")
        .replace(
            "fun show(",
            "fun prepared(): Request = Request(false)\nfun show(",
        )
        .replace("    show(work(Request(true), true, false))\n", "");
    for result in ordinary_entries(&one, "run") {
        assert_eq!(result.status.code(), Some(0), "{result:?}");
        assert_eq!(
            result.stdout, b"retain\njoin\nrelease\nok\nclose\nrelease\njoin\nok\nrelease\nerr 7\n",
            "{result:?}"
        );
        assert!(result.stderr.is_empty(), "{result:?}");
    }
    let effect = one.replace(
        "fun prepared(): Request = Request(false)",
        "fun prepared(): Request { println(\"observable\"); return Request(false) }",
    );
    for result in ordinary_entries(&effect, "check") {
        assert_eq!(result.status.code(), Some(2), "{result:?}");
        assert!(
            String::from_utf8_lossy(&result.stderr).contains("deferred codegen facts"),
            "{result:?}"
        );
    }
}

#[test]
fn conditional_resource_shared_observation_between_acquisitions_cleans_each_exit() {
    let program = r#"
class Failure(val code: Int)
class FirstGuard { deinit() { println("drop first") } }
class SecondGuard { deinit() { println("drop second") } }
value class Request(val reject: Boolean)
value class Mode(val n: Int)
value class First(private val guard: FirstGuard, private val mode: Int) {
    companion {
        fun acquire(mode: Mode): Result<First, Failure> = Ok(First(FirstGuard(), mode.n))
    }
    fun request(): Result<Request, Failure> {
        println("read")
        if (this.mode == 1) { return Err(Failure(1)) }
        return Ok(Request(this.mode == 2))
    }
}
value class Second(private val guard: SecondGuard, private val bad: Boolean) {
    companion {
        fun acquire(req: Request): Result<Second, Failure> {
            if (req.reject) { return Err(Failure(2)) }
            return Ok(Second(SecondGuard(), false))
        }
    }
    own fun close(fail: Boolean): Result<Unit, Failure> {
        if (fail) { return Err(Failure(3)) }
        return Ok(println("close"))
    }
}
fun work(mode: Mode, flag: Boolean, fail: Boolean): Result<Unit, Failure> {
    val first = First.acquire(mode)?
    val req = first.request()?
    val second = Second.acquire(req)?
    if (flag) { second.close(fail)? }
    return Ok(done())
}
fun done(): Unit {}
fun report(outcome: Result<Unit, Failure>): Unit {
    when (outcome) {
        is Ok -> println("ok")
        is Err -> println("err ${outcome.error.code}")
    }
}
fun main(): Unit {
    report(work(Mode(1), true, false))
    report(work(Mode(2), true, false))
    report(work(Mode(0), false, false))
    report(work(Mode(0), true, false))
    report(work(Mode(0), true, true))
}
"#;
    for output in ordinary_entries(program, "run") {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(output.stdout, b"read\ndrop first\nerr 1\nread\ndrop first\nerr 2\nread\ndrop second\ndrop first\nok\nread\nclose\ndrop second\ndrop first\nok\nread\ndrop second\ndrop first\nerr 3\n", "{output:?}");
    }
    for changed in [
        program.replace("val req = first.request()", "var req = first.request()"),
        program.replace("Second.acquire(req)", "Second.acquire(Request(false))"),
    ] {
        for output in ordinary_entries(&changed, "check") {
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            assert!(
                String::from_utf8_lossy(&output.stderr).contains("deferred codegen facts"),
                "{output:?}"
            );
        }
    }
}

#[test]
fn conditional_third_borrowed_acquisition_releases_two_ordinary_peers() {
    let program = r#"
class Failure(val code: Int)
class FirstGuard { deinit() { println("drop first") } }
class SecondGuard { deinit() { println("drop second") } }
class ThirdGuard { deinit() { println("drop third") } }
value class Request(val reject: Boolean)
value class Mode(val n: Int)
value class First(private val guard: FirstGuard, private val mode: Int) {
    companion {
        fun acquire(mode: Mode): Result<First, Failure> = Ok(First(FirstGuard(), mode.n))
    }
    fun request(): Result<Request, Failure> {
        if (this.mode == 1) { return Err(Failure(1)) }
        return Ok(Request(this.mode == 2))
    }
    fun next(): Result<Third, Failure> {
        if (this.mode == 3) { return Err(Failure(3)) }
        return Ok(Third(ThirdGuard()))
    }
}
value class Second(private val guard: SecondGuard) {
    companion {
        fun acquire(req: Request): Result<Second, Failure> {
            if (req.reject) { return Err(Failure(2)) }
            return Ok(Second(SecondGuard()))
        }
    }
}
value class Third(private val guard: ThirdGuard) {
    own fun close(fail: Boolean): Result<Unit, Failure> {
        if (fail) { return Err(Failure(7)) }
        return Ok(println("close"))
    }
}
fun work(mode: Mode, flag: Boolean, fail: Boolean): Result<Unit, Failure> {
    val first = First.acquire(mode)?
    val req = first.request()?
    val second = Second.acquire(req)?
    val third = first.next()?
    if (flag) { third.close(fail)? }
    return Ok(done())
}
fun done(): Unit {}
fun report(outcome: Result<Unit, Failure>): Unit {
    when (outcome) {
        is Ok -> println("ok")
        is Err -> println("err ${outcome.error.code}")
    }
}
fun main(): Unit {
    report(work(Mode(1), true, false))
    report(work(Mode(2), true, false))
    report(work(Mode(3), true, false))
    report(work(Mode(0), false, false))
    report(work(Mode(0), true, false))
    report(work(Mode(0), true, true))
}
"#;
    for output in ordinary_entries(program, "run") {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(
            output.stdout,
            b"drop first\nerr 1\ndrop first\nerr 2\ndrop second\ndrop first\nerr 3\ndrop third\ndrop second\ndrop first\nok\nclose\ndrop third\ndrop second\ndrop first\nok\ndrop third\ndrop second\ndrop first\nerr 7\n",
            "{output:?}"
        );
    }
    for output in ordinary_entries(&program.replace("val third", "var third"), "check") {
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("deferred codegen facts"),
            "{output:?}"
        );
    }
}

#[test]
fn conditional_resource_post_join_acquisition_preserves_each_err_and_normal_exit() {
    let source = include_str!("fixtures/post_join_resource.ko");
    let expected = include_bytes!("fixtures/post_join_resource.stdout");
    for output in ordinary_entries(source, "run") {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(output.stdout.as_slice(), expected, "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
    let wrong_owner = source.replace("    server.close()?", "    client.close()?");
    for output in ordinary_entries(&wrong_owner, "check") {
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("L0131"),
            "{output:?}"
        );
    }
    let nested = source.replace("    server.close()?", "    if (move) { server.close()? }");
    for output in ordinary_entries(&nested, "check") {
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("deferred codegen facts"),
            "{output:?}"
        );
    }
}

#[test]
fn conditional_three_resources_with_two_opposite_closes_keep_exact_peer_order() {
    let program = r#"
class Failure(val code: Int)
class Guard(val label: String) { deinit() { println(this.label) } }
value class Request(val bad: Boolean)
value class Mode(val n: Int)
value class Listener(private val guard: Guard, private val mode: Int) {
    companion {
        fun acquire(mode: Mode): Result<Listener, Failure> =
            Ok(Listener(Guard("listener"), mode.n))
    }
    fun request(): Result<Request, Failure> {
        if (this.mode == 1) { return Err(Failure(1)) }
        return Ok(Request(this.mode == 4))
    }
    fun next(): Result<Stream, Failure> {
        if (this.mode == 2) { return Err(Failure(2)) }
        return Ok(Stream(Guard("server"), this.mode == 5))
    }
}
value class Stream(private val guard: Guard, private val bad: Boolean) {
    companion {
        fun acquire(req: Request): Result<Stream, Failure> =
            Ok(Stream(Guard("client"), req.bad))
    }
    own fun close(): Result<Unit, Failure> {
        if (this.bad) { return Err(Failure(3)) }
        return Ok(println("close"))
    }
}
fun work(mode: Mode, flag: Boolean): Result<Unit, Failure> {
    val listener = Listener.acquire(mode)?
    val req = listener.request()?
    val client = Stream.acquire(req)?
    val server = listener.next()?
    if (flag) { client.close()? }
    if (!flag) { server.close()? }
    return Ok(done())
}
fun done(): Unit {}
fun report(outcome: Result<Unit, Failure>): Unit {
    when (outcome) {
        is Ok -> println("ok")
        is Err -> println("err")
    }
}
fun main(): Unit {
    report(work(Mode(1), true))
    report(work(Mode(2), true))
    report(work(Mode(0), true))
    report(work(Mode(0), false))
    report(work(Mode(4), true))
    report(work(Mode(5), false))
}
"#;
    for output in ordinary_entries(program, "run") {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(
            output.stdout,
            b"listener\nerr\nclient\nlistener\nerr\nclose\nclient\nserver\nlistener\nok\nclose\nserver\nclient\nlistener\nok\nclient\nserver\nlistener\nerr\nserver\nclient\nlistener\nerr\n",
            "{output:?}"
        );
    }
    for output in ordinary_entries(&program.replace("!flag", "flag"), "check") {
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("deferred codegen facts"),
            "{output:?}"
        );
    }
}

#[test]
fn conditional_oldest_resource_survives_late_consuming_calls_only_on_ok() {
    let program = r#"
class Failure(val code: Int)
class FirstGuard { deinit() { println("drop first") } }
class PeerGuard(val id: Int) { deinit() { println("drop ${this.id}") } }
value class Request(val mode: Int)
value class First(private val guard: FirstGuard, private val mode: Int) {
    companion {
        fun acquire(input: Request): Result<First, Failure> = Ok(First(FirstGuard(), input.mode))
    }
    fun request(): Result<Request, Failure> {
        if (this.mode == 1) { return Err(Failure(1)) }
        return Ok(Request(this.mode))
    }
    fun next(): Result<Peer, Failure> {
        if (this.mode == 3) { return Err(Failure(3)) }
        return Ok(Peer(PeerGuard(3), this.mode == 5))
    }
    own fun close(): Result<Unit, Failure> {
        if (this.mode == 4) { return Err(Failure(4)) }
        return Ok(println("close first"))
    }
}
value class Peer(private val guard: PeerGuard, private val fail: Boolean) {
    companion {
        fun acquire(req: Request): Result<Peer, Failure> {
            if (req.mode == 2) { return Err(Failure(2)) }
            return Ok(Peer(PeerGuard(2), req.mode == 6))
        }
    }
    own fun close(): Result<Unit, Failure> {
        println("close peer")
        if (this.fail) { return Err(Failure(7)) }
        return Ok(done())
    }
}
fun work(mode: Request, flag: Boolean): Result<Unit, Failure> {
    val first = First.acquire(mode)?
    val req = first.request()?
    val second = Peer.acquire(req)?
    val third = first.next()?
    if (flag) { first.close()? }
    third.close()?
    second.close()?
    return Ok(done())
}
fun done(): Unit {}
fun report(outcome: Result<Unit, Failure>): Unit {
    when (outcome) {
        is Ok -> println("ok")
        is Err -> println("err ${outcome.error.code}")
    }
}
fun main(): Unit {
    report(work(Request(1), false))
    report(work(Request(2), false))
    report(work(Request(3), false))
    report(work(Request(4), true))
    report(work(Request(5), false))
    report(work(Request(6), false))
    report(work(Request(0), false))
    report(work(Request(0), true))
}
"#;
    for output in ordinary_entries(program, "run") {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(
            output.stdout,
            concat!(
                "drop first\nerr 1\ndrop first\nerr 2\ndrop 2\ndrop first\nerr 3\n",
                "drop first\ndrop 3\ndrop 2\nerr 4\n",
                "close peer\ndrop 3\ndrop 2\ndrop first\nerr 7\n",
                "close peer\ndrop 3\nclose peer\ndrop 2\ndrop first\nerr 7\n",
                "close peer\ndrop 3\nclose peer\ndrop 2\ndrop first\nok\n",
                "close first\ndrop first\nclose peer\ndrop 3\nclose peer\ndrop 2\nok\n",
            )
            .as_bytes(),
            "{output:?}"
        );
        assert!(output.stderr.is_empty(), "{output:?}");
    }
    let reordered = program.replace(
        "third.close()?\n    second.close()?",
        "second.close()?\n    third.close()?",
    );
    for output in ordinary_entries(&reordered, "check") {
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("deferred codegen facts"),
            "{output:?}"
        );
    }
}

#[test]
fn conditional_resource_terminal_scalar_and_ordered_output_preserve_exit_order() {
    let terminal = PROGRAM
        .replace(" else { println(\"retain\") }", "")
        .replace(
            "return Ok(println(\"join\"))",
            "val n = 1; return Ok(println(\"join\"))",
        );
    for output in ordinary_entries(&terminal, "run") {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(
            output.stdout,
            b"release\nerr 11\njoin\nrelease\nok\nclose\nrelease\njoin\nok\nrelease\nerr 7\n",
            "{output:?}"
        );
    }
    let scalar_comparison = r#"
class Failure(val code: Int)
class Guard(val label: String) { deinit() { println(this.label) } }
value class Request(val port: UShort)
value class First(private val guard: Guard) {
    companion {
        fun acquire(req: Request): Result<First, Failure> = Ok(First(Guard("first")))
    }
    fun address(): Result<Request, Failure> = Ok(Request(65535u))
}
value class Second(private val guard: Guard) {
    companion {
        fun acquire(req: Request): Result<Second, Failure> = Ok(Second(Guard("second")))
    }
    own fun close(): Result<Unit, Failure> = Ok(println("close"))
}
fun work(flag: Boolean): Result<Unit, Failure> {
    val first = First.acquire(Request(0u))?
    val addr = first.address()?
    val second = Second.acquire(addr)?
    if (flag) { second.close()? }
    println("${addr.port > 0u}")
    return Ok(done())
}
fun done(): Unit {}
fun main(): Unit {
    val first = work(true)
    val second = work(false)
    if (first is Ok && second is Ok) { println("ok") } else { println("err") }
}
"#;
    for output in ordinary_entries(scalar_comparison, "run") {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(
            output.stdout,
            b"close\nsecond\ntrue\nfirst\ntrue\nsecond\nfirst\nok\n"
        );
    }
    for rejected in [
        terminal.replace("val n = 1", "var n = 1"),
        terminal.replace(
            "return Ok(println(\"join\"))",
            "return Ok(println(\"${n}\"))",
        ),
        scalar_comparison.replace("addr.port > 0u", "(addr.port + 0u) > 0u"),
        scalar_comparison.replace("addr.port > 0u", "addr.port > 0u && flag"),
    ] {
        for output in ordinary_entries(&rejected, "check") {
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            assert!(
                String::from_utf8_lossy(&output.stderr).contains("deferred codegen facts"),
                "{output:?}"
            );
        }
    }
}

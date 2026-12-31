use super::*;

#[test]
fn conditional_own_result_borrows_exact_copyable_request_formal() {
    let project = TestProject::create("conditional-own-result-request-formal");
    let manifest = project.manifest(&["src"]);
    let resource = r#"
class Failure(val code: Int)
class Guard(val label: String) { deinit() { println(this.label) } }
value class Request(val rejects: Boolean)
value class Wrapper(private val guard: Guard) {
    companion {
        fun acquire(request: Request): Result<Wrapper, Failure> {
            if (request.rejects) { return Err(Failure(11)) }
            return Ok(Wrapper(Guard("release")))
        }
    }
    own fun consume(fail: Boolean): Result<Unit, Failure> {
        if (fail) { return Err(Failure(7)) }
        return Ok(println("consume"))
    }
}
"#;
    let caller = r#"
fun work(request: Request, flag: Boolean, fail: Boolean): Result<Unit, Failure> {
    val original = Wrapper.acquire(request)?
    if (flag) { original.consume(fail)? } else { println("retain") }
    return Ok(println("join"))
}
fun show(outcome: Result<Unit, Failure>): Unit {
    println("caller received")
    when (outcome) {
        is Ok -> println("ok")
        is Err -> println("err ${outcome.error.code}")
    }
}
fun main(): Unit {
    show(work(Request(true), true, false))
    val request = Request(false)
    show(work(request, false, false))
    show(work(request, true, false))
    show(work(request, true, true))
}
"#;
    let single = project.join("single.ko");
    project.write("single.ko", &format!("{resource}{caller}"));
    project.write("src/app/Resource.ko", &format!("package app\n{resource}"));
    project.write("src/app/Caller.ko", &format!("package app\n{caller}"));
    for output in [
        run([OsStr::new("run"), single.as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]),
    ] {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(
            output.stdout,
            b"caller received\nerr 11\nretain\njoin\nrelease\ncaller received\nok\nconsume\nrelease\njoin\ncaller received\nok\nrelease\ncaller received\nerr 7\n",
            "{output:?}"
        );
        assert!(output.stderr.is_empty(), "{output:?}");
    }

    // Even if the call continues on Ok, that edge no longer owns the receiver.
    let moved = caller.replace(
        "return Ok(println(\"join\"))",
        "return original.consume(fail)",
    );
    project.write("single.ko", &format!("{resource}{moved}"));
    project.write("src/app/Caller.ko", &format!("package app\n{moved}"));
    for output in [
        run([OsStr::new("check"), single.as_os_str()]),
        run([
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ]),
    ] {
        assert!(!output.status.success(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("L0131"),
            "{output:?}"
        );
    }

    // Neither an explicit owning formal nor a field projection is this receipt.
    let owned = caller.replace(
        "fun work(request: Request,",
        "fun work(own request: Request,",
    );
    let projected_source = format!("{resource}\nvalue class OuterRequest(val inner: Request)\n");
    let projected = caller
        .replace(
            "fun work(request: Request,",
            "fun work(request: OuterRequest,",
        )
        .replace(
            "Wrapper.acquire(request)?",
            "Wrapper.acquire(request.inner)?",
        )
        .replace("work(Request(true),", "work(OuterRequest(Request(true)),")
        .replace(
            "val request = Request(false)",
            "val request = OuterRequest(Request(false))",
        );
    for (declarations, caller) in [(resource, owned), (projected_source.as_str(), projected)] {
        project.write("single.ko", &format!("{declarations}{caller}"));
        project.write(
            "src/app/Resource.ko",
            &format!("package app\n{declarations}"),
        );
        project.write("src/app/Caller.ko", &format!("package app\n{caller}"));
        for output in [
            run([OsStr::new("check"), single.as_os_str()]),
            run([
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
        ] {
            // SPEC-1576: conditional owner drop slots admit these programs cleanly.
            assert!(
                output.status.success() && output.stderr.is_empty(),
                "{output:?}"
            );
        }
    }
}

#[test]
fn conditional_own_result_keeps_resource_on_the_real_implicit_edge() {
    let project = TestProject::create("conditional-own-result-implicit-else");
    let manifest = project.manifest(&["src"]);
    let resource = r#"
class Failure(val code: Int)
class Guard(val label: String) { deinit() { println(this.label) } }
value class Request(val rejects: Boolean)
value class Wrapper(private val guard: Guard) {
    companion {
        fun acquire(request: Request): Result<Wrapper, Failure> {
            if (request.rejects) { return Err(Failure(11)) }
            return Ok(Wrapper(Guard("release")))
        }
    }
    own fun consume(fail: Boolean): Result<Unit, Failure> {
        if (fail) { return Err(Failure(7)) }
        return Ok(println("consume"))
    }
}
"#;
    let caller = r#"
fun work(request: Request, flag: Boolean, fail: Boolean): Result<Unit, Failure> {
    val original = Wrapper.acquire(request)?
    if (flag) { original.consume(fail)? }
    return Ok(println("join"))
}
fun show(outcome: Result<Unit, Failure>): Unit {
    println("caller received")
    when (outcome) {
        is Ok -> println("ok")
        is Err -> println("err ${outcome.error.code}")
    }
}
fun main(): Unit {
    show(work(Request(true), true, false))
    val request = Request(false)
    show(work(request, false, false))
    show(work(request, true, false))
    show(work(request, true, true))
}
"#;
    let single = project.join("single.ko");
    project.write("single.ko", &format!("{resource}{caller}"));
    project.write("src/app/Resource.ko", &format!("package app\n{resource}"));
    project.write("src/app/Caller.ko", &format!("package app\n{caller}"));
    for output in [
        run([OsStr::new("run"), single.as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]),
    ] {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(
            output.stdout,
            b"caller received\nerr 11\njoin\nrelease\ncaller received\nok\nconsume\nrelease\njoin\ncaller received\nok\nrelease\ncaller received\nerr 7\n",
            "{output:?}"
        );
        assert!(output.stderr.is_empty(), "{output:?}");
    }

    // Even if the call continues on Ok, that edge no longer owns the receiver.
    let moved = caller.replace(
        "return Ok(println(\"join\"))",
        "return original.consume(fail)",
    );
    project.write("single.ko", &format!("{resource}{moved}"));
    project.write("src/app/Caller.ko", &format!("package app\n{moved}"));
    for output in [
        run([OsStr::new("check"), single.as_os_str()]),
        run([
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ]),
    ] {
        assert!(!output.status.success(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("L0131"),
            "{output:?}"
        );
    }
}

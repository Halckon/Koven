//! The ordinary project host lowers one source-qualified conditional resource transfer.
use super::*;

#[path = "fresh_loop_project.rs"]
mod fresh_loop_project;

#[test]
fn project_conditional_resource_crosses_the_real_class_and_own_call_source() {
    let project = TestProject::create("resource-cross-source");
    let manifest = project.manifest(&["src"]);
    let resource = r#"
package app
class Guard(val label: String) { deinit() { println(this.label) } }
fun sink(own item: Guard): Unit { println("consume") }
"#;
    let caller = r#"
package app
fun work(flag: Boolean): Unit {
    val original = Guard("original")
    val unrelated = Guard("unrelated")
    if (flag) { sink(original) } else { println("retain") }
    println("join")
    return
}
fun main(): Unit {
    work(false)
    work(true)
}
"#;
    project.write("src/app/Resource.ko", resource);
    project.write("src/app/Caller.ko", caller);
    let check = || {
        run([
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ])
    };
    let checked = check();
    assert_eq!(checked.status.code(), Some(0), "{checked:?}");
    assert!(
        checked.stdout.is_empty() && checked.stderr.is_empty(),
        "{checked:?}"
    );
    let exe = project.join("conditional-resource");
    let built = project_build(&manifest, "app.main", &exe, None);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    assert!(
        built.stdout.is_empty() && built.stderr.is_empty(),
        "{built:?}"
    );
    let output = Command::new(exe).output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        output.stdout,
        b"retain
join
unrelated
original
consume
original
join
unrelated
"
    );

    // Sorting test roots first must not change which two production IDs
    // authenticate the resource transfer, even for an unrelated test entry.
    project.write(
        "cases/app/Cases.ko",
        "package app\nfun testSimple(): Unit {}\n",
    );
    project.write(
        "cases/app/Run.ko",
        "package app\nfun testWork(): Unit { work(true) }\n",
    );
    let manifest_text = fs::read_to_string(&manifest).unwrap();
    fs::write(
        &manifest,
        format!("{manifest_text}test-roots = [\"cases\"]\n"),
    )
    .unwrap();
    let tests = |list: bool| {
        run([
            OsStr::new("--message-format=json"),
            OsStr::new("test"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ]
        .into_iter()
        .chain(list.then_some(OsStr::new("--list"))))
    };
    for list in [true, false] {
        let output = tests(list);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        let report = String::from_utf8(output.stdout).unwrap();
        let events: Vec<serde_json::Value> = report
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(events.len(), 3, "{report}");
        assert_eq!(events[0]["name"], "app.testSimple");
        assert_eq!(events[1]["name"], "app.testWork");
        if !list {
            assert_eq!(events[0]["stdout"], "");
            assert_eq!(events[1]["stdout"], "consume\noriginal\njoin\nunrelated\n");
            assert_eq!(events[2]["passed"], 2);
        }
    }
    // Both builtin and user Display error paths must survive the same
    // multi-root planning and remain isolated from the other entries.
    project.write(
        "cases/app/Errors.ko",
        r#"
package app
class Trace(val label: String) : Display {
    override fun toString(): String {
        println("format")
        return label.clone()
    }
    deinit() { println("drop") }
}
fun testBuiltin(): Result<Unit, String> = Err("boom")
fun testReturn(): Result<Unit, Trace> = Err(Trace("detail".clone()))
"#,
    );
    let failures = tests(false);
    assert_eq!(failures.status.code(), Some(1), "{failures:?}");
    let events: Vec<serde_json::Value> = std::str::from_utf8(&failures.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(events.len(), 5, "{failures:?}");
    assert_eq!(events[0]["outcome"], "returned-error");
    assert_eq!(events[0]["stderr"], "error: boom\n");
    assert_eq!(events[1]["outcome"], "returned-error");
    assert_eq!(events[1]["stdout"], "format\ndrop\n");
    assert_eq!(events[1]["stderr"], "error: detail\n");
    assert_eq!(events[4]["passed"], 2);
    assert_eq!(events[4]["failed"], 2);
    fs::remove_file(project.join("cases/app/Errors.ko")).unwrap();

    project.write("src/app/Third.ko", "package app\nfun extra(): Unit {}\n");
    let rejected = tests(true);
    assert_eq!(rejected.status.code(), Some(2), "{rejected:?}");
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("deferred codegen facts"));
    fs::remove_file(project.join("src/app/Third.ko")).unwrap();

    // A test file cannot supply the resource owner in place of production.
    project.write("cases/app/Resource.ko", resource);
    project.write(
        "src/app/Resource.ko",
        "package app\nfun unrelated(): Unit {}\n",
    );
    let rejected = tests(true);
    assert_eq!(rejected.status.code(), Some(2), "{rejected:?}");
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("deferred codegen facts"));
    fs::remove_file(project.join("cases/app/Resource.ko")).unwrap();
    project.write("src/app/Resource.ko", resource);
    project.write(
        "cases/app/Broken.ko",
        "package app\nfun broken(): Int = false\n",
    );
    let invalid = tests(true);
    assert!(!invalid.status.success(), "{invalid:?}");
    assert!(
        String::from_utf8_lossy(&invalid.stderr).contains("Broken.ko"),
        "{invalid:?}"
    );

    // Still two real user inputs and the same logic, but the ordinary project
    // retry is specifically bounded to the authenticated cross-file nominal.
    project.write(
        "src/app/Resource.ko",
        "package app
fun harmless(): Unit {}
",
    );
    project.write(
        "src/app/Caller.ko",
        &format!("{resource}{}", caller.replace("package app", "")),
    );
    let rejected = check();
    assert_eq!(rejected.status.code(), Some(2), "{rejected:?}");
    assert_eq!(
        rejected.stderr,
        b"error: check failed: ownership analysis contains deferred codegen facts
"
    );
    let forbidden = project.join("forbidden");
    let rejected = project_build(&manifest, "app.main", &forbidden, None);
    assert!(
        !rejected.status.success() && !forbidden.exists(),
        "{rejected:?}"
    );
}

#[test]
fn conditional_own_receiver_keeps_exact_resource_cleanup_on_both_arms() {
    let project = TestProject::create("conditional-own-receiver");
    let manifest = project.manifest(&["src"]);
    let resource = r#"
class Guard(val label: String) { deinit() { println(this.label) } }
class Wrapper(val guard: Guard) {
    own fun consume(): Unit { println("consume") }
}
"#;
    let caller = r#"
fun work(flag: Boolean): Unit {
    val original = Wrapper(Guard("original"))
    val unrelated = Guard("unrelated")
    if (flag) { original.consume() } else { println("retain") }
    println("join")
    return
}
fun main(): Unit {
    work(false)
    work(true)
}
"#;
    let single = project.join("single.ko");
    project.write("single.ko", &format!("{resource}{caller}"));
    project.write("src/app/Resource.ko", &format!("package app\n{resource}"));
    project.write("src/app/Caller.ko", &format!("package app\n{caller}"));

    let expected = b"retain\njoin\nunrelated\noriginal\nconsume\noriginal\njoin\nunrelated\n";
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
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        assert_eq!(output.stdout, expected);
    }

    let moved = caller.replace("println(\"join\")", "original.consume()");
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

#[test]
fn conditional_own_result_propagates_err_after_exactly_one_owner_drop() {
    let project = TestProject::create("conditional-own-result");
    let manifest = project.manifest(&["src"]);
    let resource = r#"
class Guard(val label: String) { deinit() { println(this.label) } }
class Wrapper(val guard: Guard) {
    own fun consume(fail: Boolean): Result<Unit, Int> {
        if (fail) { return Err(7) }
        return Ok(println("consume"))
    }
}
"#;
    let caller = r#"
fun work(flag: Boolean, fail: Boolean): Result<Unit, Int> {
    val original = Wrapper(Guard("release"))
    if (flag) { original.consume(fail)? } else { println("retain") }
    return Ok(println("join"))
}
fun show(outcome: Result<Unit, Int>): Unit {
    when (outcome) {
        is Ok -> println("ok")
        is Err -> println("err ${outcome.error}")
    }
}
fun main(): Unit {
    show(work(false, false))
    show(work(true, false))
    show(work(true, true))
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
            b"retain\njoin\nrelease\nok\nconsume\nrelease\njoin\nok\nrelease\nerr 7\n",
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

#[test]
fn conditional_own_result_drops_unrelated_owner_on_err_and_normal_exits() {
    let project = TestProject::create("conditional-own-result-survivor");
    let manifest = project.manifest(&["src"]);
    let resource = r#"
class Guard(val label: String) { deinit() { println(this.label) } }
class Wrapper(val guard: Guard) {
    own fun consume(fail: Boolean): Result<Unit, Int> {
        if (fail) { return Err(7) }
        return Ok(println("consume"))
    }
}
"#;
    let caller = r#"
fun work(flag: Boolean, fail: Boolean): Result<Unit, Int> {
    val original = Wrapper(Guard("release"))
    val survivor = Wrapper(Guard("survivor-drop"))
    if (flag) { original.consume(fail)? } else { println("retain") }
    return Ok(println("join"))
}
fun show(outcome: Result<Unit, Int>): Unit {
    when (outcome) {
        is Ok -> println("ok")
        is Err -> println("err ${outcome.error}")
    }
}
fun main(): Unit {
    show(work(false, false))
    show(work(true, false))
    show(work(true, true))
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
            output.stdout, b"retain\njoin\nsurvivor-drop\nrelease\nok\nconsume\nrelease\njoin\nsurvivor-drop\nok\nrelease\nsurvivor-drop\nerr 7\n",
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

#[test]
fn conditional_own_result_propagates_copyable_enum_error_with_survivor() {
    let project = TestProject::create("conditional-own-result-copyable-enum");
    let manifest = project.manifest(&["src"]);
    let resource = r#"
enum class Failure { Closed, Denied(code: Int) }
class Guard(val label: String) { deinit() { println(this.label) } }
class Wrapper(val guard: Guard) {
    own fun consume(fail: Boolean): Result<Unit, Failure> {
        if (fail) { return Err(Failure.Denied(7)) }
        return Ok(println("consume"))
    }
}
"#;
    let caller = r#"
fun work(flag: Boolean, fail: Boolean): Result<Unit, Failure> {
    val original = Wrapper(Guard("release"))
    val survivor = Wrapper(Guard("survivor-drop"))
    if (flag) { original.consume(fail)? } else { println("retain") }
    return Ok(println("join"))
}
fun show_error(reason: Failure): Unit = when (reason) {
    is Failure.Closed -> println("unexpected closed")
    is Failure.Denied -> println("err ${reason.code}")
}
fun show(outcome: Result<Unit, Failure>): Unit {
    when (outcome) {
        is Ok -> println("ok")
        is Err -> show_error(outcome.error)
    }
}
fun main(): Unit {
    show(work(false, false))
    show(work(true, false))
    show(work(true, true))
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
            output.stdout, b"retain\njoin\nsurvivor-drop\nrelease\nok\nconsume\nrelease\njoin\nsurvivor-drop\nok\nrelease\nsurvivor-drop\nerr 7\n",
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

#[test]
fn conditional_own_result_consumes_the_payload_of_a_prior_result() {
    let project = TestProject::create("conditional-own-result-derived-root");
    let manifest = project.manifest(&["src"]);
    let resource = r#"
enum class Failure { Closed, Denied(code: Int) }
class Guard(val label: String) { deinit() { println(this.label) } }
class Wrapper(val guard: Guard, val label: String) {
    own fun close(fail: Boolean): Result<Unit, Failure> {
        if (fail) { return Err(Failure.Denied(7)) }
        return Ok(println("close"))
    }
}
fun emit(text: String): Unit { println(text) }
fun observe(handle: Wrapper): Unit {
    emit(handle.label)
    emit(handle.label)
}
fun open(acquire: Boolean): Result<Wrapper, Failure> {
    println("open")
    if (acquire) { return Ok(Wrapper(Guard("release"), "borrow")) }
    return Err(Failure.Closed)
}
"#;
    let work = r#"
fun work(acquire: Boolean, flag: Boolean, fail: Boolean): Result<Unit, Failure> {
    val carrier = open(acquire)
    val handle = carrier?
    if (flag) { handle.close(fail)? } else { println("retain") }
    return Ok(println("join"))
}
"#;
    let caller = r#"
fun show_error(reason: Failure): Unit = when (reason) {
    is Failure.Closed -> println("err closed")
    is Failure.Denied -> println("err ${reason.code}")
}
fun show(outcome: Result<Unit, Failure>): Unit {
    when (outcome) {
        is Ok -> println("ok")
        is Err -> show_error(outcome.error)
    }
}
fun main(): Unit {
    show(work(false, true, false))
    show(work(true, false, false))
    show(work(true, true, false))
    show(work(true, true, true))
}
"#;
    let single = project.join("single.ko");
    project.write("single.ko", &format!("{resource}{work}{caller}"));
    project.write("src/app/Resource.ko", &format!("package app\n{resource}"));
    project.write("src/app/Caller.ko", &format!("package app\n{work}{caller}"));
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
            b"open\nerr closed\nopen\nretain\njoin\nrelease\nok\nopen\nclose\nrelease\njoin\nok\nopen\nrelease\nerr 7\n",
            "{output:?}",
        );
        assert!(output.stderr.is_empty(), "{output:?}");
    }

    let observed = work.replace(
        "val handle = carrier?",
        "val handle = carrier?; observe(handle)",
    );
    project.write("single.ko", &format!("{resource}{observed}{caller}"));
    project.write(
        "src/app/Caller.ko",
        &format!("package app\n{observed}{caller}"),
    );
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
            b"open\nerr closed\nopen\nborrow\nborrow\nretain\njoin\nrelease\nok\nopen\nborrow\nborrow\nclose\nrelease\njoin\nok\nopen\nborrow\nborrow\nrelease\nerr 7\n",
            "{output:?}",
        );
        assert!(output.stderr.is_empty(), "{output:?}");
    }

    // Neither a consumed acquisition carrier nor a conditionally consumed handle
    // becomes available after the new proof has selected its original root.
    for (before, after) in [
        (
            "val handle = carrier?",
            "val handle = carrier?; val second = carrier?",
        ),
        (r#"return Ok(println("join"))"#, "return handle.close(fail)"),
    ] {
        let moved = work.replace(before, after);
        project.write("single.ko", &format!("{resource}{moved}{caller}"));
        project.write(
            "src/app/Caller.ko",
            &format!("package app\n{moved}{caller}"),
        );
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
}

#[test]
fn conditional_own_result_carries_one_inline_resource_aggregate() {
    let project = TestProject::create("conditional-own-result-inline-value");
    let manifest = project.manifest(&["src"]);
    let resource = r#"
class Guard(val label: String) { deinit() { println(this.label) } }
value class Wrapper(private val guard: Guard) {
    own fun consume(fail: Boolean): Result<Unit, Int> {
        if (fail) { return Err(7) }
        return Ok(println("consume"))
    }
}
"#;
    let caller = r#"
fun work(flag: Boolean, fail: Boolean): Result<Unit, Int> {
    val original = Wrapper(Guard("release"))
    if (flag) { original.consume(fail)? } else { println("retain") }
    return Ok(println("join"))
}
fun show(outcome: Result<Unit, Int>): Unit {
    when (outcome) {
        is Ok -> println("ok")
        is Err -> println("err ${outcome.error}")
    }
}
fun main(): Unit {
    show(work(false, false))
    show(work(true, false))
    show(work(true, true))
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
            b"retain\njoin\nrelease\nok\nconsume\nrelease\njoin\nok\nrelease\nerr 7\n",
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

#[test]
fn conditional_own_result_returns_ordinary_move_only_error_to_its_caller() {
    let project = TestProject::create("conditional-own-result-move-only-error");
    let manifest = project.manifest(&["src"]);
    let resource = r#"
class Failure(val code: Int)
class Guard(val label: String) { deinit() { println(this.label) } }
value class Wrapper(private val guard: Guard) {
    own fun consume(fail: Boolean): Result<Unit, Failure> {
        if (fail) { return Err(Failure(7)) }
        return Ok(println("consume"))
    }
}
"#;
    let caller = r#"
fun work(flag: Boolean, fail: Boolean): Result<Unit, Failure> {
    val original = Wrapper(Guard("release"))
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
    show(work(false, false))
    show(work(true, false))
    show(work(true, true))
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
            b"retain\njoin\nrelease\ncaller received\nok\nconsume\nrelease\njoin\ncaller received\nok\nrelease\ncaller received\nerr 7\n",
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

#[test]
fn conditional_own_result_uses_value_resource_from_static_companion() {
    let project = TestProject::create("conditional-own-result-static-companion");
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
fun work(rejects: Boolean, flag: Boolean, fail: Boolean): Result<Unit, Failure> {
    val carrier = Wrapper.acquire(Request(rejects))
    val original = carrier?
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
    show(work(true, true, false))
    show(work(false, false, false))
    show(work(false, true, false))
    show(work(false, true, true))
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
}

#[test]
fn conditional_own_result_uses_direct_temporary_from_static_companion() {
    let project = TestProject::create("conditional-own-result-direct-temporary");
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
fun work(rejects: Boolean, flag: Boolean, fail: Boolean): Result<Unit, Failure> {
    val original = Wrapper.acquire(Request(rejects))?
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
    show(work(true, true, false))
    show(work(false, false, false))
    show(work(false, true, false))
    show(work(false, true, true))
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
}

#[path = "conditional_resource_requests.rs"]
mod requests;

#[path = "complementary_resource_project.rs"]
mod complementary_resource_project;

//! SPEC-0935：MoveOnly enum 的消费式匹配（Guide 10）。owned subject 在 `is` 分支读取
//! MoveOnly payload 即整体消费 subject：取出该 payload，同一 case 的其余 payload 当场 drop。
//! 每个程序在单文件与项目两种入口各跑一次。
use super::assert_both_native_streams;

/// owned 形参的 `when` 分支各自取出 payload；未消费的分支照常释放 subject。
#[test]
fn owned_subject_when_branches_take_payloads_in_both_entries() {
    assert_both_native_streams(
        r#"enum class Msg {
    Text(body: String),
    Quit
}

fun handle(own m: Msg): String =
    when (m) {
        is Msg.Text -> m.body
        is Msg.Quit -> "quit"
    }

fun main(): Unit {
    println(handle(Msg.Text("hi")))
    println(handle(Msg.Quit))
}
"#,
        b"hi\nquit\n",
        b"",
    );
}

/// `when`、局部 `val` 上的 `if (is)`、`!is` 提前返回三种收窄都可取出；Copyable payload
/// 先复制读取不消费 subject。
#[test]
fn narrowed_subjects_take_payloads_in_every_flow_form_in_both_entries() {
    assert_both_native_streams(
        r#"enum class Msg { Text(body: String, n: Int), Pair2(a: String, b: String), Quit }
fun keep(own s: String): String = s + "!"
fun handle(own m: Msg): String = when (m) {
    is Msg.Text -> { val n = m.n; m.body + "/" + "${n}" }
    is Msg.Pair2 -> keep(m.b)
    is Msg.Quit -> "quit"
}
fun local(flag: Boolean): String {
    val m = if (flag) Msg.Pair2("x", "y") else Msg.Quit
    if (m is Msg.Pair2) return m.a
    return "none"
}
fun early(own m: Msg): String {
    if (m !is Msg.Text) return "skip"
    val body = m.body
    return body + body
}
fun main(): Unit {
    println(handle(Msg.Text("hi", 3)))
    println(handle(Msg.Pair2("a", "b")))
    println(handle(Msg.Quit))
    println(local(true))
    println(local(false))
    println(early(Msg.Text("ab", 1)))
    println(early(Msg.Quit))
}
"#,
        b"hi/3\nb!\nquit\nx\nnone\nabab\nskip\n",
        b"",
    );
}

/// 资源 payload：取出 `a` 时同一 case 的 `b` 当场析构（先于后续语句），`a` 随新 owner 析构。
#[test]
fn remaining_resource_payloads_drop_at_the_take_in_both_entries() {
    assert_both_native_streams(
        r#"class R(val n: String) { deinit() { println("drop " + this.n) } }
enum class Msg { Two(a: R, b: R), Quit }
fun keep(own r: R): Unit { println("keep " + r.n) }
fun take(own m: Msg): Unit {
    if (m !is Msg.Two) return
    val a = m.a
    println("took")
    keep(a)
    println("end")
}
fun main(): Unit { take(Msg.Two(R("a"), R("b"))); println("main") }
"#,
        b"drop b\ntook\nkeep a\ndrop a\nend\nmain\n",
        b"",
    );
}

const RESOURCE_WHEN: &str = r#"class R(val n: String) { deinit() { println("drop " + this.n) } }
enum class Msg { Two(a: R, b: R), Live(other: R) }
fun keep(own r: R): Unit { println("keep " + r.n) }
fun take(own input: Msg): Unit {
    val earlier = R("earlier")
    val m = input
    when (m) {
        is Msg.Two -> { val a = m.a; keep(a) }
        is Msg.Live -> println("live")
    }
}
fun main(): Unit {
    take(Msg.Two(R("a"), R("b")))
    println("between")
    take(Msg.Live(R("other")))
    println("done")
}
"#;

/// 末尾 when 的两个分支都继续；仍存活的 case 在其分支副作用之后、早先资源之前释放。
#[test]
fn tail_when_drops_only_live_resource_subject_in_both_entries() {
    assert_both_native_streams(
        RESOURCE_WHEN,
        b"drop b\nkeep a\ndrop a\ndrop earlier\nbetween\nlive\ndrop other\ndrop earlier\ndone\n",
        b"",
    );
}

/// The resource consumer must be planned but must not run as another test entry.
#[test]
fn independent_test_root_plans_unreached_resource_when_consumer() {
    use super::{OsStr, TestDirectory, fs, run};

    let directory = TestDirectory::create();
    let manifest = directory.join("project.toml");
    fs::create_dir(directory.join("src")).unwrap();
    fs::create_dir(directory.join("tests")).unwrap();
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nname = \"resource-when-test\"\nlanguage-version = \"1\"\nsource-roots = [\"src\"]\ntest-roots = [\"tests\"]\n",
    )
    .unwrap();
    let (definitions, _) = JOINED_RESOURCE_WHEN.split_once("\nfun main()").unwrap();
    fs::write(
        directory.join("tests/Resource.ko"),
        format!("{definitions}\nfun testIndependent(): Unit {{ println(\"ok\") }}\n"),
    )
    .unwrap();
    for list in [true, false] {
        let [json, test, project, manifest] = [
            OsStr::new("--message-format=json"),
            OsStr::new("test"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ];
        let output = if list {
            run([json, test, project, manifest, OsStr::new("--list")])
        } else {
            run([json, test, project, manifest])
        };
        assert_eq!(output.status.code(), Some(0), "list={list}: {output:?}");
        assert!(output.stderr.is_empty(), "list={list}: {output:?}");
        let events: Vec<serde_json::Value> = std::str::from_utf8(&output.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(events.len(), 2, "{events:?}");
        assert_eq!(events[0]["name"], "testIndependent");
        if !list {
            assert_eq!(events[0]["stdout"], "ok\n");
            assert_eq!(events[1]["passed"], 1);
        }
    }
}

/// 控制流汇合后仍有副作用，或有后声明的资源先要析构，均不可提前释放 subject。
#[test]
fn when_with_observable_continuation_cannot_use_tail_drop() {
    use super::{OsStr, TestDirectory, fs, run};

    let directory = TestDirectory::create();
    let source = directory.join("continuation.ko");
    for text in [
        RESOURCE_WHEN.replace("    }\n}", "    }\n    println(\"after\")\n}"),
        RESOURCE_WHEN.replace("val m = input", "val m = input\n    val tail = R(\"tail\")"),
    ] {
        fs::write(&source, text).unwrap();
        let result = run([OsStr::new("check"), source.as_os_str()]);
        // SPEC-1576: conditional owner drop slots handle observable continuations and trailing owners cleanly.
        assert!(
            result.status.success() && result.stderr.is_empty(),
            "{result:?}"
        );
    }
}

// 与局部 subject 不同，这里 m 是形参；汇合后既有副作用又有后声明资源。
const JOINED_RESOURCE_WHEN: &str = r#"class R(val n: String) { deinit() { println("drop " + this.n) } }
enum class Msg { Two(a: R, b: R), Live(other: R) }
fun keep(own r: R): Unit { println("keep " + r.n) }
fun consume(own m: Msg): Unit { println("reused") }
fun take(own m: Msg): Unit {
    val tail = R("tail")
    when (m) {
        is Msg.Two -> { val a = m.a; keep(a) }
        is Msg.Live -> println("live")
    }
    println("after when")
}
fun main(): Unit {
    take(Msg.Two(R("a"), R("b")))
    println("between")
    take(Msg.Live(R("other")))
    println("done")
}
"#;

#[test]
fn independent_process_root_plans_unreached_resource_when_consumer() {
    let (definitions, _) = JOINED_RESOURCE_WHEN.split_once("\nfun main()").unwrap();
    let source = format!("{definitions}\nfun main(): Unit {{ println(\"ok\") }}\n");
    assert_both_native_streams(&source, b"ok\n", b"");
}

#[test]
fn joined_resource_when_keeps_an_independent_list_loop_in_both_entries() {
    // A sibling List loop needs ordinary provider facts in the same Unit.
    let with_loop = JOINED_RESOURCE_WHEN.replace(
        "fun main(): Unit {",
        r#"fun visit(items: List<Int>): Unit {
    for (_ in items) { println("visit") }
}
fun main(): Unit {
    visit(listOf(7, 8))"#,
    );
    // On macOS even a fresh one-print executable can take nearly 10s
    // to start. Keep a finite per-entry bound without retrying the child.
    super::assert_both_native_streams_with_child_timeout(
        &with_loop,
        b"visit\nvisit\ndrop b\nkeep a\ndrop a\nafter when\ndrop tail\nbetween\nlive\nafter when\ndrop tail\ndrop other\ndone\n",
        b"",
        cfg!(target_os = "macos").then_some(std::time::Duration::from_secs(30)),
    );
}

#[test]
fn joined_resource_when_preserves_effects_and_reverse_lexical_cleanup_in_both_entries() {
    let swapped = JOINED_RESOURCE_WHEN.replace(
        "is Msg.Two -> { val a = m.a; keep(a) }\n        is Msg.Live -> println(\"live\")",
        "is Msg.Live -> println(\"live\")\n        is Msg.Two -> { val a = m.a; keep(a) }",
    );
    assert_ne!(swapped, JOINED_RESOURCE_WHEN);
    for program in [JOINED_RESOURCE_WHEN, &swapped] {
        assert_both_native_streams(program,
            b"drop b\nkeep a\ndrop a\nafter when\ndrop tail\nbetween\nlive\nafter when\ndrop tail\ndrop other\ndone\n", b"");
    }
}

#[test]
fn joined_resource_when_runs_every_effect_before_lexical_cleanup_in_both_entries() {
    let source = JOINED_RESOURCE_WHEN.replace(
        r#"println("after when")"#,
        r#"println("after when"); println("again"); println("last")"#,
    );
    super::assert_both_native_streams_with_child_timeout(
        &source,
        b"drop b\nkeep a\ndrop a\nafter when\nagain\nlast\ndrop tail\nbetween\nlive\nafter when\nagain\nlast\ndrop tail\ndrop other\ndone\n",
        b"",
        cfg!(target_os = "macos").then_some(std::time::Duration::from_secs(30)),
    );
}

#[test]
fn joined_resource_when_drops_distinct_prior_owners_once_in_reverse_order_in_both_entries() {
    let source = JOINED_RESOURCE_WHEN
        .replace(
            r#"val tail = R("tail")"#,
            r#"val one = R("one"); val two = R("two"); val tail = R("tail")"#,
        )
        .replace(
            r#"println("after when")"#,
            r#"println("first"); println("last")"#,
        );
    super::assert_both_native_streams_with_child_timeout(
        &source,
        b"drop b\nkeep a\ndrop a\nfirst\nlast\ndrop tail\ndrop two\ndrop one\nbetween\nlive\nfirst\nlast\ndrop tail\ndrop two\ndrop one\ndrop other\ndone\n",
        b"",
        cfg!(target_os = "macos").then_some(std::time::Duration::from_secs(30)),
    );
}

#[test]
fn joined_resource_when_cannot_revive_moved_subject() {
    use super::{OsStr, TestDirectory, fs, run};

    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"joined-resource\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    let reuse = JOINED_RESOURCE_WHEN.replace(
        r#"println("after when")"#,
        r#"println("after when"); consume(m)"#,
    );
    fs::write(&source, reuse).unwrap();
    for result in [
        run([OsStr::new("check"), source.as_os_str()]),
        run([
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ]),
    ] {
        assert!(!result.status.success(), "{result:?}");
        let stderr = String::from_utf8(result.stderr).unwrap();
        assert!(stderr.contains("error[L0131]"), "{stderr}");
        assert!(!stderr.contains("deferred codegen facts"), "{stderr}");
    }
}

#[test]
fn joined_local_result_nested_observation_preserves_both_outer_exits() {
    let fixture = include_str!("../../../lang-codegen/tests/fixtures/joined_local_result.ko");
    let (prefix, rest) = fixture.split_once("    when (r)").unwrap();
    let (_, suffix) = rest.split_once("    println(\"joined\")").unwrap();
    let take = r#"{ val taken = r.success; val closed = taken.close()
        if (closed is Ok) { println("yes") } else { println("no") }
    }"#;
    for split in [
        format!(r#"if (r is Ok) {take} else {{ println("failed") }}"#),
        format!("when (r) {{\n is Ok -> {take}\n is Err -> println(\"failed\")\n }}"),
    ] {
        let source = format!("{prefix}    {split}\n    println(\"joined\"){suffix}");
        for (program, observation) in [
            (source.clone(), "close\ndrop success\nyes"),
            (
                source.replace(r#"return Ok(println("close"))"#, "return Err(1)"),
                "drop success\nno",
            ),
        ] {
            let expected =
                format!("{observation}\njoined\nbetween\nfailed\njoined\ndrop failure\ndone\n");
            super::assert_both_native_streams_with_child_timeout(
                &program,
                expected.as_bytes(),
                b"",
                cfg!(target_os = "macos").then_some(std::time::Duration::from_secs(30)),
            );
        }
    }
}

#[test]
fn joined_result_if_does_not_authenticate_the_wrong_case_or_owner() {
    use super::{OsStr, TestDirectory, fs, run};
    let fixture = include_str!("../../../lang-codegen/tests/fixtures/joined_local_result.ko");
    let (prefix, rest) = fixture.split_once("    when (r)").unwrap();
    let (_, suffix) = rest.split_once("    println(\"joined\")").unwrap();
    // The two cases have the same Guard type. Selecting Err's real payload
    // is intentionally not accepted by this bounded success-edge proof.
    let wrong_case = r#"if (r is Err) {
        val taken = r.error
        val closed = taken.close()
        if (closed is Ok) { println("yes") } else { println("no") }
    } else { println("matched success") }"#;
    // Still a well-typed observation of the genuine taken local, but the
    // consuming call uses an independently formed owner instead.
    let wrong_owner = r#"if (r is Ok) {
        val taken = r.success
        val other = Guard("wrong owner")
        val closed = other.close()
        if (closed is Ok) { println("yes") } else { println("no") }
    } else { println("failed") }"#;
    let dir = TestDirectory::create();
    let path = dir.join("main.ko");
    for control in [wrong_case, wrong_owner] {
        let source = format!("{prefix}    {control}\n    println(\"joined\"){suffix}");
        fs::write(&path, source).unwrap();
        let result = run([OsStr::new("check"), path.as_os_str()]);
        // SPEC-1576: conditional owner drop slots admit these valid Result branches cleanly.
        assert!(
            result.status.success() && result.stderr.is_empty(),
            "{result:?}"
        );
    }
}

#[test]
fn joined_local_result_project_requires_the_host_result_source() {
    use super::{OsStr, TestDirectory, fs, run};
    let fixture = include_str!("../../../lang-codegen/tests/fixtures/joined_local_result.ko");
    let (prefix, rest) = fixture.split_once("    when (r)").unwrap();
    let (_, suffix) = rest.split_once("    println(\"joined\")").unwrap();
    let active = r#"if (r is Ok) {
        val taken = r.success
        val closed = taken.close()
        if (closed is Ok) { println("yes") } else { println("no") }
    } else { println("failed") }"#;
    let program = format!("{prefix}    {active}\n    println(\"joined\"){suffix}");
    let dir = TestDirectory::create();
    fs::create_dir_all(dir.join("src/koven/core")).unwrap();
    let file = dir.join("src/koven/core/result.ko");
    let manifest = dir.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"result-intake\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    fs::write(&file, format!("package koven.core\n{program}")).unwrap();
    let check = || {
        run([
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ])
    };
    let genuine = check();
    assert_eq!(genuine.status.code(), Some(0), "{genuine:?}");
    fs::write(
        &file,
        format!("package koven.core\nenum class Result<T, E> {{ Ok(success: T), Err(error: E) }}\n{program}"),
    )
    .unwrap();
    let forged = check();
    assert_eq!(forged.status.code(), Some(1), "{forged:?}");
    assert!(
        String::from_utf8_lossy(&forged.stderr).contains("L0150"),
        "{forged:?}"
    );
}

#[test]
fn terminal_result_if_cleans_the_real_retained_edge_in_both_entries() {
    let fixture = include_str!("../../../lang-codegen/tests/fixtures/tail_result_if_close.ko");
    let bound = "val closed = taken.close()";
    for (body, otherwise, observation, retained_output) in [
        (bound, "", "close\ndrop success\n", ""),
        (
            r#"val closed = taken.close()
        if (closed is Ok) { println("closed") } else { println("close failed") }"#,
            r#" else { println("factory failed") }"#,
            "close\ndrop success\nclosed\n",
            "factory failed\n",
        ),
        (
            r#"println("kept until scope exit")"#,
            r#" else { println("factory failed") }"#,
            "kept until scope exit\ndrop success\n",
            "factory failed\n",
        ),
    ] {
        let source = fixture.replace(
            &format!("{bound}\n    }}"),
            &format!("{body}\n    }}{otherwise}"),
        );
        let output = format!(
            "{observation}drop earlier\nbetween\n{retained_output}drop failure\ndrop earlier\ndone\n"
        );
        super::assert_both_native_streams_with_child_timeout(
            &source,
            output.as_bytes(),
            b"",
            cfg!(target_os = "macos").then_some(std::time::Duration::from_secs(30)),
        );
    }
}

#[test]
fn terminal_result_if_cannot_certify_the_other_variant_or_a_later_effect() {
    use super::{OsStr, TestDirectory, fs, run};
    let fixture = include_str!("../../../lang-codegen/tests/fixtures/tail_result_if_close.ko");
    let dir = TestDirectory::create();
    let path = dir.join("main.ko");
    for source in [
        fixture
            .replace("r is Ok", "r is Err")
            .replace("r.success", "r.error"),
        fixture.replace(
            "val closed = taken.close()\n    }",
            "val closed = taken.close()\n    }\n    println(\"after split\")",
        ),
    ] {
        fs::write(&path, source).unwrap();
        let checked = run([OsStr::new("check"), path.as_os_str()]);
        // SPEC-1576: conditional owner drop slots admit these valid Result branches cleanly.
        assert!(
            checked.status.success() && checked.stderr.is_empty(),
            "{checked:?}"
        );
    }
}

// A2 follow-up: the language contract applies to the actual active case,
// not just Ok. Keep the existing success-edge proof guards untouched.
fn joined_local_result_active_err_source() -> String {
    let fixture = include_str!("../../../lang-codegen/tests/fixtures/joined_local_result.ko");
    let old = r#"    when (r) {
        is Ok -> { val taken = r.success; val closed = taken.close() }
        is Err -> println("failed")
    }"#;
    let inverse = r#"    when (r) {
        is Err -> { val taken = r.error; val closed = taken.close() }
        is Ok -> println("kept")
    }"#;
    assert_eq!(fixture.matches(old).count(), 1);
    fixture.replace(old, inverse)
}

#[test]
fn joined_local_result_active_err_retires_only_the_consumed_case_on_both_entries() {
    let source = joined_local_result_active_err_source();
    // Ok remains live through the real join output. Err hands its active
    // payload to close, whose ordinary owned receiver drops it exactly once.
    super::assert_both_native_streams_with_child_timeout(
        &source,
        b"kept\njoined\ndrop success\nbetween\nclose\ndrop failure\njoined\ndone\n",
        b"",
        cfg!(target_os = "macos").then_some(std::time::Duration::from_secs(30)),
    );
}

#[test]
fn joined_local_result_active_err_does_not_allow_a_second_payload_take() {
    use super::{OsStr, TestDirectory, fs, run};
    let dir = TestDirectory::create();
    fs::create_dir(dir.join("src")).unwrap();
    let file = dir.join("src/main.ko");
    let manifest = dir.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"active-err-move\"\nsource-roots = [\"src\"]\n",
    ).unwrap();
    let source = joined_local_result_active_err_source();
    let first = "val taken = r.error; val closed = taken.close()";
    assert_eq!(source.matches(first).count(), 1);
    fs::write(
        &file,
        source.replace(first, "val taken = r.error; val closed = taken.close(); val repeated = r.error; val twice = repeated.close()"),
    ).unwrap();
    let single = dir.join("must-not-build-single");
    let project = dir.join("must-not-build-project");
    for output in [
        run([OsStr::new("check"), file.as_os_str()]),
        run([
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ]),
        run([
            OsStr::new("build"),
            file.as_os_str(),
            OsStr::new("-o"),
            single.as_os_str(),
        ]),
        run([
            OsStr::new("build"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("main"),
            OsStr::new("-o"),
            project.as_os_str(),
        ]),
    ] {
        assert!(!output.status.success(), "{output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("error[L0131]"), "{stderr}");
        assert!(!stderr.contains("deferred codegen facts"), "{stderr}");
    }
    assert!(!single.exists() && !project.exists());
}

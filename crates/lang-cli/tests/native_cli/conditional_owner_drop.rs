//! SPEC-1576（ADR-0053）：只在部分路径移走的资源用隐藏的可空槽在作用域出口按声明逆序条件析构。
use super::element_place_internal_errors::run_single_and_project;
use super::*;

const PRELUDE: &str = r#"class P(var n: Int) {
    deinit() { println("~${n}") }
}

fun eat(own p: P): Unit {
    println("eat ${p.n}")
}
"#;

#[test]
fn conditional_owner_branches_values_loops_and_reassign_drop_once() {
    let source = format!(
        "{PRELUDE}{}",
        r#"
fun case_if(c: Boolean): Unit {
    val p = P(1)
    if (c) { eat(p) }
    println("e")
}

fun case_if_else(c: Boolean): Unit {
    val p = P(2)
    if (c) { eat(p) } else { println("keep") }
    println("e")
}

fun case_when(k: Int): Unit {
    val p = P(3)
    when (k) {
        0 -> eat(p)
        else -> println("keep")
    }
    println("e")
}

fun case_branch_value(c: Boolean): Unit {
    val b = P(4)
    val r = if (c) b else P(5)
    println("r=${r.n}")
}

fun case_elvis(flag: Boolean): Unit {
    val a: P? = if (flag) P(6) else null
    val b = P(7)
    val r = a ?: b
    println("r=${r.n}")
}

fun case_loop_break(): Unit {
    val p = P(8)
    var i = 0
    while (i < 3) {
        if (i == 1) {
            eat(p)
            break
        }
        i += 1
    }
    println("after")
}

fun case_var_reassign(c: Boolean): Unit {
    var p = P(9)
    if (c) { eat(p) }
    p = P(10)
    println("after ${p.n}")
}

fun main(): Unit {
    case_if(true)
    case_if(false)
    case_if_else(true)
    case_if_else(false)
    case_when(0)
    case_when(1)
    case_branch_value(true)
    case_branch_value(false)
    case_elvis(true)
    case_elvis(false)
    case_loop_break()
    case_var_reassign(true)
    case_var_reassign(false)
}
"#
    );
    assert_both_native_entries(
        &source,
        b"eat 1\n~1\ne\ne\n~1\neat 2\n~2\ne\nkeep\ne\n~2\neat 3\n~3\ne\nkeep\ne\n~3\nr=4\n~4\nr=5\n~5\n~4\nr=6\n~6\n~7\nr=7\n~7\neat 8\n~8\nafter\neat 9\n~9\nafter 10\n~10\n~9\nafter 10\n~10\n",
    );
}

#[test]
fn conditional_owner_use_after_merge_is_still_rejected_with_l0131() {
    let source = format!(
        "{PRELUDE}{}",
        r#"
fun f(c: Boolean): Unit {
    val p = P(1)
    if (c) { eat(p) }
    eat(p)
}
fun main(): Unit { f(false) }
"#
    );
    for output in run_single_and_project("check", &source) {
        assert_ne!(output.status.code(), Some(0), "{source}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("L0131"), "{stderr}\n{source}");
    }
}

/// TM05a census only: the documented generic conditional-owner gap is not a
/// new language contract. Keep each representative independently runnable and
/// ignored until the corresponding ordinary FE/build/native stages are proven.
mod generic_return_census {
    use super::*;

    const EXPRESSION: &str =
        "fun <T> pick(flag: Boolean, own a: T, own b: T): T = if (flag) a else b\n";
    const EXPLICIT: &str =
        "fun <T> pick(flag: Boolean, own a: T, own b: T): T { if (flag) { return a }; return b }\n";

    fn assert_delivery(definition: &str, caller: &str, expected: &[u8]) {
        let program = format!("{definition}{caller}");
        let directory = TestDirectory::create();
        let single = directory.join("single.ko");
        fs::write(&single, &program).unwrap();
        fs::create_dir_all(directory.join("src/app")).unwrap();
        fs::write(
            directory.join("src/app/Main.ko"),
            format!("package app\n{program}"),
        )
        .unwrap();
        let manifest = directory.join("project.toml");
        fs::write(
            &manifest,
            "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"generic-conditional-ownership\"\nsource-roots = [\"src\"]\n",
        )
        .unwrap();

        let mut failures = Vec::new();
        for label in ["single", "project"] {
            let checked = if label == "single" {
                run([OsStr::new("check"), single.as_os_str()])
            } else {
                run([
                    OsStr::new("check"),
                    OsStr::new("--project"),
                    manifest.as_os_str(),
                ])
            };
            println!("{label} FE: {checked:?}");
            if checked.status.code() != Some(0) || !checked.stderr.is_empty() {
                failures.push(format!("{label} FE: {checked:?}"));
                println!("{label} build/CG and native not run: FE failed");
                continue;
            }

            let executable = directory.join(format!("{label}-exe").as_str());
            let built = if label == "single" {
                run([
                    OsStr::new("build"),
                    single.as_os_str(),
                    OsStr::new("-o"),
                    executable.as_os_str(),
                ])
            } else {
                run([
                    OsStr::new("build"),
                    OsStr::new("--project"),
                    manifest.as_os_str(),
                    OsStr::new("--entry"),
                    OsStr::new("app.main"),
                    OsStr::new("-o"),
                    executable.as_os_str(),
                ])
            };
            println!("{label} build/CG: {built:?}");
            if built.status.code() != Some(0)
                || !built.stdout.is_empty()
                || !built.stderr.is_empty()
                || !executable.is_file()
            {
                failures.push(format!(
                    "{label} build/CG: {built:?}; executable exists: {}",
                    executable.is_file()
                ));
                println!("{label} native not run: build/CG failed");
                continue;
            }

            let native = bounded_iteration_run::run(&executable);
            println!("{label} native: {native:?}");
            if native.status.code() != Some(0)
                || native.stdout != expected
                || !native.stderr.is_empty()
            {
                failures.push(format!(
                    "{label} native: {native:?}; expected stdout {expected:?}"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "TM05a delivery failures: {failures:#?}"
        );
    }

    fn scalar(definition: &str, ty: &str, left: &str, right: &str) {
        // Compare selected values rather than relying on Float formatting.
        let caller = format!(
            r#"fun main(): Unit {{
    val l = pick<{ty}>(true, {left}, {right})
    val r = pick<{ty}>(false, {left}, {right})
    if (l == {left}) println("left") else println("wrong")
    if (r == {right}) println("right") else println("wrong")
}}
"#
        );
        assert_delivery(definition, &caller, b"left\nright\n");
    }

    fn string(definition: &str) {
        assert_delivery(
            definition,
            r#"fun main(): Unit {
    val l = pick<String>(true, "left", "discard-right")
    println(l)
    val r = pick<String>(false, "discard-left", "right")
    println(r)
}
"#,
            b"left\nright\n",
        );
    }

    fn resource(definition: &str) {
        assert_delivery(
            definition,
            r#"class R(val n: Int) { deinit() { println("drop ${n}") } }
fun visit(flag: Boolean, l: Int, r: Int): Unit {
    val selected = pick<R>(flag, R(l), R(r))
    println("got ${selected.n}")
    println("leaving")
}
fun main(): Unit {
    visit(true, 1, 2)
    println("between")
    visit(false, 3, 4)
    println("done")
}
"#,
            b"drop 2\ngot 1\nleaving\ndrop 1\nbetween\ndrop 3\ngot 4\nleaving\ndrop 4\ndone\n",
        );
    }

    macro_rules! census {
        ($name:ident, $call:expr) => {
            #[test]
            #[ignore = "TM05a census: generic conditional own return is documented deferred; require explicit stage verification"]
            fn $name() {
                $call;
            }
        }
    }

    census!(expression_int, scalar(EXPRESSION, "Int", "11", "22"));
    census!(explicit_int, scalar(EXPLICIT, "Int", "11", "22"));
    census!(expression_long, scalar(EXPRESSION, "Long", "11L", "22L"));
    census!(explicit_long, scalar(EXPLICIT, "Long", "11L", "22L"));
    census!(
        expression_float,
        scalar(EXPRESSION, "Float", "1.25f", "-0.5f")
    );
    census!(explicit_float, scalar(EXPLICIT, "Float", "1.25f", "-0.5f"));
    census!(expression_string, string(EXPRESSION));
    #[test]
    #[ignore = "D10 R08 reversed formal permutation: explicit dual-entry native verification"]
    fn reversed_expression_string() {
        assert_delivery(
            "fun <T> pick(flag: Boolean, own a: T, own b: T): T = if (flag) b else a\n",
            r#"fun main(): Unit {
    val l = pick<String>(true, "left", "discard-right")
    println(l)
    val r = pick<String>(false, "discard-left", "right")
    println(r)
}
"#,
            b"discard-right\ndiscard-left\n",
        );
    }

    census!(explicit_string, string(EXPLICIT));
    census!(expression_resource, resource(EXPRESSION));
    census!(explicit_resource, resource(EXPLICIT));

    #[test]
    #[ignore = "TM05a census: generic conditional move negative, not new ordinary admission"]
    fn wrong_reuse_after_join_stays_rejected() {
        let program = r#"fun <T> eat(own value: T): Unit { println("eat") }
fun <T> pick(flag: Boolean, own a: T, own b: T): T {
    val selected = if (flag) a else b
    eat(a)
    return selected
}
fun main(): Unit { val r = pick<String>(false, "left", "right"); println(r) }
"#;
        let mut failures = Vec::new();
        for (label, checked) in ["single", "project"]
            .into_iter()
            .zip(run_single_and_project("check", program))
        {
            println!("{label} FE negative: {checked:?}");
            let stderr = String::from_utf8_lossy(&checked.stderr);
            if checked.status.code() != Some(1) || !stderr.contains("error[L0131]") {
                failures.push(format!("{label}: {checked:?}"));
            }
        }
        assert!(
            failures.is_empty(),
            "TM05a L0131 negative failures: {failures:#?}"
        );
    }
}

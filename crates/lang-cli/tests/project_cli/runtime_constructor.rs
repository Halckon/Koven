//! Public project build/run specializes a cross-file helper for each concrete environment.
use super::*;

#[test]
fn runtime_constructor_public_project_build_and_run_forward_callbacks() {
    for container in ["Array", "List"] {
        for (literal, last, first) in [
            ("{ index -> index }", 2, 0),
            ("{ index -> index + scale }", 9, 7),
            ("move { index -> index + scale }", 9, 7),
        ] {
            let project = TestProject::create("runtime-constructor");
            let manifest = project.manifest(&["src"]);
            project.write("src/lib/Generate.ko", &format!("package lib\nfun <T> generate(size: Int, initializer: (Int)->T): {container}<T> = {container}<T>(size, initializer)"));
            project.write("src/app/Main.ko", &format!("package app\nfun entry(): Unit {{ val scale = 7\nval callback: (Int)->Int = {literal}\nval items = lib.generate<Int>(3, callback)\nif (items[2] != {last}) {{ error(\"generated value\") }}\nval reused = lib.generate<Int>(1, callback)\nif (reused[0] != {first}) {{ error(\"callback reuse\") }}\nprintln(\"runtime-ok\") }}"));
            let executable = project.join("runtime");
            let built = project_build(&manifest, "app.entry", &executable, None);
            assert!(built.status.success(), "{built:?}");
            assert!(
                built.stdout.is_empty() && built.stderr.is_empty(),
                "{built:?}"
            );
            let artifact = Command::new(&executable).output().expect("artifact runs");
            let executed = run([
                OsStr::new("run"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("app.entry"),
            ]);
            for output in [artifact, executed] {
                assert!(output.status.success(), "{output:?}");
                assert_eq!(output.stdout, b"runtime-ok\n");
                assert!(output.stderr.is_empty(), "{output:?}");
            }
            assert_no_build_temporaries(project.path());
        }
    }
}

#[test]
fn constructor_while_returns_before_allocation_in_both_public_entries() {
    for prefix in ["val result = ", ""] {
        check_constructor_while_return(prefix);
    }
}

fn check_constructor_while_return(prefix: &str) {
    let project = TestProject::create("constructor-while-return");
    let manifest = project.manifest(&["src"]);
    let definition = r#"
class Plain(val first: Int, val second: Int)
fun firstArgument(): Int { println("first argument"); return 1 }
"#;
    let entry = r#"
fun f(flag: Boolean): Unit {
    BINDING_PREFIXPlain(firstArgument(), if (flag) {
        while (true) { return }
        1
    } else {
        while (true) { return }
        2
    })
    println("unreachable suffix")
}
fun main(): Unit { f(true); f(false) }
"#
    .replace("BINDING_PREFIX", prefix);
    project.write("single.ko", &format!("{definition}{entry}"));
    project.write("src/p/Plain.ko", &format!("package p\n{definition}"));
    project.write("src/p/Main.ko", &format!("package p\n{entry}"));
    let single = project.join("single.ko");
    for outcome in [
        run([OsStr::new("run"), single.as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("p.main"),
        ]),
    ] {
        assert!(outcome.status.success(), "{outcome:?}");
        assert_eq!(outcome.stdout, b"first argument\nfirst argument\n");
        assert!(outcome.stderr.is_empty(), "{outcome:?}");
    }
    assert_no_build_temporaries(project.path());
}

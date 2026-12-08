//! Ordinary CLI acceptance for conditional ownership on physical loop exits.
use super::{TestProject, run};
use std::ffi::OsStr;

fn check_entries(body: &str, expected: &str) {
    const ENTRY: &str = "fun main(): Unit { work() }\n";
    let project = TestProject::create("mixed-loop-cleanup");
    let single = project.join("mixed.ko");
    project.write("mixed.ko", &format!("{body}{ENTRY}"));
    let manifest = project.manifest(&["src"]);
    project.write("src/app/Work.ko", &format!("package app\n{body}"));
    project.write("src/app/Main.ko", &format!("package app\n{ENTRY}"));
    for (mode, result) in [
        ("single", run([OsStr::new("run"), single.as_os_str()])),
        (
            "project",
            run([
                OsStr::new("run"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("app.main"),
            ]),
        ),
    ] {
        assert!(result.status.success(), "{mode}: {result:?}");
        assert_eq!(result.stdout, expected.as_bytes(), "{mode}");
        assert!(result.stderr.is_empty(), "{mode}: {result:?}");
    }
}

fn body(end: u8, jump_at: u8, jump: &str) -> String {
    r#"
class Guard(val label: String) { deinit() { println(this.label) } }
fun sink(own incoming: Guard): Unit { println("transfer") }
fun work(): Unit {
    var i = 0
    var take = false
    while (i < LOOP_END) {
        val item = Guard("drop ${i}")
        if (take) { sink(item) } else { println("retain") }
        take = !take
        i = i + 1
        if (i == JUMP_AT) { println("jump"); LOOP_JUMP }
        println("fallthrough")
    }
    println("done")
}
"#
    .replace("LOOP_END", &end.to_string())
    .replace("JUMP_AT", &jump_at.to_string())
    .replace("LOOP_JUMP", jump)
}

#[test]
fn mixed_loop_ordinary_continue_preserves_cleanup_in_both_edge_orders() {
    check_entries(
        &body(4, 3, "continue"),
        "retain\nfallthrough\ndrop 0\ntransfer\ndrop 1\nfallthrough\nretain\njump\ndrop 2\ntransfer\ndrop 3\nfallthrough\ndone\n",
    );
    check_entries(
        &body(4, 1, "continue"),
        "retain\njump\ndrop 0\ntransfer\ndrop 1\nfallthrough\nretain\nfallthrough\ndrop 2\ntransfer\ndrop 3\nfallthrough\ndone\n",
    );
}

#[test]
fn mixed_loop_ordinary_break_return_and_zero_rounds_release_only_live_generations() {
    const BEFORE: &str =
        "retain\nfallthrough\ndrop 0\ntransfer\ndrop 1\nfallthrough\nretain\njump\ndrop 2\n";
    check_entries(&body(4, 3, "break"), &format!("{BEFORE}done\n"));
    check_entries(&body(4, 3, "return"), BEFORE);
    check_entries(&body(0, 3, "continue"), "done\n");
}

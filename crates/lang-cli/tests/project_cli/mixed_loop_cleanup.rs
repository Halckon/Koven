//! Ordinary CLI acceptance for conditional ownership on physical loop exits.
use super::{TestProject, run};
use std::ffi::OsStr;

#[path = "mixed_loop_two_outer_break_diagnostic.rs"]
mod two_outer_break_diagnostic;

fn check_entries(body: &str, expected: &str) {
    check_entries_with(body, "fun main(): Unit { work() }\n", expected);
}

fn check_entries_with(body: &str, entry: &str, expected: &str) {
    let project = TestProject::create("mixed-loop-cleanup");
    let single = project.join("mixed.ko");
    project.write("mixed.ko", &format!("{body}{entry}"));
    let manifest = project.manifest(&["src"]);
    project.write("src/app/Work.ko", &format!("package app\n{body}"));
    project.write("src/app/Main.ko", &format!("package app\n{entry}"));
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

#[test]
fn mixed_loop_retained_callback_orders_the_peer_on_each_actual_exit() {
    const SOURCE: &str = include_str!(
        "../../../lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/owner_transport/tests/lp01_retained_callback/same_generation_with_peer.ko"
    );
    let (body, main) = SOURCE
        .split_once("fun main(): Unit")
        .expect("frozen original entry");
    let entry = format!("fun main(): Unit{main}");

    // Original guard: retained generation 2 takes the explicit edge. The exact
    // callback print is followed by the jump and the one actual item retirement.
    check_entries_with(
        body,
        &entry,
        "callback\ndrop 0\nfallthrough\ndrop 0\npeer 0\ntransfer\ndrop 1\nfallthrough\npeer 1\ncallback\ndrop 2\njump\ndrop 2\npeer 2\ntransfer\ndrop 3\nfallthrough\npeer 3\ndone\noutside\n",
    );

    // One guard literal changes: transferred generation 1 now takes continue.
    // Its only item drop follows sink's marker, before the jump and peer drop.
    assert_eq!(body.matches("i == 3").count(), 1);
    check_entries_with(
        &body.replace("i == 3", "i == 2"),
        &entry,
        "callback\ndrop 0\nfallthrough\ndrop 0\npeer 0\ntransfer\ndrop 1\njump\npeer 1\ncallback\ndrop 2\nfallthrough\ndrop 2\npeer 2\ntransfer\ndrop 3\nfallthrough\npeer 3\ndone\noutside\n",
    );
}

#[test]
fn mixed_loop_retained_callback_peer_does_not_validate_a_moved_generation() {
    const SOURCE: &str = include_str!(
        "../../../lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/owner_transport/tests/lp01_retained_callback/moved_generation_with_peer.ko"
    );
    let project = TestProject::create("mixed-loop-moved-generation");
    let single = project.join("moved.ko");
    project.write("moved.ko", SOURCE);
    let manifest = project.manifest(&["src"]);
    let (body, main) = SOURCE
        .split_once("fun main(): Unit")
        .expect("frozen negative entry");
    project.write("src/app/Work.ko", &format!("package app\n{body}"));
    project.write(
        "src/app/Main.ko",
        &format!("package app\nfun main(): Unit{main}"),
    );
    for result in [
        run([OsStr::new("check"), single.as_os_str()]),
        run([
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ]),
    ] {
        assert!(!result.status.success(), "{result:?}");
        assert!(
            String::from_utf8_lossy(&result.stderr).contains("L0131"),
            "{result:?}"
        );
    }
}

#[test]
fn mixed_loop_retained_callback_orders_younger_peer_before_carrier() {
    const SOURCE: &str = include_str!(
        "../../../lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/owner_transport/tests/lp01_retained_callback/younger_peer.ko"
    );
    const EXPECTED: &str = include_str!(
        "../../../lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/owner_transport/tests/lp01_retained_callback/younger_peer.stdout"
    );
    let (body, main) = SOURCE
        .split_once("fun main(): Unit")
        .expect("frozen original entry");
    let entry = format!("fun main(): Unit{main}");
    check_entries_with(body, &entry, EXPECTED);

    // Select the other actual continue edge without changing either resource.
    assert_eq!(body.matches("i == 3").count(), 1);
    let moved_continue = EXPECTED
        .replace("drop 1\nfallthrough\n", "drop 1\njump\n")
        .replace("drop 2\njump\n", "drop 2\nfallthrough\n");
    check_entries_with(&body.replace("i == 3", "i == 2"), &entry, &moved_continue);
}

#[test]
fn mixed_loop_same_round_three_roots_keep_exact_cleanup_order() {
    const SOURCE: &str = include_str!(
        "../../../../conformance/refine-extended/pending/lp01_three_same_round_roots_exact.ko"
    );
    let (body, entry_body) = SOURCE
        .split_once("fun main(): Unit")
        .expect("frozen original entry");
    let entry = format!("fun main(): Unit{entry_body}");
    check_entries_with(
        body,
        &entry,
        "callback\ndrop 0\nfallthrough\npeer 0\ndrop 0\nolder 0\ntransfer\ndrop 1\nfallthrough\npeer 1\nolder 1\ncallback\ndrop 2\njump\npeer 2\ndrop 2\nolder 2\ntransfer\ndrop 3\nfallthrough\npeer 3\nolder 3\ndone\noutside\n",
    );

    // The transferred generation now continues, testing the same physical edge
    // without granting a second destructor for the already consumed item.
    assert_eq!(body.matches("i == 3").count(), 1);
    check_entries_with(
        &body.replace("i == 3", "i == 2"),
        &entry,
        "callback\ndrop 0\nfallthrough\npeer 0\ndrop 0\nolder 0\ntransfer\ndrop 1\njump\npeer 1\nolder 1\ncallback\ndrop 2\nfallthrough\npeer 2\ndrop 2\nolder 2\ntransfer\ndrop 3\nfallthrough\npeer 3\nolder 3\ndone\noutside\n",
    );
}

#[test]
fn mixed_loop_same_round_three_roots_break_return_cleanup_order() {
    const SOURCE: &str = include_str!(
        "../../../../conformance/refine-extended/pending/lp01_three_same_round_roots_exact.ko"
    );
    let (body, entry_body) = SOURCE.split_once("fun main(): Unit").unwrap();
    let entry = format!("fun main(): Unit{entry_body}");
    assert_eq!(body.matches("continue").count(), 1);
    let retained = "callback\ndrop 0\nfallthrough\npeer 0\ndrop 0\nolder 0\ntransfer\ndrop 1\nfallthrough\npeer 1\nolder 1\ncallback\ndrop 2\njump\npeer 2\ndrop 2\nolder 2\n";
    let moved = "callback\ndrop 0\nfallthrough\npeer 0\ndrop 0\nolder 0\ntransfer\ndrop 1\njump\npeer 1\nolder 1\n";
    for (keyword, suffix) in [("break", "done\noutside\n"), ("return", "outside\n")] {
        let adjacent = body.replacen("continue", keyword, 1);
        assert_eq!(adjacent.replacen(keyword, "continue", 1), body);
        check_entries_with(&adjacent, &entry, &format!("{retained}{suffix}"));
        check_entries_with(
            &adjacent.replace("i == 3", "i == 2"),
            &entry,
            &format!("{moved}{suffix}"),
        );
    }
}

#[test]
fn mixed_loop_same_round_three_roots_alternate_exit_rejects_moved_owner() {
    const SOURCE: &str = include_str!(
        "../../../../conformance/refine-extended/pending/lp01_three_same_round_roots_exact.ko"
    );
    const MOVE: &str = "sink(item)";
    assert_eq!(SOURCE.matches(MOVE).count(), 1);
    assert_eq!(SOURCE.matches("continue").count(), 1);
    // Keep all three real births and the original borrowed callback. The
    // additional actual use after the owning call must fail before preparation.
    for keyword in ["break", "return"] {
        let text =
            SOURCE
                .replacen("continue", keyword, 1)
                .replacen(MOVE, "sink(item); show(item)", 1);
        let project = TestProject::create("mixed-loop-three-root-moved");
        let single = project.join("moved.ko");
        project.write("moved.ko", &text);
        let manifest = project.manifest(&["src"]);
        let (body, main) = text.split_once("fun main(): Unit").unwrap();
        project.write("src/app/Work.ko", &format!("package app\n{body}"));
        project.write(
            "src/app/Main.ko",
            &format!("package app\nfun main(): Unit{main}"),
        );
        let moved_read = text.find("sink(item); show(item)").unwrap() + "sink(item); show(".len();
        for (result, file, prefix) in [
            (
                run([
                    OsStr::new("--message-format=json"),
                    OsStr::new("check"),
                    single.as_os_str(),
                ]),
                "moved.ko",
                0,
            ),
            (
                run([
                    OsStr::new("--message-format=json"),
                    OsStr::new("check"),
                    OsStr::new("--project"),
                    manifest.as_os_str(),
                ]),
                "Work.ko",
                "package app\n".len(),
            ),
        ] {
            assert!(!result.status.success(), "{keyword}: {result:?}");
            let start = (prefix + moved_read) as u64;
            let stderr = String::from_utf8(result.stderr).unwrap();
            let first = stderr
                .lines()
                .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
                .find(|row| row["severity"] == "error")
                .expect("actual moved-use diagnostic");
            let primary = &first["primary"];
            assert!(
                first["code"] == "L0131"
                    && primary["source"]
                        .as_str()
                        .is_some_and(|source| std::path::Path::new(source).file_name()
                            == Some(OsStr::new(file)))
                    && primary["byte_start"].as_u64() == Some(start)
                    && primary["byte_end"].as_u64() == Some(start + "item".len() as u64),
                "{keyword}: expected moved item at {file}:{start}: {stderr}"
            );
        }
    }
}

#[test]
fn mixed_loop_original_three_roots_threshold_preserves_both_continue_generations() {
    const SOURCE: &str = include_str!(
        "../../../../conformance/refine-extended/pending/lp01_three_same_round_roots.ko"
    );
    const EXPECTED: &str = include_str!(
        "../../../../conformance/refine-extended/pending/lp01_three_same_round_roots.stdout"
    );
    assert_eq!(SOURCE.matches("i >= 3").count(), 1);
    let (body, main) = SOURCE
        .split_once("fun main(): Unit")
        .expect("frozen original entry");
    let entry = format!("fun main(): Unit{main}");
    check_entries_with(body, &entry, EXPECTED);
}

const OUTER_LIVE_FRESH_CARRIER: &str = include_str!(
    "../../../../conformance/refine-extended/pending/lp01_outer_live_fresh_carrier.ko"
);

#[test]
fn mixed_loop_invariant_outer_owner_outlives_both_fresh_carrier_edges() {
    let (body, main) = OUTER_LIVE_FRESH_CARRIER
        .split_once("fun main(): Unit")
        .expect("separate authored entry");
    let entry = format!("fun main(): Unit{main}");
    assert_eq!(body.matches("i < 4").count(), 1);
    assert_eq!(body.matches("i == 3").count(), 1);
    const TAIL: &str = "outer still live\nread\ndrop outer\ndone\ndrop outer\n";
    check_entries_with(&body.replace("i < 4", "i < 0"), &entry, TAIL);
    // Round 1 transfers to sink and follows the authored continue.
    check_entries_with(
        &body.replace("i < 4", "i < 2").replace("i == 3", "i == 2"),
        &entry,
        &format!("retain\nfallthrough\ndrop 0\ntransfer\ndrop 1\njump\n{TAIL}"),
    );
    // Round 2 instead retains its carrier on continue; taken and retained
    // generations both also traverse the natural edge in this run.
    check_entries_with(
        body,
        &entry,
        &format!(
            "retain\nfallthrough\ndrop 0\ntransfer\ndrop 1\nfallthrough\nretain\njump\ndrop 2\ntransfer\ndrop 3\nfallthrough\n{TAIL}"
        ),
    );
}

/// Compound of the original one-invariant-outer fixture with a second,
/// independently formed preheader resource. Both remain live on all loop
/// edges; enclosing-scope retirement is in reverse declaration order.
#[test]
fn mixed_loop_two_invariant_outer_owners_outlive_both_fresh_carrier_edges() {
    const SOURCE: &str = include_str!(
        "../../../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko"
    );
    let (body, main) = SOURCE
        .split_once("fun main(): Unit")
        .expect("separate authored entry");
    let entry = format!("fun main(): Unit{main}");
    assert_eq!(body.matches("i < 4").count(), 1);
    assert_eq!(body.matches("i == 3").count(), 1);
    const TAIL: &str = "both outer owners still live\nread\ndrop older\nread\ndrop younger\ndone\ndrop younger\ndrop older\n";
    // Each outer is observed once after the loop and disposed of once at the
    // enclosing lexical exit, even if no fresh carrier was formed.
    check_entries_with(&body.replace("i < 4", "i < 0"), &entry, TAIL);
    // The retained first generation falls through and the moved second
    // generation follows continue. Its consumer, not the backedge, drops it.
    check_entries_with(
        &body.replace("i < 4", "i < 2").replace("i == 3", "i == 2"),
        &entry,
        &format!("retain\nfallthrough\ndrop 0\ntransfer\ndrop 1\njump\n{TAIL}"),
    );
    // This authored shape also covers retained continue and moved fallthrough.
    check_entries_with(
        body,
        &entry,
        &format!(
            "retain\nfallthrough\ndrop 0\ntransfer\ndrop 1\nfallthrough\nretain\njump\ndrop 2\ntransfer\ndrop 3\nfallthrough\n{TAIL}"
        ),
    );
}

// Keep the authored two-outer/one-fresh probe verbatim apart from its
// actual jump kind. Return leaves both the loop and the function; it must
// retire the current retained generation before the enclosing lexical owners.
fn two_invariant_outer_return_source() -> String {
    const SOURCE: &str = include_str!(
        "../../../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko"
    );
    let jump = r#"if (i == 3) { println("jump"); continue }"#;
    assert_eq!(SOURCE.matches(jump).count(), 1);
    SOURCE.replacen(jump, r#"if (i == 3) { println("jump"); return }"#, 1)
}

#[test]
fn mixed_loop_two_invariant_outer_owners_retire_on_fresh_carrier_return() {
    let source = two_invariant_outer_return_source();
    let (body, main) = source
        .split_once("fun main(): Unit")
        .expect("separate authored entry");
    let entry = format!("fun main(): Unit{main}");
    assert_eq!(body.matches("i < 4").count(), 1);
    assert_eq!(body.matches("i == 3").count(), 1);
    // No loop iteration: both existing post-loop reads are reachable and
    // the two enclosing resources retire in reverse declaration order.
    check_entries_with(
        &body.replace("i < 4", "i < 0"),
        &entry,
        "both outer owners still live\nread\ndrop older\nread\ndrop younger\ndone\ndrop younger\ndrop older\n",
    );
    // The moved generation was already retired by sink. Return exits both
    // scopes, so neither later rounds nor post-loop reads may run.
    check_entries_with(
        &body.replace("i == 3", "i == 2"),
        &entry,
        "retain\nfallthrough\ndrop 0\ntransfer\ndrop 1\njump\ndrop younger\ndrop older\n",
    );
    // Retained generation 2 remains live until the real return edge. It
    // retires exactly once, before the two enclosing owner destructions.
    check_entries_with(
        body,
        &entry,
        "retain\nfallthrough\ndrop 0\ntransfer\ndrop 1\nfallthrough\nretain\njump\ndrop 2\ndrop younger\ndrop older\n",
    );
}

// Do not alter the strict original oracle. This focused diagnosis observes
// every actual variant/layout even when its first frontend gate rejects.
#[test]
#[ignore = "LP-01 actual zero/move/retain return-edge diagnostic across both ordinary public entries"]
fn mixed_loop_two_invariant_outer_return_observes_each_actual_entry() {
    let source = two_invariant_outer_return_source();
    let (body, main) = source
        .split_once("fun main(): Unit")
        .expect("separate authored entry");
    let entry = format!("fun main(): Unit{main}");
    assert_eq!(body.matches("i < 4").count(), 1);
    assert_eq!(body.matches("i == 3").count(), 1);
    let mut failures = Vec::new();
    // These are the exact original strict oracle's three source variations
    // and stdout expectations, not an altered or reduced diagnostic program.
    for (variant, body, expected) in [
        (
            "zero",
            body.replace("i < 4", "i < 0"),
            "both outer owners still live\nread\ndrop older\nread\ndrop younger\ndone\ndrop younger\ndrop older\n",
        ),
        (
            "moved-return-i2",
            body.replace("i == 3", "i == 2"),
            "retain\nfallthrough\ndrop 0\ntransfer\ndrop 1\njump\ndrop younger\ndrop older\n",
        ),
        (
            "retained-return-i3",
            body.to_owned(),
            "retain\nfallthrough\ndrop 0\ntransfer\ndrop 1\nfallthrough\nretain\njump\ndrop 2\ndrop younger\ndrop older\n",
        ),
    ] {
        let project = TestProject::create("mixed-loop-two-invariant-return-observe");
        let single = project.join("mixed.ko");
        let single_source = format!("{body}{entry}");
        project.write("mixed.ko", &single_source);
        let manifest = project.manifest(&["src"]);
        let work_source = format!("package app\n{body}");
        let main_source = format!("package app\n{entry}");
        project.write("src/app/Work.ko", &work_source);
        project.write("src/app/Main.ko", &main_source);
        // Print the exact authored bytes and logical source identities before
        // any compiler invocation. Project has its actual separate sources.
        println!("LP01-return variant={variant} single mixed.ko={single_source:?}");
        println!(
            "LP01-return variant={variant} project src/app/Work.ko={work_source:?} src/app/Main.ko={main_source:?}"
        );
        for (layout, input, is_project) in [
            ("single", single.as_path(), false),
            ("project", manifest.as_path(), true),
        ] {
            let executable = project.join(if is_project {
                "return-project"
            } else {
                "return-single"
            });
            let mut successful = true;
            for command in ["check", "build"] {
                let mut args = vec![OsStr::new("--message-format=json"), OsStr::new(command)];
                if is_project {
                    args.push(OsStr::new("--project"));
                }
                args.push(input.as_os_str());
                if command == "build" {
                    if is_project {
                        args.extend([OsStr::new("--entry"), OsStr::new("app.main")]);
                    }
                    args.extend([OsStr::new("-o"), executable.as_os_str()]);
                }
                println!("LP01-return variant={variant} layout={layout} phase={command} begin");
                let output = run(args);
                let artifact = executable.exists();
                println!(
                    "LP01-return variant={variant} layout={layout} phase={command} status={:?} artifact={artifact} stdout={} stderr={}",
                    output.status,
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr),
                );
                // Observe, rather than relabel, actual check/build rejection.
                // Still try the ordinary build after rejected check to confirm
                // it does not publish an executable. Never execute on failure.
                if !output.status.success() {
                    successful = false;
                    failures.push(format!(
                        "{variant}/{layout}/{command} actual rejection: {:?}",
                        output.status
                    ));
                }
                if output.status.success()
                    && (!output.stdout.is_empty() || !output.stderr.is_empty())
                {
                    successful = false;
                    failures.push(format!(
                        "{variant}/{layout}/{command} unexpected successful output or diagnostics"
                    ));
                }
                let expected_artifact = command == "build" && output.status.success();
                if artifact != expected_artifact {
                    failures.push(format!("{variant}/{layout}/{command} artifact={artifact}, expected {expected_artifact}"));
                    successful = false;
                }
                // Same direct-project sibling temporary condition as the
                // existing strict helper, but aggregate any failing case.
                match std::fs::read_dir(project.path()) {
                    Ok(entries) => {
                        for entry in entries {
                            match entry {
                                Ok(entry)
                                    if entry.file_name().to_string_lossy().contains(".kovenc-") =>
                                {
                                    failures.push(format!("{variant}/{layout}/{command} leftover sibling temporary {:?}", entry.file_name()));
                                    successful = false;
                                }
                                Err(error) => {
                                    failures.push(format!("{variant}/{layout}/{command} directory entry observation failed: {error}"));
                                    successful = false;
                                }
                                _ => {}
                            }
                        }
                    }
                    Err(error) => {
                        failures.push(format!(
                            "{variant}/{layout}/{command} directory observation failed: {error}"
                        ));
                        successful = false;
                    }
                }
            }
            if !successful {
                println!(
                    "LP01-return variant={variant} layout={layout} phase=native not executed (actual check/build incomplete)"
                );
                continue;
            }
            println!(
                "LP01-return variant={variant} layout={layout} phase=native begin (same emitted artifact)"
            );
            match std::process::Command::new(&executable).output() {
                Ok(output) => {
                    println!(
                        "LP01-return variant={variant} layout={layout} phase=native status={:?} stdout={} stderr={}",
                        output.status,
                        String::from_utf8_lossy(&output.stdout),
                        String::from_utf8_lossy(&output.stderr),
                    );
                    if output.status.code() != Some(0)
                        || output.stdout != expected.as_bytes()
                        || !output.stderr.is_empty()
                    {
                        failures.push(format!(
                            "{variant}/{layout}/native exact oracle failed: {output:?}"
                        ));
                    }
                }
                Err(error) => {
                    failures.push(format!("{variant}/{layout}/native launch failed: {error}"))
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "all six actual entries must satisfy the original strict LP-01 oracle; failures: {failures:?}"
    );
}

#[test]
fn mixed_loop_two_invariant_outer_return_cannot_reuse_either_moved_owner() {
    let original = two_invariant_outer_return_source();
    let jump = r#"if (i == 3) { println("jump"); return }"#;
    assert_eq!(original.matches(jump).count(), 1);
    for binding in ["older", "younger"] {
        let source = original.replacen(
            jump,
            &format!(
                r#"if (i == 3) {{ println("jump"); sink({binding}); show({binding}); return }}"#
            ),
            1,
        );
        let injected = format!("sink({binding}); show(");
        assert_eq!(source.matches(&injected).count(), 1);
        let moved_read = source.find(&injected).unwrap() + injected.len();
        let project = TestProject::create("mixed-loop-two-invariant-return-moved");
        let single = project.join("moved.ko");
        project.write("moved.ko", &source);
        let manifest = project.manifest(&["src"]);
        let (body, main) = source
            .split_once("fun main(): Unit")
            .expect("separate authored entry");
        project.write("src/app/Work.ko", &format!("package app\n{body}"));
        project.write(
            "src/app/Main.ko",
            &format!("package app\nfun main(): Unit{main}"),
        );
        // The actual illegal read is *inside* the return arm, not a
        // post-loop use that is unreachable on this path.
        for (is_project, input, expected_name, source_prefix) in [
            (false, single.as_path(), "moved.ko", 0),
            (true, manifest.as_path(), "Work.ko", "package app\n".len()),
        ] {
            let executable = project.join(if is_project {
                "must-not-build-project"
            } else {
                "must-not-build-single"
            });
            for command in ["check", "build"] {
                let mut args = vec![OsStr::new("--message-format=json"), OsStr::new(command)];
                if is_project {
                    args.push(OsStr::new("--project"));
                }
                args.push(input.as_os_str());
                if command == "build" {
                    if is_project {
                        args.extend([OsStr::new("--entry"), OsStr::new("app.main")]);
                    }
                    args.extend([OsStr::new("-o"), executable.as_os_str()]);
                }
                let result = run(args);
                assert_eq!(result.status.code(), Some(1), "{result:?}");
                assert!(result.stdout.is_empty(), "{result:?}");
                assert!(
                    !executable.exists(),
                    "{expected_name}/{command}: unexpected artifact"
                );
                super::assert_no_build_temporaries(project.path());
                let start = (source_prefix + moved_read) as u64;
                let stderr = String::from_utf8(result.stderr).unwrap();
                let first_error = stderr
                    .lines()
                    .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
                    .find(|diagnostic| diagnostic["severity"] == "error")
                    .unwrap_or_else(|| panic!("missing actual diagnostic: {stderr}"));
                let primary = &first_error["primary"];
                assert!(
                    first_error["code"] == "L0131"
                        && primary["source"].as_str().is_some_and(|source| {
                            std::path::Path::new(source).file_name()
                                == Some(OsStr::new(expected_name))
                        })
                        && primary["byte_start"].as_u64() == Some(start)
                        && primary["byte_end"].as_u64() == Some(start + binding.len() as u64),
                    "expected first error L0131 at {expected_name}/{command}:{start}, got {stderr}"
                );
            }
        }
    }
}

#[test]
fn mixed_loop_continue_cannot_reuse_a_consumed_outer_owner() {
    let jump = r#"if (i == 3) { println("jump"); continue }"#;
    assert_eq!(OUTER_LIVE_FRESH_CARRIER.matches(jump).count(), 1);
    let source = OUTER_LIVE_FRESH_CARRIER.replace(
        jump,
        r#"if (i == 3) { println("jump"); sink(outer); show(outer); continue }"#,
    );
    let project = TestProject::create("mixed-loop-outer-owner-moved");
    let single = project.join("moved.ko");
    project.write("moved.ko", &source);
    let manifest = project.manifest(&["src"]);
    let (body, main) = source
        .split_once("fun main(): Unit")
        .expect("separate authored entry");
    project.write("src/app/Work.ko", &format!("package app\n{body}"));
    project.write(
        "src/app/Main.ko",
        &format!("package app\nfun main(): Unit{main}"),
    );
    // Diagnose the immediate read in the authored continue arm, not the
    // separate use after the loop or any inferred next-iteration behavior.
    let injected = "sink(outer); show(";
    assert_eq!(source.matches(injected).count(), 1);
    let outer = source.find(injected).unwrap() + injected.len();
    for (result, expected_name, source_prefix) in [
        (
            run([
                OsStr::new("--message-format=json"),
                OsStr::new("check"),
                single.as_os_str(),
            ]),
            "moved.ko",
            0,
        ),
        (
            run([
                OsStr::new("--message-format=json"),
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
            "Work.ko",
            "package app\n".len(),
        ),
    ] {
        assert!(!result.status.success(), "{result:?}");
        let start = (source_prefix + outer) as u64;
        let stderr = String::from_utf8(result.stderr).unwrap();
        assert!(
            stderr
                .lines()
                .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
                .any(|diagnostic| {
                    let primary = &diagnostic["primary"];
                    diagnostic["code"] == "L0131"
                        && primary["source"].as_str().is_some_and(|source| {
                            std::path::Path::new(source).file_name()
                                == Some(OsStr::new(expected_name))
                        })
                        && primary["byte_start"].as_u64() == Some(start)
                        && primary["byte_end"].as_u64() == Some(start + "outer".len() as u64)
                }),
            "expected L0131 at {expected_name}:{start}, got {stderr}"
        );
    }
}

fn invariant_outer_break_source() -> String {
    let jump = r#"if (i == 3) { println("jump"); continue }"#;
    assert_eq!(OUTER_LIVE_FRESH_CARRIER.matches(jump).count(), 1);
    OUTER_LIVE_FRESH_CARRIER.replacen(jump, r#"if (i == 3) { println("jump"); break }"#, 1)
}

#[test]
fn mixed_loop_invariant_outer_owner_outlives_both_fresh_carrier_break_paths() {
    let source = invariant_outer_break_source();
    let (body, main) = source
        .split_once("fun main(): Unit")
        .expect("separate authored entry");
    let entry = format!("fun main(): Unit{main}");
    assert_eq!(body.matches("i < 4").count(), 1);
    assert_eq!(body.matches("i == 3").count(), 1);
    const TAIL: &str = "outer still live\nread\ndrop outer\ndone\ndrop outer\n";
    check_entries_with(&body.replace("i < 4", "i < 0"), &entry, TAIL);
    // Transfer the fresh owner on round 1, then leave the loop. Neither a
    // second carrier drop nor execution of the final two rounds is allowed.
    check_entries_with(
        &body.replace("i == 3", "i == 2"),
        &entry,
        &format!("retain\nfallthrough\ndrop 0\ntransfer\ndrop 1\njump\n{TAIL}"),
    );
    // Retain the fresh owner on round 2: its single lexical drop takes place
    // on the actual break edge, not at the post-loop outer owner's boundary.
    check_entries_with(
        body,
        &entry,
        &format!(
            "retain\nfallthrough\ndrop 0\ntransfer\ndrop 1\nfallthrough\nretain\njump\ndrop 2\n{TAIL}"
        ),
    );
}

#[test]
fn mixed_loop_break_cannot_reuse_a_consumed_outer_owner_after_loop() {
    let original = invariant_outer_break_source();
    let jump = r#"if (i == 3) { println("jump"); break }"#;
    assert_eq!(original.matches(jump).count(), 1);
    let source = original.replacen(
        jump,
        r#"if (i == 3) { println("jump"); sink(outer); break }"#,
        1,
    );
    let read = "show(outer)";
    assert_eq!(source.matches(read).count(), 1);
    let outer = source.find(read).unwrap() + "show(".len();
    let project = TestProject::create("mixed-loop-break-outer-owner-moved");
    let single = project.join("moved.ko");
    project.write("moved.ko", &source);
    let manifest = project.manifest(&["src"]);
    let (body, main) = source
        .split_once("fun main(): Unit")
        .expect("separate authored entry");
    project.write("src/app/Work.ko", &format!("package app\n{body}"));
    project.write(
        "src/app/Main.ko",
        &format!("package app\nfun main(): Unit{main}"),
    );
    // The source still contains the exact original post-loop read. The
    // consumed incoming break path must not restore that outer generation.
    for (result, expected_name, source_prefix) in [
        (
            run([
                OsStr::new("--message-format=json"),
                OsStr::new("check"),
                single.as_os_str(),
            ]),
            "moved.ko",
            0,
        ),
        (
            run([
                OsStr::new("--message-format=json"),
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
            "Work.ko",
            "package app\n".len(),
        ),
    ] {
        assert!(!result.status.success(), "{result:?}");
        assert!(result.stdout.is_empty(), "{result:?}");
        let start = (source_prefix + outer) as u64;
        let stderr = String::from_utf8(result.stderr).unwrap();
        assert!(
            stderr
                .lines()
                .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
                .any(|diagnostic| {
                    let primary = &diagnostic["primary"];
                    diagnostic["code"] == "L0131"
                        && primary["source"].as_str().is_some_and(|source| {
                            std::path::Path::new(source).file_name()
                                == Some(OsStr::new(expected_name))
                        })
                        && primary["byte_start"].as_u64() == Some(start)
                        && primary["byte_end"].as_u64() == Some(start + "outer".len() as u64)
                }),
            "expected L0131 at post-loop read {expected_name}:{start}, got {stderr}"
        );
    }
}

#[test]
fn mixed_loop_outer_common_tail_borrow_ends_before_each_fresh_cleanup() {
    // The original show(outer) remains after the loop. Add exactly one
    // synchronous Borrow call at the common tail before the jump guard:
    // both carrier choices have already been made, but neither physical
    // continuation has been selected yet.
    let anchor = "        take = !take\n";
    assert_eq!(OUTER_LIVE_FRESH_CARRIER.matches(anchor).count(), 1);
    let source =
        OUTER_LIVE_FRESH_CARRIER.replacen(anchor, "        show(outer)\n        take = !take\n", 1);
    let (body, main) = source
        .split_once("fun main(): Unit")
        .expect("separate authored entry");
    let entry = format!("fun main(): Unit{main}");
    assert_eq!(body.matches("i < 4").count(), 1);
    assert_eq!(body.matches("i == 3").count(), 1);
    const TAIL: &str = "outer still live\nread\ndrop outer\ndone\ndrop outer\n";
    // No completed iteration means no loop-body read or fresh resource.
    check_entries_with(&body.replace("i < 4", "i < 0"), &entry, TAIL);
    // On the retained continue, the read completes before the fresh owner
    // retires; on moved rounds the sink has already retired the fresh owner.
    let retained_continue = concat!(
        "retain\nread\ndrop outer\nfallthrough\ndrop 0\n",
        "transfer\ndrop 1\nread\ndrop outer\nfallthrough\n",
        "retain\nread\ndrop outer\njump\ndrop 2\n",
        "transfer\ndrop 3\nread\ndrop outer\nfallthrough\n",
    );
    check_entries_with(body, &entry, &format!("{retained_continue}{TAIL}"));
    // Changing only the original guard literal gives the moved continue and
    // retained natural edges, with exactly one read on each completed round.
    let moved_continue = concat!(
        "retain\nread\ndrop outer\nfallthrough\ndrop 0\n",
        "transfer\ndrop 1\nread\ndrop outer\njump\n",
        "retain\nread\ndrop outer\nfallthrough\ndrop 2\n",
        "transfer\ndrop 3\nread\ndrop outer\nfallthrough\n",
    );
    check_entries_with(
        &body.replace("i == 3", "i == 2"),
        &entry,
        &format!("{moved_continue}{TAIL}"),
    );
}

#[path = "mixed_loop_cleanup/two_outer_common.rs"]
mod two_outer_common;

#[path = "mixed_loop_cleanup/invariant_peer.rs"]
mod invariant_peer;

#[path = "mixed_loop_cleanup/nested_break.rs"]
mod nested_break;

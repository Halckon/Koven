use super::super::*;

const ORIGINAL: &str = include_str!(
    "../../../../lang-codegen/src/ssa/unit_plan_tests/fixtures/cb03_owned_no_capture.ko"
);
const FORWARDED: &str = include_str!(
    "../../../../lang-codegen/src/ssa/unit_plan_tests/fixtures/cb03_owned_forwarded.ko"
);

#[test]
fn thin_owned_move_callback_transfers_only_to_the_actual_tail_callee() {
    // Keep the authored single-file program intact. Project separates provider from caller.
    let unrelated = format!(
        "{}\nfun unrelated(own body: move () -> Int): Int = body()\n",
        ORIGINAL.replacen("= body()", "= 21", 1)
    );
    let capturing = format!(
        "{}\nfun runtimeValue(): Int = 20\n",
        ORIGINAL
            .replace("val value = 20", "val value = runtimeValue()")
            .replace("move { 21 }", "move { value + 1 }")
    );
    for (source, accepted) in [(ORIGINAL, true), (&unrelated, false), (&capturing, false)] {
        let project = TestProject::create("thin-owned-move-callback");
        let manifest = project.manifest(&["src"]);
        let single = project.join("Single.ko");
        project.write("Single.ko", source);
        let (provider, caller) = source.split_once('\n').unwrap();
        project.write("src/app/Callback.ko", &format!("package app\n{provider}\n"));
        project.write("src/app/Main.ko", &format!("package app\n{caller}"));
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
            if accepted {
                assert_eq!(output.status.code(), Some(0), "{output:?}");
                assert_eq!(output.stdout, b"21\n20\n", "{output:?}");
                assert!(output.stderr.is_empty(), "{output:?}");
            } else {
                assert!(!output.status.success(), "{output:?}");
                assert!(output.stdout.is_empty(), "{output:?}");
                assert!(
                    String::from_utf8_lossy(&output.stderr)
                        .contains("frontend lowering failed with UnsupportedNode"),
                    "{output:?}"
                );
            }
        }
        assert_no_build_temporaries(project.path());
    }
}

#[test]
fn thin_owned_move_callback_transfers_through_one_relay_and_one_terminal_cleanup() {
    let project = TestProject::create("thin-owned-forwarded");
    let manifest = project.manifest(&["src"]);
    let single = project.join("Single.ko");
    project.write("Single.ko", FORWARDED);
    let (provider, caller_body) = FORWARDED.split_once("fun main").unwrap();
    project.write("src/app/Callback.ko", &format!("package app\n{provider}"));
    project.write(
        "src/app/Main.ko",
        &format!("package app\nfun main{caller_body}"),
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
        // Both emitted bodies independently recheck their exact SSA: relay
        // DirectCall(formal) -> Return, terminal Invoke -> one Drop -> Return.
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(output.stdout, b"21\n20\n", "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
    assert_no_build_temporaries(project.path());
}

#[test]
fn owned_callback_forward_refuses_scalar_capture_without_an_environment_contract() {
    // A runtime Int snapshot is not an environment-free callable. The relay
    // must not discard the captured value or replace it with a thin token.
    let capturing = FORWARDED
        .replacen("val value = 20", "val value = runtimeValue()", 1)
        .replacen("relay(move { 21 })", "relay(move { value + 1 })", 1);
    assert_ne!(capturing, FORWARDED);
    let source = format!("{capturing}\nfun runtimeValue(): Int = 20\n");
    assert_checked_owned_relay_refusal("thin-owned-scalar-capture-forward", &source);
}

#[test]
fn owned_callback_forward_is_checked_but_ambiguous_tokens_leave_no_artifact() {
    // Two different formation tokens of the same function type cannot
    // share this exact one-hop receipt.
    let ambiguous = FORWARDED.replace(
        "val result = relay(move { 21 })",
        "val result = relay(move { 21 })\n    val second = relay(move { 22 })\n    println(\"${second}\")",
    );
    assert_checked_owned_relay_refusal("thin-owned-ambiguous-forward", &ambiguous);
}

#[test]
fn owned_callback_forward_refuses_a_terminal_that_never_invokes_its_formal() {
    // The only direct ingress still transfers one owned callback. A function
    // entry retirement is not the required terminal invocation's CallReturn.
    let non_invoking = FORWARDED.replacen("= callback()", "= 21", 1);
    assert_ne!(non_invoking, FORWARDED);
    assert_checked_owned_relay_refusal("thin-owned-non-invoking-terminal", &non_invoking);
}

#[test]
fn owned_callback_forward_refuses_two_relays_even_with_a_valid_leaf() {
    // Each formal is moved only once, and the leaf would invoke the callback.
    // There is no original-formation receipt for the second relay's ingress.
    let two_relays = FORWARDED.replacen(
        "= callOnce(relayBody)",
        "= relayAgain(relayBody)\nfun relayAgain(own nextBody: move () -> Int): Int = callOnce(nextBody)",
        1,
    );
    assert_ne!(two_relays, FORWARDED);
    assert_checked_owned_relay_refusal("thin-owned-two-relays", &two_relays);
}

fn assert_checked_owned_relay_refusal(label: &str, source: &str) {
    let project = TestProject::create(label);
    let manifest = project.manifest(&["src"]);
    let single = project.join("Single.ko");
    project.write("Single.ko", source);
    let (provider, caller_body) = source.split_once("fun main").unwrap();
    project.write("src/app/Callback.ko", &format!("package app\n{provider}"));
    project.write(
        "src/app/Main.ko",
        &format!("package app\nfun main{caller_body}"),
    );

    for check in [
        run([OsStr::new("check"), single.as_os_str()]),
        run([
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ]),
    ] {
        assert!(check.status.success(), "{label}: {check:?}");
        assert!(
            check.stdout.is_empty() && check.stderr.is_empty(),
            "{check:?}"
        );
    }

    let single_path = project.join("SingleForward");
    let project_path = project.join("ProjectForward");
    for build in [
        run([
            OsStr::new("build"),
            single.as_os_str(),
            OsStr::new("-o"),
            single_path.as_os_str(),
        ]),
        project_build(&manifest, "app.main", &project_path, None),
    ] {
        assert!(!build.status.success(), "{label}: {build:?}");
        assert!(build.stdout.is_empty(), "{build:?}");
        assert!(
            String::from_utf8_lossy(&build.stderr)
                .contains("frontend lowering failed with UnsupportedNode"),
            "{build:?}"
        );
    }
    assert!(!single_path.exists() && !project_path.exists());
    assert_no_build_temporaries(project.path());
}

#[test]
fn thin_owned_callback_return_families_keep_direct_and_one_hop_owned_results() {
    let cases: &[(&str, &str, &[u8])] = &[
        (
            "direct-long",
            include_str!(
                "../../../../lang-codegen/src/ssa/unit_plan_tests/fixtures/tm01_return/direct-long.ko"
            ),
            b"21\n20\n",
        ),
        (
            "direct-float",
            include_str!(
                "../../../../lang-codegen/src/ssa/unit_plan_tests/fixtures/tm01_return/direct-float.ko"
            ),
            b"21.5\n20\n",
        ),
        (
            "direct-string",
            include_str!(
                "../../../../lang-codegen/src/ssa/unit_plan_tests/fixtures/tm01_return/direct-string.ko"
            ),
            b"fresh\n20\n",
        ),
        (
            "direct-returned",
            include_str!(
                "../../../../lang-codegen/src/ssa/unit_plan_tests/fixtures/tm01_return/direct-returned.ko"
            ),
            b"21\n20\ndrop 21\n",
        ),
        (
            "relay-long",
            include_str!(
                "../../../../lang-codegen/src/ssa/unit_plan_tests/fixtures/tm01_return/relay-long.ko"
            ),
            b"21\n20\n",
        ),
        (
            "relay-float",
            include_str!(
                "../../../../lang-codegen/src/ssa/unit_plan_tests/fixtures/tm01_return/relay-float.ko"
            ),
            b"21.5\n20\n",
        ),
        (
            "relay-string",
            include_str!(
                "../../../../lang-codegen/src/ssa/unit_plan_tests/fixtures/tm01_return/relay-string.ko"
            ),
            b"fresh\n20\n",
        ),
        (
            "relay-returned",
            include_str!(
                "../../../../lang-codegen/src/ssa/unit_plan_tests/fixtures/tm01_return/relay-returned.ko"
            ),
            b"21\n20\ndrop 21\n",
        ),
    ];
    for &(label, source, expected) in cases {
        let project = TestProject::create(label);
        let manifest = project.manifest(&["src"]);
        let single = project.join("Single.ko");
        project.write("Single.ko", source);
        let (provider, caller) = source.split_once("fun main").unwrap();
        project.write("src/app/Provider.ko", &format!("package app\n{provider}"));
        project.write("src/app/Main.ko", &format!("package app\nfun main{caller}"));

        for output in [
            run([OsStr::new("check"), single.as_os_str()]),
            run([
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
        ] {
            assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
            assert!(
                output.stdout.is_empty() && output.stderr.is_empty(),
                "{label}: {output:?}"
            );
        }

        // Actual built artifacts, not a second build of each run command.
        let executable = project.join("single-return");
        let project_executable = project.join("project-return");
        for built in [
            run([
                OsStr::new("build"),
                single.as_os_str(),
                OsStr::new("-o"),
                executable.as_os_str(),
            ]),
            project_build(&manifest, "app.main", &project_executable, None),
        ] {
            assert_eq!(built.status.code(), Some(0), "{label}: {built:?}");
            assert!(
                built.stdout.is_empty() && built.stderr.is_empty(),
                "{label}: {built:?}"
            );
        }
        for executable in [executable, project_executable] {
            let output = std::process::Command::new(executable)
                .output()
                .expect("execute exact built artifact");
            assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
            assert_eq!(output.stdout, expected, "{label}");
            assert!(output.stderr.is_empty(), "{label}: {output:?}");
        }
        assert_no_build_temporaries(project.path());
    }
}

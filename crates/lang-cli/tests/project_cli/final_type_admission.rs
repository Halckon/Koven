//! SPEC-0319 普通 project 与 constant fallback 共用最终类型准入。

use super::{OsStr, TestProject, project_build, run};

#[path = "../support/final_type_admission.rs"]
mod support;

use support::{PROBES, RejectionCase, assert_rejections, directory_snapshot, expected_diagnostic};

const CONSTANT_PREFIX: &str = "const val FINAL_TYPE_ADMISSION_MARKER: Int = 1\n";

#[test]
fn project_probe_roots_reject_before_codegen() {
    assert_project_probes("");
}

#[test]
fn project_const_fallback_keeps_type_admission() {
    // 与原始单一真源分开生成；这 47 个 UTF-8 字节把根因移至第二行。
    assert_eq!(CONSTANT_PREFIX.len(), 47);
    let shifted_spans = [(87, 93), (91, 97), (76, 77), (79, 80)];
    for (probe, (start, end)) in PROBES.iter().zip(shifted_spans) {
        let expected = expected_diagnostic(probe, probe.name, CONSTANT_PREFIX);
        assert_eq!(expected["primary"]["byte_start"], start);
        assert_eq!(expected["primary"]["byte_end"], end);
        assert_eq!(expected["primary"]["start"]["line"], 2);
        assert_eq!(expected["primary"]["end"]["line"], 2);
    }
    assert_project_probes(CONSTANT_PREFIX);
}

fn assert_project_probes(prefix: &str) {
    let mut cases = Vec::new();
    for probe in &PROBES {
        for command in ["build", "run"] {
            for format in ["human", "json"] {
                let context = format!(
                    "{} {command} {format} constants={}",
                    probe.name,
                    !prefix.is_empty()
                );
                let project = TestProject::create("final-type-admission");
                let manifest = project.manifest(&["src"]);
                let source_name = format!("src/{}", probe.name);
                project.write(&source_name, &format!("{prefix}{}", probe.text));
                let executable = project.join("rejected-program");
                let before = directory_snapshot(project.path());
                let format_option = format!("--message-format={format}");
                let output = if command == "build" {
                    project_build(&manifest, "main", &executable, Some(format))
                } else {
                    run([
                        OsStr::new(&format_option),
                        OsStr::new("run"),
                        OsStr::new("--project"),
                        manifest.as_os_str(),
                        OsStr::new("--entry"),
                        OsStr::new("main"),
                    ])
                };
                let expected = expected_diagnostic(probe, &source_name, prefix);
                cases.push(RejectionCase {
                    context,
                    output,
                    format,
                    expected,
                    before,
                    after: directory_snapshot(project.path()),
                    executable_exists: executable.exists(),
                });
            }
        }
    }
    assert_rejections(&cases, 1);
    assert_numeric_range_project(prefix);
}

fn assert_numeric_range_project(prefix: &str) {
    for command in ["build", "run"] {
        for format in ["human", "json"] {
            let project = TestProject::create("numeric-range-0329");
            let manifest = project.manifest(&["src"]);
            project.write(
                "src/p34_for_range.ko",
                &format!("{prefix}{}", support::NUMERIC_RANGE_SOURCE),
            );
            let executable = project.join("numeric-range");
            let before = directory_snapshot(project.path());
            let format_option = format!("--message-format={format}");
            let output = if command == "build" {
                project_build(&manifest, "main", &executable, Some(format))
            } else {
                run([
                    OsStr::new(&format_option),
                    OsStr::new("run"),
                    OsStr::new("--project"),
                    manifest.as_os_str(),
                    OsStr::new("--entry"),
                    OsStr::new("main"),
                ])
            };
            eprintln!(
                "p34 success {command} {format} constants={}: {output:?}",
                !prefix.is_empty()
            );
            assert_eq!(output.status.code(), Some(0), "{output:?}");
            assert!(output.stderr.is_empty(), "{output:?}");
            assert_eq!(
                output.stdout,
                if command == "run" {
                    b"for-range\n".as_slice()
                } else {
                    b"".as_slice()
                }
            );
            assert_eq!(executable.exists(), command == "build");
            let mut after = directory_snapshot(project.path());
            if command == "build" {
                super::build_outputs::assert_debug_bundle(&executable);
                after.retain(|(path, _)| !super::build_outputs::is_final_output(&executable, path));
            }
            assert_eq!(after, before, "source bytes and temporary output cleanup");
        }
    }
}

#[test]
fn project_deferred_user_message_build_preserves_source_root() {
    let deferred = support::deferred_user_message_probe();
    let mut cases = Vec::new();
    for (probe, message) in [
        (
            &deferred,
            "type checking could not complete: the value representation of Any is unresolved",
        ),
        (
            &PROBES[2],
            "for source requires a compiler-bound sequential container, View, IntRange or LongRange",
        ),
    ] {
        for format in ["human", "json"] {
            let project = TestProject::create("deferred-message-0324");
            let manifest = project.manifest(&["src"]);
            let source_name = format!("src/{}", probe.name);
            project.write(&source_name, probe.text);
            let executable = project.join("rejected-program");
            let before = directory_snapshot(project.path());
            let output = project_build(&manifest, "main", &executable, Some(format));
            let mut expected = expected_diagnostic(probe, &source_name, "");
            expected["message"] = message.into();
            cases.push(RejectionCase {
                context: format!("SPEC-0324 project build {format}"),
                output,
                format,
                expected,
                before,
                after: directory_snapshot(project.path()),
                executable_exists: executable.exists(),
            });
        }
    }
    support::assert_rejections_count(&cases, 1, 4);
}

#[test]
fn project_result_propagation_preserves_source_root() {
    assert_result_propagation_project_build("");
}

#[test]
fn project_constant_result_propagation_preserves_source_root() {
    assert_eq!(CONSTANT_PREFIX.len(), 47);
    assert_result_propagation_project_build(CONSTANT_PREFIX);
}

fn assert_result_propagation_project_build(prefix: &str) {
    for format in ["human", "json"] {
        let project = TestProject::create("static-recovery-0323");
        let manifest = project.manifest(&["src"]);
        project.write(
            "src/p16_result_q.ko",
            &format!("{prefix}{}", support::PROPAGATION_SOURCE),
        );
        let executable = project.join("result-propagation");
        let before = directory_snapshot(project.path());
        let output = project_build(&manifest, "main", &executable, Some(format));
        support::assert_static_run(&output, b"");
        let executed = std::process::Command::new(&executable)
            .output()
            .expect("execute the built Result propagation program");
        support::assert_static_run(&executed, b"question\n");
        super::build_outputs::assert_debug_bundle(&executable);
        let mut after = directory_snapshot(project.path());
        after.retain(|(path, _)| !super::build_outputs::is_final_output(&executable, path));
        assert_eq!(after, before);
    }
}

#[test]
fn project_integer_control_joins_execute() {
    let project = TestProject::create("control-join-0326");
    let manifest = project.manifest(&["src"]);
    project.write(
        "src/main.ko",
        include_str!("../fixtures/control-join-0326/integer_joins.ko"),
    );
    let executable = project.join("local-unit");
    let built = project_build(&manifest, "main", &executable, None);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    assert!(
        built.stdout.is_empty() && built.stderr.is_empty(),
        "{built:?}"
    );
    let launched = std::process::Command::new(&executable)
        .output()
        .expect("ordinary executable");
    assert_eq!(launched.status.code(), Some(0), "{launched:?}");
    assert_eq!(launched.stdout, b"joined\n");
    assert!(launched.stderr.is_empty(), "{launched:?}");
    super::assert_no_build_temporaries(project.path());
}

#[test]
fn project_mixed_control_join_build_preserves_source_rejection() {
    let prefix = "";
    let mut cases = Vec::new();
    for probe in &support::control_join_probes() {
        for format in ["human", "json"] {
            let project = TestProject::create("control-join-0326");
            let manifest = project.manifest(&["src"]);
            let source_name = format!("src/{}", probe.name);
            project.write(&source_name, &format!("{prefix}{}", probe.text));
            let executable = project.join("rejected-program");
            let before = directory_snapshot(project.path());
            let output = project_build(&manifest, "main", &executable, Some(format));
            cases.push(RejectionCase {
                context: format!("SPEC-0326 build {format}"),
                output,
                format,
                expected: expected_diagnostic(probe, &source_name, prefix),
                before,
                after: directory_snapshot(project.path()),
                executable_exists: executable.exists(),
            });
        }
    }
    support::assert_rejections_count(&cases, 1, 4);
}

#[test]
fn project_assignment_capture_build_preserves_ownership_rejection() {
    let prefix = "";
    let probe = &support::assignment_capture_probe();
    let mut cases = Vec::new();
    for format in ["human", "json"] {
        let project = TestProject::create("assignment-capture-0325");
        let manifest = project.manifest(&["src"]);
        let source_name = format!("src/{}", probe.name);
        project.write(&source_name, &format!("{prefix}{}", probe.text));
        let executable = project.join("rejected-program");
        let before = directory_snapshot(project.path());
        let output = project_build(&manifest, "main", &executable, Some(format));
        cases.push(RejectionCase {
            context: format!("SPEC-0325 build {format}"),
            output,
            format,
            expected: expected_diagnostic(probe, &source_name, prefix),
            before,
            after: directory_snapshot(project.path()),
            executable_exists: executable.exists(),
        });
    }
    support::assert_rejections_count(&cases, 1, 2);
}

#[test]
fn project_local_assignment_unit_value_executes() {
    let project = TestProject::create("assignment-unit-0325");
    let manifest = project.manifest(&["src"]);
    project.write(
        "src/main.ko",
        include_str!("../fixtures/simple-assignment-0325/local_unit.ko"),
    );
    let executable = project.join("local-unit");
    let built = project_build(&manifest, "main", &executable, None);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    assert!(
        built.stdout.is_empty() && built.stderr.is_empty(),
        "{built:?}"
    );
    let launched = std::process::Command::new(&executable)
        .output()
        .expect("ordinary executable");
    assert_eq!(launched.status.code(), Some(0), "{launched:?}");
    assert_eq!(launched.stdout, b"assigned\n");
    assert!(launched.stderr.is_empty(), "{launched:?}");
    super::assert_no_build_temporaries(project.path());
}

#[test]
fn project_static_companion_runs_and_preserves_source() {
    for format in ["human", "json"] {
        let project = TestProject::create("static-companion");
        let manifest = project.manifest(&["src"]);
        project.write("src/p28_companion.ko", support::COMPANION_SOURCE);
        let before = directory_snapshot(project.path());
        let output = run([
            OsStr::new(&format!("--message-format={format}")),
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("main"),
        ]);
        support::assert_static_run(&output, b"companion\n");
        assert_eq!(directory_snapshot(project.path()), before);
    }
}

//! Strict LP-01 bare Break acceptance; reuse the original pending-source diagnostic.
//! The exact two-invariant-owner contract retains all other rejection boundaries.
use super::{TestProject, run};
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const SOURCE: &str = include_str!(
    "../../../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko"
);
const CONTINUE: &str = r#"if (i == 3) { println("jump"); continue }"#;
const BREAK: &str = r#"if (i == 3) { println("jump"); break }"#;
const TAIL: &str = "both outer owners still live\nread\ndrop older\nread\ndrop younger\ndone\ndrop younger\ndrop older\n";

fn break_source() -> String {
    assert_eq!(SOURCE.matches(CONTINUE).count(), 1);
    assert_eq!(SOURCE.matches("continue").count(), 1);
    // Exactly the existing legal two-invariant-outer frontend neighbor.
    let source = SOURCE.replacen(CONTINUE, BREAK, 1);
    assert_eq!(source.matches(BREAK).count(), 1);
    source
}

fn prepare(label: &str, source: &str) -> (TestProject, PathBuf, PathBuf, String, String) {
    let project = TestProject::create(label);
    let single = project.join("mixed.ko");
    project.write("mixed.ko", source);
    let manifest = project.manifest(&["src"]);
    let (body, main) = source
        .split_once("fun main(): Unit")
        .expect("separate authored entry");
    let work_source = format!("package app\n{body}");
    let main_source = format!("package app\nfun main(): Unit{main}");
    project.write("src/app/Work.ko", &work_source);
    project.write("src/app/Main.ko", &main_source);
    (project, single, manifest, work_source, main_source)
}

fn invoke(command: &str, input: &Path, executable: &Path, is_project: bool) -> Output {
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
    run(args)
}

fn temporary_entries(project: &TestProject) -> Result<Vec<String>, std::io::Error> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(project.path())? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.contains(".kovenc-") {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

#[test]
fn mixed_loop_two_invariant_outer_break_observes_each_actual_entry() {
    let source = break_source();
    assert_eq!(source.matches("i < 4").count(), 1);
    assert_eq!(source.matches("i == 3").count(), 1);
    let mut failures = Vec::new();
    for (variant, source, expected) in [
        ("zero", source.replace("i < 4", "i < 0"), TAIL.to_owned()),
        (
            "moved-break-i2",
            source.replace("i == 3", "i == 2"),
            format!("retain\nfallthrough\ndrop 0\ntransfer\ndrop 1\njump\n{TAIL}"),
        ),
        (
            "retained-break-i3",
            source,
            format!(
                "retain\nfallthrough\ndrop 0\ntransfer\ndrop 1\nfallthrough\nretain\njump\ndrop 2\n{TAIL}"
            ),
        ),
    ] {
        let (project, single, manifest, work_source, main_source) =
            prepare("mixed-loop-two-outer-break-observe", &source);
        println!("LP01-break variant={variant} single mixed.ko={source:?}");
        println!(
            "LP01-break variant={variant} project Work.ko={work_source:?} Main.ko={main_source:?}"
        );
        for (layout, input, is_project) in [
            ("single", single.as_path(), false),
            ("project", manifest.as_path(), true),
        ] {
            let executable = project.join(if is_project {
                "break-project"
            } else {
                "break-single"
            });
            let mut successful = true;
            for command in ["check", "build"] {
                let output = invoke(command, input, &executable, is_project);
                let artifact = executable.exists();
                println!(
                    "LP01-break {variant}/{layout}/{command} status={:?} artifact={artifact} stdout={} stderr={}",
                    output.status,
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr),
                );
                let expected_artifact = command == "build" && output.status.success();
                let temporaries = temporary_entries(&project);
                if output.status.code() != Some(0)
                    || !output.stdout.is_empty()
                    || !output.stderr.is_empty()
                    || artifact != expected_artifact
                    || !temporaries.as_ref().is_ok_and(Vec::is_empty)
                {
                    successful = false;
                    failures.push(format!(
                        "{variant}/{layout}/{command}: {output:?}, artifact={artifact}, expected={expected_artifact}, temporaries={temporaries:?}"
                    ));
                }
            }
            // Never execute a build after a rejected check, failed build, missing
            // output, unexpected diagnostics or non-atomic publication.
            if !successful {
                println!(
                    "LP01-break {variant}/{layout}/native not executed (incomplete actual check/build)"
                );
                continue;
            }
            match Command::new(&executable).output() {
                Ok(output) => {
                    println!(
                        "LP01-break {variant}/{layout}/native status={:?} stdout={} stderr={}",
                        output.status,
                        String::from_utf8_lossy(&output.stdout),
                        String::from_utf8_lossy(&output.stderr)
                    );
                    if output.status.code() != Some(0)
                        || output.stdout != expected.as_bytes()
                        || !output.stderr.is_empty()
                    {
                        failures.push(format!("{variant}/{layout}/native: {output:?}"));
                    }
                }
                Err(error) => failures.push(format!("{variant}/{layout}/native: {error}")),
            }
        }
    }
    assert!(
        failures.is_empty(),
        "all six actual entries must satisfy the strict Break oracle: {failures:?}"
    );
}

#[test]
fn mixed_loop_two_invariant_outer_break_cannot_reuse_either_moved_owner_after_loop() {
    let original = break_source();
    let mut failures = Vec::new();
    for binding in ["older", "younger"] {
        let source = original.replacen(
            BREAK,
            &format!(r#"if (i == 3) {{ println("jump"); sink({binding}); break }}"#),
            1,
        );
        let read = format!("show({binding})");
        assert_eq!(source.matches(&read).count(), 1);
        // Unlike Return, the post-loop use is reachable through the actual Break.
        let moved_read = source.find(&read).unwrap() + "show(".len();
        let (project, single, manifest, _, _) =
            prepare("mixed-loop-two-outer-break-moved", &source);
        for (is_project, input, expected_name, prefix) in [
            (false, single.as_path(), "mixed.ko", 0),
            (true, manifest.as_path(), "Work.ko", "package app\n".len()),
        ] {
            let executable = project.join(if is_project {
                "must-not-build-project"
            } else {
                "must-not-build-single"
            });
            for command in ["check", "build"] {
                let output = invoke(command, input, &executable, is_project);
                let start = (prefix + moved_read) as u64;
                let stderr = String::from_utf8_lossy(&output.stderr);
                let records = stderr
                    .lines()
                    .map(serde_json::from_str::<serde_json::Value>)
                    .collect::<Result<Vec<_>, _>>();
                let exact = records
                    .as_ref()
                    .ok()
                    .and_then(|records| records.iter().find(|d| d["severity"] == "error"))
                    .is_some_and(|first| {
                        let primary = &first["primary"];
                        first["code"] == "L0131"
                            && primary["source"].as_str().is_some_and(|source| {
                                Path::new(source).file_name() == Some(OsStr::new(expected_name))
                            })
                            && primary["byte_start"].as_u64() == Some(start)
                            && primary["byte_end"].as_u64() == Some(start + binding.len() as u64)
                    });
                let artifact = executable.exists();
                let temporaries = temporary_entries(&project);
                println!(
                    "LP01-break negative {binding}/{expected_name}/{command} status={:?} artifact={artifact} stderr={stderr}",
                    output.status
                );
                if output.status.code() != Some(1)
                    || !output.stdout.is_empty()
                    || artifact
                    || !exact
                    || !temporaries.as_ref().is_ok_and(Vec::is_empty)
                {
                    failures.push(format!("{binding}/{expected_name}/{command}: expected first L0131 at {start}, got {output:?}, artifact={artifact}, temporaries={temporaries:?}"));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "Break moved-owner negative failures: {failures:?}"
    );
}

// Two specifically approved common-tail neighbors; preserve exact original
// source and real dual-entry native/cleanup evidence.
fn residual_common_source(root: &str, jump: &str) -> String {
    let anchor = "        take = !take\n";
    assert_eq!(SOURCE.matches(anchor).count(), 1);
    assert_eq!(SOURCE.matches("continue").count(), 1);
    SOURCE
        .replacen(anchor, &format!("        show({root})\n{anchor}"), 1)
        .replacen("continue", jump, 1)
}

#[test]
fn two_outer_common_residuals_observe_each_public_entry() {
    let mut failures = Vec::new();
    for (label, root, jump, prefix) in [
        (
            "older-break",
            "older",
            "break",
            "retain\nread\ndrop older\nfallthrough\ndrop 0\ntransfer\ndrop 1\nread\ndrop older\nfallthrough\nretain\nread\ndrop older\njump\ndrop 2\n",
        ),
        (
            "younger-continue",
            "younger",
            "continue",
            "retain\nread\ndrop younger\nfallthrough\ndrop 0\ntransfer\ndrop 1\nread\ndrop younger\nfallthrough\nretain\nread\ndrop younger\njump\ndrop 2\ntransfer\ndrop 3\nread\ndrop younger\nfallthrough\n",
        ),
    ] {
        let source = residual_common_source(root, jump);
        let (project, single, manifest, work, main) = prepare(label, &source);
        println!("{label} single={source:?} project work={work:?} main={main:?}");
        for (layout, input, is_project) in [
            ("single", single.as_path(), false),
            ("project", manifest.as_path(), true),
        ] {
            let output = project.join(layout);
            let mut admitted = true;
            for stage in ["check", "build"] {
                let result = invoke(stage, input, &output, is_project);
                let artifact = match std::fs::symlink_metadata(&output) {
                    Ok(_) => true,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
                    Err(error) => panic!("cannot inspect actual artifact: {error}"),
                };
                let temporaries = temporary_entries(&project).unwrap();
                println!(
                    "{label}/{layout}/{stage}: {result:?}; artifact={artifact}, staging={temporaries:?}"
                );
                let expected_artifact = stage == "build" && result.status.success();
                if result.status.code() != Some(0)
                    || !result.stdout.is_empty()
                    || !result.stderr.is_empty()
                    || artifact != expected_artifact
                    || (expected_artifact && !output.is_file())
                    || !temporaries.is_empty()
                {
                    failures.push(format!(
                        "{label}/{layout}/{stage}: {result:?}, artifact={artifact}"
                    ));
                    admitted = false;
                }
            }
            if admitted {
                let result = crate::bounded_iteration_run::run(&output);
                assert_eq!(
                    result.status.code(),
                    Some(0),
                    "{label}/{layout}: {result:?}"
                );
                assert_eq!(
                    result.stdout,
                    format!("{prefix}{TAIL}").as_bytes(),
                    "{label}/{layout}"
                );
                assert!(result.stderr.is_empty(), "{label}/{layout}: {result:?}");
            } else {
                println!("{label}/{layout}: native not executed");
            }
        }
    }
    assert!(failures.is_empty(), "unclosed actual entries: {failures:?}");
}

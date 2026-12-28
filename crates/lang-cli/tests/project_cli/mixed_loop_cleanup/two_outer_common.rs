//! Exact positive and L0131 boundary for two invariant outer roots plus
//! one common-tail synchronous older Borrow before guarded Continue.
use super::*;

const SOURCE: &str = include_str!(
    "../../../../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko"
);

fn common_source() -> String {
    let anchor = "        take = !take\n";
    assert_eq!(SOURCE.matches(anchor).count(), 1);
    SOURCE.replacen(anchor, "        show(older)\n        take = !take\n", 1)
}

#[test]
fn mixed_loop_two_invariant_outer_common_tail_borrow_ends_on_both_edges() {
    let source = common_source();
    let (body, main) = source.split_once("fun main(): Unit").unwrap();
    let entry = format!("fun main(): Unit{main}");
    assert_eq!(body.matches("i < 4").count(), 1);
    assert_eq!(body.matches("i == 3").count(), 1);
    const TAIL: &str = "both outer owners still live\nread\ndrop older\nread\ndrop younger\ndone\ndrop younger\ndrop older\n";
    check_entries_with(&body.replace("i < 4", "i < 0"), &entry, TAIL);
    let moved_continue = concat!(
        "retain\nread\ndrop older\nfallthrough\ndrop 0\n",
        "transfer\ndrop 1\nread\ndrop older\njump\n",
    );
    check_entries_with(
        &body.replace("i < 4", "i < 2").replace("i == 3", "i == 2"),
        &entry,
        &format!("{moved_continue}{TAIL}"),
    );
    let retained_continue = concat!(
        "retain\nread\ndrop older\nfallthrough\ndrop 0\n",
        "transfer\ndrop 1\nread\ndrop older\nfallthrough\n",
        "retain\nread\ndrop older\njump\ndrop 2\n",
        "transfer\ndrop 3\nread\ndrop older\nfallthrough\n",
    );
    check_entries_with(body, &entry, &format!("{retained_continue}{TAIL}"));
}

#[test]
fn mixed_loop_two_invariant_outer_common_tail_rejects_each_moved_root() {
    let original = common_source();
    for root in ["older", "younger"] {
        let call = format!("        sink({root})\n        show({root})\n        show(older)\n");
        let source = original.replacen("        show(older)\n", &call, 1);
        let read = format!("sink({root})\n        show(");
        assert_eq!(source.matches(&read).count(), 1);
        let moved_read = source.find(&read).unwrap() + read.len();
        let project = TestProject::create("mixed-loop-two-outer-common-moved");
        let single = project.join("moved.ko");
        project.write("moved.ko", &source);
        let manifest = project.manifest(&["src"]);
        let (body, main) = source.split_once("fun main(): Unit").unwrap();
        project.write("src/app/Work.ko", &format!("package app\n{body}"));
        project.write(
            "src/app/Main.ko",
            &format!("package app\nfun main(): Unit{main}"),
        );
        for (is_project, input, expected_name, prefix) in [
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
                assert!(!executable.exists(), "unexpected artifact");
                super::super::assert_no_build_temporaries(project.path());
                let start = (prefix + moved_read) as u64;
                let stderr = String::from_utf8(result.stderr).unwrap();
                let diagnostic = stderr
                    .lines()
                    .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
                    .find(|diagnostic| diagnostic["severity"] == "error")
                    .unwrap_or_else(|| panic!("missing actual error: {stderr}"));
                let primary = &diagnostic["primary"];
                assert!(
                    diagnostic["code"] == "L0131"
                        && primary["source"].as_str().is_some_and(|source| {
                            std::path::Path::new(source).file_name()
                                == Some(OsStr::new(expected_name))
                        })
                        && primary["byte_start"].as_u64() == Some(start)
                        && primary["byte_end"].as_u64() == Some(start + root.len() as u64),
                    "expected first L0131 at {expected_name}/{command}:{start}, got {stderr}"
                );
            }
        }
    }
}

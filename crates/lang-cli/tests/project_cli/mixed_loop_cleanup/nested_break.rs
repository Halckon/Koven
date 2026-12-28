//! Distinct bounds and actual inner false edge for the approved LP-X05 scope.
use super::*;
const ORIGINAL: &str = include_str!(
    "../../../../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko"
);
const ANCHOR: &str = "        i = i + 1\n";
const INSERT: &str = "        while (i < 5) { println(\"inner\"); break }\n";
const TAIL: &str = "both outer owners still live\nread\ndrop older\nread\ndrop younger\ndone\ndrop younger\ndrop older\n";

fn source() -> String {
    assert_eq!(ORIGINAL.matches(ANCHOR).count(), 1);
    ORIGINAL.replacen(ANCHOR, &format!("{ANCHOR}{INSERT}"), 1)
}

#[test]
fn lp_x05_nested_break_preserves_outer_cleanup_at_distinct_trip_bounds() {
    let text = source();
    let (body, main) = text.split_once("fun main(): Unit").unwrap();
    let entry = format!("fun main(): Unit{main}");
    const FIRST: &str = "retain\ninner\nfallthrough\ndrop 0\n";
    const MOVED_SECOND: &str = "transfer\ndrop 1\ninner\njump\n";
    for (rounds, threshold, inner_bound, expected) in [
        (0, 3, 5, TAIL.to_owned()),
        (1, 3, 5, format!("{FIRST}{TAIL}")),
        (2, 2, 5, format!("{FIRST}{MOVED_SECOND}{TAIL}")),
        // Inner condition false after the first outer turn. Those false
        // exits must not skip outer Continue nor prematurely drop an invariant.
        (
            4,
            3,
            2,
            format!(
                "{FIRST}transfer\ndrop 1\nfallthrough\nretain\njump\ndrop 2\ntransfer\ndrop 3\nfallthrough\n{TAIL}"
            ),
        ),
    ] {
        let variant = body
            .replace("i < 4", &format!("i < {rounds}"))
            .replace("i == 3", &format!("i == {threshold}"))
            .replace("i < 5", &format!("i < {inner_bound}"));
        check_entries_with(&variant, &entry, &expected);
    }
}

#[test]
fn lp_x05_nested_break_does_not_hide_moved_root_diagnostic() {
    let text = source().replacen("sink(item) }", "sink(item); show(item) }", 1);
    let (body, main) = text.split_once("fun main(): Unit").unwrap();
    let moved = text.find("show(item)").unwrap() + "show(".len();
    let project = TestProject::create("lp-x05-moved-root");
    let single = project.join("mixed.ko");
    project.write("mixed.ko", &text);
    let manifest = project.manifest(&["src"]);
    project.write("src/app/Work.ko", &format!("package app\n{body}"));
    project.write(
        "src/app/Main.ko",
        &format!("package app\nfun main(): Unit{main}"),
    );
    for (is_project, input, expected_source, prefix) in [
        (false, single.as_path(), "mixed.ko", 0),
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
            assert!(
                !result.status.success() && !executable.exists(),
                "{result:?}"
            );
            let errors = String::from_utf8(result.stderr).unwrap();
            let records = errors
                .lines()
                .map(serde_json::from_str::<serde_json::Value>)
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            let first = records
                .iter()
                .find(|row| row["severity"] == "error")
                .expect("actual moved-root diagnostic");
            let primary = &first["primary"];
            assert!(
                first["code"] == "L0131"
                    && primary["source"]
                        .as_str()
                        .is_some_and(|source| std::path::Path::new(source).file_name()
                            == Some(OsStr::new(expected_source)))
                    && primary["byte_start"].as_u64() == Some((prefix + moved) as u64)
                    && primary["byte_end"].as_u64() == Some((prefix + moved + 4) as u64),
                "{errors}"
            );
            super::super::assert_no_build_temporaries(project.path());
        }
    }
}

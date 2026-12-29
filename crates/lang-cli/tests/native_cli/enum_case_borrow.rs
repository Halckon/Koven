//! SPEC-0320: direct payloadless enum Borrow without a when expression.
use super::{Command, OsStr, TestDirectory, fs, run};

#[path = "../support/enum_case_borrow.rs"]
mod support;
use support::{BuildRunCase, SOURCE, assert_successes, remaining_temporaries};

#[test]
fn single_direct_case_borrow_builds_and_runs() {
    let directory = TestDirectory::create();
    let source = directory.join("enum-borrow.ko");
    let executable = directory.join("enum-borrow");
    fs::write(&source, SOURCE.as_bytes()).expect("write original fixture bytes");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    let executed = run([OsStr::new("run"), source.as_os_str()]);
    let executable_exists = executable.is_file();
    let artifact = (built.status.success() && executable_exists).then(|| {
        Command::new(&executable)
            .output()
            .expect("ordinary built artifact starts")
    });
    assert_successes(&[BuildRunCase {
        context: "single",
        built,
        executed,
        artifact,
        executable_exists,
        source_unchanged: fs::read(&source).expect("read original source") == SOURCE.as_bytes(),
        remaining_temporaries: remaining_temporaries(&directory.0),
    }]);
}

#[test]
fn original_parenthesized_enum_payload_and_plain_control_run_both_entries() {
    let original = include_str!(
        "../../../lang-codegen/src/ssa/refine_tests/control_flow_tests/grouped_enum_payload.ko.in"
    );
    assert_eq!(original.len(), 144);
    for source in [
        original.to_owned(),
        original.replace("(x).b", "x.b"),
        original.replace("(x).b", "((x)).b"),
        original.replace("E.B(42)", "E.A"),
    ] {
        let expected: &[u8] = if source.contains("read(E.A)") {
            b"0\n"
        } else {
            b"42\n"
        };
        let directory = TestDirectory::create();
        let single = directory.join("single.ko");
        fs::write(&single, &source).unwrap();
        let actual = run([OsStr::new("run"), single.as_os_str()]);
        assert_eq!(actual.status.code(), Some(0), "{actual:?}");
        assert_eq!(actual.stdout, expected);
        assert!(actual.stderr.is_empty(), "{actual:?}");

        fs::create_dir_all(directory.join("src/app")).unwrap();
        fs::write(
            directory.join("src/app/Main.ko"),
            format!("package app\n{source}"),
        )
        .unwrap();
        let manifest = directory.join("project.toml");
        fs::write(&manifest, "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"grouped-enum\"\nsource-roots = [\"src\"]\n").unwrap();
        let project = run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]);
        assert_eq!(project.status.code(), Some(0), "{project:?}");
        assert_eq!(project.stdout, expected);
        assert!(project.stderr.is_empty(), "{project:?}");
    }
}

#[test]
fn grouped_enum_payload_does_not_make_unproven_receiver_a_case() {
    for source in [
        "enum class E { A, B(b: Int) }\nfun read(x:E): Int = (x).b\nfun main(): Unit {}\n",
        "enum class E { A, B(b: Int) }\nfun read(x:E,y:E): Int { if (x is E.B) return (y).b\nreturn 0 }\nfun main(): Unit {}\n",
    ] {
        let directory = TestDirectory::create();
        let source_file = directory.join("single.ko");
        fs::write(&source_file, source).unwrap();
        fs::create_dir_all(directory.join("src/app")).unwrap();
        fs::write(
            directory.join("src/app/Main.ko"),
            format!("package app\n{source}"),
        )
        .unwrap();
        let manifest = directory.join("project.toml");
        fs::write(&manifest, "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"grouped-enum-negative\"\nsource-roots = [\"src\"]\n").unwrap();
        for checked in [
            run([OsStr::new("check"), source_file.as_os_str()]),
            run([
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
        ] {
            assert_eq!(checked.status.code(), Some(1), "{checked:?}");
            assert!(checked.stdout.is_empty());
            let err = String::from_utf8(checked.stderr).unwrap();
            assert_eq!(err.matches("error[L0113]").count(), 1, "{err}");
            assert_eq!(err.matches("error[").count(), 1, "{err}");
        }
    }
}

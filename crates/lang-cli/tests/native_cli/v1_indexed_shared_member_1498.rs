//! Real original V1-1498 raw cases, helper control, and same-source bounds probe.
use super::*;
use std::{os::unix::process::ExitStatusExt, process::Stdio};
const READ_ONLY: &str = include_str!(
    "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/v1_indexed_method_1498/read-only.ko.in"
);
const READ_METHOD: &str = include_str!(
    "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/v1_indexed_method_1498/read-method.ko.in"
);
const READ_HELPER: &str = include_str!(
    "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/v1_indexed_method_1498/read-helper.ko.in"
);

#[test]
fn v1_1498_original_indexed_shared_member_and_helper_native() {
    for (raw, bytes) in [(READ_ONLY, 176), (READ_METHOD, 162), (READ_HELPER, 203)] {
        assert_eq!(raw.len(), bytes);
        check_both(raw, false);
    }
}

#[test]
fn v1_1498_indexed_shared_member_bounds_abort_before_call() {
    let raw = READ_ONLY.replace("peers[0].number()", "peers[1].number()");
    assert_ne!(raw, READ_ONLY);
    check_both(&raw, true);
}

fn check_both(raw: &str, bounds: bool) {
    let directory = TestDirectory::create();
    fs::create_dir_all(directory.join("src/app")).unwrap();
    let single = directory.join("single.ko");
    let project = directory.join("src/app/Main.ko");
    let manifest = directory.join("project.toml");
    fs::write(&single, raw).unwrap();
    fs::write(&project, format!("package app\n{raw}")).unwrap();
    fs::write(&manifest,"schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"probe\"\nsource-roots = [\"src\"]\n").unwrap();
    for label in ["single", "project"] {
        let exe = directory.join(label);
        let checked = if label == "single" {
            run([OsStr::new("check"), single.as_os_str()])
        } else {
            run([
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ])
        };
        assert_eq!(checked.status.code(), Some(0), "{label}: {checked:?}");
        let built = if label == "single" {
            run([
                OsStr::new("build"),
                single.as_os_str(),
                OsStr::new("-o"),
                exe.as_os_str(),
            ])
        } else {
            run([
                OsStr::new("build"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("app.main"),
                OsStr::new("-o"),
                exe.as_os_str(),
            ])
        };
        assert_eq!(built.status.code(), Some(0), "{label}: {built:?}");
        assert!(built.stdout.is_empty() && built.stderr.is_empty());
        assert!(exe.is_file() && exe.metadata().unwrap().len() > 0);
        let output = bounded_iteration_run::run_command(
            Command::new(&exe)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped()),
        );
        if bounds {
            assert_eq!(
                output.status.signal(),
                Some(libc::SIGABRT),
                "{label}: {output:?}"
            );
            assert!(output.stdout.is_empty(), "{label}: {output:?}");
            assert!(
                output
                    .stderr
                    .starts_with(b"abort: index 1 out of bounds for size 1\n"),
                "{label}: {output:?}"
            );
        } else {
            assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
            assert_eq!(output.stdout, b"7\n", "{label}: {output:?}");
            assert!(output.stderr.is_empty(), "{label}: {output:?}");
        }
    }
}

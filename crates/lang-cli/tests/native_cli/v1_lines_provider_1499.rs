//! Original V1-1499 native cases and separately labeled false/exhaustion inputs.
use super::*;
use std::process::Stdio;

const DIRECT: &str = include_str!(
    "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/v1_lines_1499/direct.ko.in"
);
const NAMED: &str = include_str!(
    "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/v1_lines_1499/alternative.ko.in"
);

#[test]
fn v1_1499_original_lines_provider_native_both_entries() {
    assert_eq!((DIRECT.len(), NAMED.len()), (418, 440));
    assert_native(DIRECT, b"ok\n");
    assert_native(NAMED, b"ok\n");
}
#[test]
fn v1_1499_lines_provider_false_and_exhaustion_native_companions() {
    // Original native runs only the early/true path. Preserve its exact
    // body and change only the input literal in these distinct controls.
    for raw in [DIRECT, NAMED] {
        assert_eq!(raw.matches("pick(\"ok\")").count(), 1);
        assert_native(&raw.replace("pick(\"ok\")", "pick(\":x\")"), b":x\n");
        assert_native(&raw.replace("pick(\"ok\")", "pick(\"\")"), b"\n");
    }
}
#[test]
fn v1_1499_lines_provider_renamed_helpers_native_both_entries() {
    assert_eq!(DIRECT.matches("initial(").count(), 2);
    assert_eq!(DIRECT.matches("value(").count(), 2);
    let renamed = DIRECT
        .replace("initial(", "makeEnv(")
        .replace("value(", "fetchValue(");
    assert_eq!(
        renamed
            .replace("makeEnv(", "initial(")
            .replace("fetchValue(", "value("),
        DIRECT
    );
    assert_native(&renamed, b"ok\n");
    assert_native(&renamed.replace("pick(\"ok\")", "pick(\":x\")"), b":x\n");
    assert_native(&renamed.replace("pick(\"ok\")", "pick(\"\")"), b"\n");
}
fn assert_native(raw: &str, stdout: &[u8]) {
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
        let out = bounded_iteration_run::run_command(
            Command::new(&exe)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped()),
        );
        assert_eq!(out.status.code(), Some(0), "{label}: {out:?}");
        assert_eq!(out.stdout, stdout, "{label}: {out:?}");
        assert!(out.stderr.is_empty(), "{label}: {out:?}");
    }
}

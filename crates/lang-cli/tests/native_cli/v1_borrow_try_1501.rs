//! The unchanged V1-1501 original direct and hoisted lexical borrow programs.
use super::{OsStr, TestDirectory, bounded_iteration_run, fs, run};

#[test]
fn v1_1501_original_branch_borrow_checks_builds_and_runs_both_entries() {
    for (raw, bytes, fnv) in [
        (
            include_str!(
                "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/v1_borrow_try_1501/direct.ko.in"
            ),
            472,
            [0x637a9ec9db6bc304, 0x43e4ce3347d6ddef],
        ),
        (
            include_str!(
                "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/v1_borrow_try_1501/alternative.ko.in"
            ),
            468,
            [0x4fb853cf2e3b6dbe, 0x95cedfe99b9881d1],
        ),
    ] {
        let directory = TestDirectory::create();
        fs::create_dir_all(directory.join("src/app")).unwrap();
        let single = directory.join("single.ko");
        let project = directory.join("src/app/Main.ko");
        let manifest = directory.join("project.toml");
        fs::write(&single, raw).unwrap();
        fs::write(&project, format!("package app\n{raw}")).unwrap();
        fs::write(&manifest, "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"seek\"\nsource-roots = [\"src\"]\n").unwrap();
        for (layout, (label, path)) in [("single", &single), ("project", &project)]
            .into_iter()
            .enumerate()
        {
            let text = fs::read_to_string(path).unwrap();
            assert_eq!(text.len(), bytes + 12 * layout);
            assert_eq!(
                text.as_bytes()
                    .iter()
                    .fold(0xcbf29ce484222325u64, |hash, byte| (hash
                        ^ u64::from(*byte))
                    .wrapping_mul(0x100000001b3)),
                fnv[layout]
            );
            let checked = if layout == 0 {
                run([OsStr::new("check"), single.as_os_str()])
            } else {
                run([
                    OsStr::new("check"),
                    OsStr::new("--project"),
                    manifest.as_os_str(),
                ])
            };
            assert_eq!(checked.status.code(), Some(0), "{label}: {checked:?}");
            let executable = directory.join(label);
            assert!(!executable.exists());
            let built = if layout == 0 {
                run([
                    OsStr::new("build"),
                    single.as_os_str(),
                    OsStr::new("-o"),
                    executable.as_os_str(),
                ])
            } else {
                run([
                    OsStr::new("build"),
                    OsStr::new("--project"),
                    manifest.as_os_str(),
                    OsStr::new("--entry"),
                    OsStr::new("app.main"),
                    OsStr::new("-o"),
                    executable.as_os_str(),
                ])
            };
            assert_eq!(built.status.code(), Some(0), "{label}: {built:?}");
            assert!(
                built.stdout.is_empty() && built.stderr.is_empty(),
                "{built:?}"
            );
            let launched = bounded_iteration_run::run(&executable);
            assert_eq!(launched.status.code(), Some(0), "{label}: {launched:?}");
            assert_eq!(launched.stdout, b"3\n0\n");
            assert!(launched.stderr.is_empty(), "{launched:?}");
        }
    }
}

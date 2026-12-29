//! Exact LevelDB original and the pre-existing helper control.
use super::{OsStr, TestDirectory, bounded_iteration_run, fs, run};
#[test]
fn v1_leveldb_this_map_original_and_helper_both_entries() {
    for (raw, bytes, fingerprints) in [
        (
            include_str!(
                "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/v1_leveldb_this_map/direct.ko.in"
            ),
            301,
            [0x36fb3c79517133f0u64, 0xa20ef177a1362ba1],
        ),
        (
            include_str!(
                "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/v1_leveldb_this_map/alternative.ko.in"
            ),
            315,
            [0x520838c1b57c41b4u64, 0xba31f4a8a04b5c3d],
        ),
    ] {
        let directory = TestDirectory::create();
        fs::create_dir_all(directory.join("src/app")).unwrap();
        let single = directory.join("single.ko");
        let project = directory.join("src/app/Main.ko");
        let manifest = directory.join("project.toml");
        fs::write(&single, raw).unwrap();
        fs::write(&project, format!("package app\n{raw}")).unwrap();
        fs::write(&manifest,"schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"leveldb\"\nsource-roots = [\"src\"]\n").unwrap();
        for (layout, (label, path)) in [("single", &single), ("project", &project)]
            .into_iter()
            .enumerate()
        {
            let text = fs::read(path).unwrap();
            assert_eq!(text.len(), bytes + 12 * layout);
            assert_eq!(
                text.iter()
                    .fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(*b))
                        .wrapping_mul(0x100000001b3)),
                fingerprints[layout]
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
            assert_eq!(checked.status.code(), Some(0), "{checked:?}");
            assert!(
                checked.stdout.is_empty() && checked.stderr.is_empty(),
                "{checked:?}"
            );
            let exe = directory.join(label);
            assert!(!exe.exists());
            let built = if layout == 0 {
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
            assert_eq!(built.status.code(), Some(0), "{built:?}");
            assert!(
                built.stdout.is_empty() && built.stderr.is_empty(),
                "{built:?}"
            );
            let launched = bounded_iteration_run::run(&exe);
            assert_eq!(launched.status.code(), Some(0), "{launched:?}");
            assert_eq!(launched.stdout, b"ok\n");
            assert!(launched.stderr.is_empty(), "{launched:?}");
        }
    }
}

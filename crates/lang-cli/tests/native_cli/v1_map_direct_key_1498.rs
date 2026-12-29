//! Original direct/bound Map key and later-use owner control on both public entries.
use super::{OsStr, TestDirectory, bounded_iteration_run, fs, run};
#[test]
fn v1_1498_independent_map_key_checks_builds_and_runs_both_entries() {
    for (raw, bytes, fnv, stdout) in [
        (
            include_str!(
                "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/v1_map_boundary/1498-map-without-loop.ko.in"
            ),
            229,
            [0x0cc1105f4551d9a1, 0x84ed1aecbfe620f4],
            b"3\n".as_slice(),
        ),
        (
            include_str!(
                "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/v1_map_boundary/1498-map-borrow.ko.in"
            ),
            250,
            [0x0b2c584d8bfbf8f2, 0x691eed9d11dad219],
            b"3\n".as_slice(),
        ),
        (
            include_str!(
                "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/v1_map_boundary/1498-map-key-later-use.ko.in"
            ),
            249,
            [0x9456d577841c373f, 0x387f9f38b9325bee],
            b"3\nh\n".as_slice(),
        ),
    ] {
        let directory = TestDirectory::create();
        fs::create_dir_all(directory.join("src/app")).unwrap();
        let single = directory.join("single.ko");
        let project = directory.join("src/app/Main.ko");
        let manifest = directory.join("project.toml");
        fs::write(&single, raw).unwrap();
        fs::write(&project, format!("package app\n{raw}")).unwrap();
        fs::write(&manifest,"schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"probe\"\nsource-roots = [\"src\"]\n").unwrap();
        for (layout, (label, path)) in [("single", &single), ("project", &project)]
            .into_iter()
            .enumerate()
        {
            let text = fs::read_to_string(path).unwrap();
            assert_eq!(text.len(), bytes + 12 * layout);
            assert_eq!(
                text.as_bytes()
                    .iter()
                    .fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(*b))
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
            assert_eq!(checked.status.code(), Some(0), "{checked:?}");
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
            assert_eq!(built.status.code(), Some(0), "{built:?}");
            assert!(built.stdout.is_empty() && built.stderr.is_empty());
            let launched = bounded_iteration_run::run(&executable);
            assert_eq!(launched.status.code(), Some(0), "{launched:?}");
            assert_eq!(launched.stdout, stdout);
            assert!(launched.stderr.is_empty());
        }
    }
}

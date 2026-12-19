//! A reused PID must not give a new run ownership of an old temporary directory.
use super::*;
use lang_cli_kernel::temp_dir_retry::TEMP_DIR_MAX_ATTEMPTS;

#[test]
fn single_run_retries_collisions_and_leaves_occupied_paths_untouched() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(&source, "fun main(): Unit { println(\"ran\") }\n").unwrap();

    for collisions in [1, TEMP_DIR_MAX_ATTEMPTS] {
        let temp = directory.join(&format!("tmp {collisions}"));
        fs::create_dir(&temp).unwrap();
        // exec preserves the shell's PID. Only this child sees our isolated TMPDIR.
        let result = Command::new("/bin/sh")
            .args([
                "-ec",
                r#"
prefix="$TMPDIR/koven-run-$$"
mkdir "$prefix-0"
printf original > "$prefix-0/program"
i=1
while [ "$i" -lt "$2" ]; do
    : > "$prefix-$i"
    i=$((i + 1))
done
exec "$0" run "$1"
"#,
            ])
            .arg(env!("CARGO_BIN_EXE_kovenc"))
            .arg(&source)
            .arg(collisions.to_string())
            .env("TMPDIR", &temp)
            .output()
            .unwrap();
        if collisions == 1 {
            assert!(result.status.success(), "{result:?}");
            assert_eq!(result.stdout, b"ran\n");
            assert!(result.stderr.is_empty(), "{result:?}");
        } else {
            assert_eq!(result.status.code(), Some(2), "{result:?}");
            assert!(result.stdout.is_empty(), "{result:?}");
            assert!(
                String::from_utf8_lossy(&result.stderr)
                    .contains("could not reserve a unique run temporary directory"),
                "{result:?}"
            );
        }

        // The linker may use TMPDIR too. Check only the paths reserved for kovenc run.
        let occupied = fs::read_dir(&temp)
            .unwrap()
            .map(|item| item.unwrap().path())
            .filter(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("koven-run-")
            })
            .collect::<Vec<_>>();
        assert_eq!(occupied.len(), collisions, "{occupied:?}");
        let stale = occupied.iter().find(|path| path.is_dir()).unwrap();
        assert_eq!(fs::read(stale.join("program")).unwrap(), b"original");
    }
}

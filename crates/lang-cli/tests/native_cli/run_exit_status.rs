//! `kovenc run` 的退出状态与输出流转发。
use super::{TestDirectory, run};
use std::{ffi::OsStr, fs, process::Command};

/// SPEC-0355: `kovenc run` forwards the program's exit status, reporting SIGABRT as
/// 128 + 6 like a POSIX shell, and passes the abort report through unchanged.
#[test]
fn run_forwards_abort_report_and_signal_status() {
    let directory = TestDirectory::create();
    let source = directory.join("abort.ko");
    let text = "fun main(): Unit {\n  println(\"before\")\n  error(\"stop here\")\n}\n";
    fs::write(&source, text).expect("source write");
    let executed = run([OsStr::new("run"), source.as_os_str()]);
    assert_eq!(executed.status.code(), Some(134), "{executed:?}");
    assert_eq!(executed.stdout, b"before\n");
    let column = text.lines().nth(2).unwrap().find("error").unwrap() + 1;
    assert_eq!(
        String::from_utf8_lossy(&executed.stderr),
        format!(
            "abort: stop here\n  at {}:3:{column}\n",
            source.to_str().unwrap()
        )
    );
}

#[cfg(unix)]
#[test]
fn run_preserves_child_status_and_surviving_stream_after_broken_pipe() {
    use std::{io::pipe, process::Stdio};

    fn broken_pipe() -> Stdio {
        let (reader, writer) = pipe().unwrap();
        drop(reader);
        Stdio::from(writer)
    }

    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"native-entry\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    let temp = directory.join("run-tmp");
    fs::create_dir(&temp).unwrap();

    for arguments in [
        &[source.as_os_str()][..],
        &[
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("main"),
        ],
    ] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_kovenc"));
        command.arg("run").args(arguments).env("TMPDIR", &temp);

        fs::write(
            &source,
            "fun main(): Unit {\n  println(\"before\")\n  error(\"stop here\")\n}\n",
        )
        .unwrap();
        let output = command.stderr(broken_pipe()).output().unwrap();
        assert_eq!(
            output.status.code(),
            Some(128 + libc::SIGABRT),
            "{output:?}"
        );
        assert_eq!(output.stdout, b"before\n", "{output:?}");

        let output = command
            .stdout(broken_pipe())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(128 + libc::SIGABRT),
            "{output:?}"
        );
        assert!(
            output.stderr.starts_with(b"abort: stop here\n"),
            "{output:?}"
        );

        fs::write(&source, "fun main(): Unit { println(\"done\") }\n").unwrap();
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");

        fs::write(&source, "fun main(): Unit { missing() }\n").unwrap();
        let output = command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let output = command.stderr(broken_pipe()).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");

        // 系统链接器也使用 TMPDIR。这里只检查 kovenc 拥有的运行目录。
        let run_directories = fs::read_dir(&temp)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| {
                let name = name.to_string_lossy();
                name.starts_with("koven-run-") || name.starts_with("koven-project-run-")
            })
            .collect::<Vec<_>>();
        assert!(run_directories.is_empty(), "{run_directories:?}");
    }
}

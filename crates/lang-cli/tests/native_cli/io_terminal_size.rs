//! SYS-TERM：`stdin/stdout/stderr.terminalSize()`（基于 `ioctl(TIOCGWINSZ)`）。
//! 覆盖：普通管道返回 `Ok(null)`、关闭的 fd 返回 `Other/BadHandle`、真实伪终端（PTY）返回设置后的行列数。
use std::{
    ffi::CStr,
    fs,
    os::{
        fd::{FromRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    process::{Command, Stdio},
};

use super::{TestDirectory, net_timeout::build_both_entries};

const PROGRAM: &str = r#"
import koven.io.IoError
import koven.io.IoErrorKind
import koven.io.IoErrorReason
import koven.io.TerminalSize
import koven.io.stdin
import koven.io.stdout
import koven.io.stderr

fun kindName(kind: IoErrorKind): String = when (kind) {
    IoErrorKind.InvalidInput -> "InvalidInput"
    IoErrorKind.NotFound -> "NotFound"
    IoErrorKind.PermissionDenied -> "PermissionDenied"
    IoErrorKind.InvalidEncoding -> "InvalidEncoding"
    IoErrorKind.LimitExceeded -> "LimitExceeded"
    IoErrorKind.Interrupted -> "Interrupted"
    IoErrorKind.Other -> "Other"
}

fun reasonName(reason: IoErrorReason): String = when (reason) {
    IoErrorReason.Unspecified -> "Unspecified"
    IoErrorReason.NotFound -> "NotFound"
    IoErrorReason.NotADirectory -> "NotADirectory"
    IoErrorReason.LinkLoop -> "LinkLoop"
    IoErrorReason.NameTooLong -> "NameTooLong"
    IoErrorReason.WouldBlock -> "WouldBlock"
    IoErrorReason.BadHandle -> "BadHandle"
    IoErrorReason.NotSeekable -> "NotSeekable"
    IoErrorReason.AlreadyExists -> "AlreadyExists"
    IoErrorReason.IsDirectory -> "IsDirectory"
    IoErrorReason.NoSpace -> "NoSpace"
    IoErrorReason.ReadOnlyFilesystem -> "ReadOnlyFilesystem"
    IoErrorReason.CrossDevice -> "CrossDevice"
    IoErrorReason.DirectoryNotEmpty -> "DirectoryNotEmpty"
    IoErrorReason.BrokenPipe -> "BrokenPipe"
}

fun sizeText(result: Result<TerminalSize?, IoError>): String = when (result) {
    is Ok -> {
        val value = result.success
        if (value == null) {
            "null"
        } else {
            value.rows.toString() + "x" + value.columns.toString()
        }
    }
    is Err -> result.error.operation + " " + kindName(result.error.kind) + " " + reasonName(result.error.reason)
}

fun main() {
    println(sizeText(stdin.terminalSize()))
}
"#;

fn open_pty(rows: u16, cols: u16) -> (OwnedFd, OwnedFd) {
    unsafe {
        let master = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
        assert!(master >= 0, "posix_openpt failed");
        let master = OwnedFd::from_raw_fd(master);
        assert_eq!(libc::grantpt(std::os::fd::AsRawFd::as_raw_fd(&master)), 0);
        assert_eq!(libc::unlockpt(std::os::fd::AsRawFd::as_raw_fd(&master)), 0);
        let name_ptr = libc::ptsname(std::os::fd::AsRawFd::as_raw_fd(&master));
        assert!(!name_ptr.is_null(), "ptsname failed");
        let name = CStr::from_ptr(name_ptr);
        let slave = libc::open(name.as_ptr(), libc::O_RDWR | libc::O_NOCTTY);
        assert!(slave >= 0, "open pty slave failed");
        let slave = OwnedFd::from_raw_fd(slave);
        let ws = libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        assert_eq!(
            libc::ioctl(
                std::os::fd::AsRawFd::as_raw_fd(&slave),
                libc::TIOCSWINSZ,
                &ws
            ),
            0,
            "TIOCSWINSZ failed"
        );
        (master, slave)
    }
}

#[test]
fn terminal_size_handles_pipe_closed_and_pty_in_both_entries() {
    let directory = TestDirectory::create();
    let entries = build_both_entries(&directory, PROGRAM);
    for (label, executable) in &entries {
        // 1. Pipe / null stdin -> Ok(null)
        let out = Command::new(executable)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{label}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "null
",
            "{label}"
        );

        // 2. Closed stdin -> Other BadHandle
        let mut cmd = Command::new(executable);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        unsafe {
            cmd.pre_exec(|| {
                libc::close(0);
                Ok(())
            });
        }
        let out = cmd.output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{label}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "stdin.terminalSize Other BadHandle
",
            "{label}"
        );

        // 3. PTY with 37x123 -> 37x123
        let (_master, slave) = open_pty(37, 123);
        let out = Command::new(executable)
            .stdin(Stdio::from(fs::File::from(slave)))
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{label}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "37x123
",
            "{label}"
        );
    }
}

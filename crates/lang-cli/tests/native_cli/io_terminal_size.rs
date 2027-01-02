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

const RAW_MODE_PROGRAM: &str = r#"
import koven.io.IoError
import koven.io.IoErrorKind
import koven.io.IoErrorReason
import koven.io.stdin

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

fun main() {
    val result = stdin.withRawMode({
        println("in_raw")
        val chunk = stdin.readBytes(1)
        when (chunk) {
            is Ok -> {
                val bytes = chunk.success
                if (bytes == null || bytes.size != 1) { -1 } else { bytes[0].toInt() }
            }
            is Err -> -2
        }
    })
    when (result) {
        is Ok -> println("done " + result.success.toString())
        is Err -> println(result.error.operation + " " + kindName(result.error.kind) + " " + reasonName(result.error.reason))
    }
}
"#;

fn get_termios(fd: std::os::fd::RawFd) -> libc::termios {
    let mut termios = std::mem::MaybeUninit::<libc::termios>::zeroed();
    let rc = unsafe { libc::tcgetattr(fd, termios.as_mut_ptr()) };
    assert_eq!(rc, 0, "tcgetattr failed");
    unsafe { termios.assume_init() }
}

#[test]
fn raw_mode_handles_non_tty_closed_and_pty_restore_in_both_entries() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::fd::AsRawFd;

    let directory = TestDirectory::create();
    let entries = build_both_entries(&directory, RAW_MODE_PROGRAM);
    for (label, executable) in &entries {
        // 1. /dev/null -> InvalidInput
        let out = Command::new(executable)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{label}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "stdin.withRawMode InvalidInput Unspecified\n",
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
            "stdin.withRawMode Other BadHandle\n",
            "{label}"
        );

        // 3. Real PTY: verify raw mode disables ECHO/ICANON, delivers single byte without newline,
        // and restores exact original termios flags on return.
        let (master, slave) = open_pty(24, 80);
        let before = get_termios(slave.as_raw_fd());
        let slave_dup = slave.try_clone().unwrap();
        let mut child = Command::new(executable)
            .stdin(Stdio::from(fs::File::from(slave_dup)))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line, "in_raw\n", "{label}");

        let during = get_termios(slave.as_raw_fd());
        assert_eq!(
            during.c_lflag & (libc::ECHO | libc::ICANON),
            0,
            "{label}: expected ECHO and ICANON cleared in raw mode"
        );

        let mut master_file = fs::File::from(master);
        master_file.write_all(b"x").unwrap();
        master_file.flush().unwrap();

        line.clear();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line, "done 120\n", "{label}");

        let status = child.wait().unwrap();
        assert_eq!(status.code(), Some(0), "{label}");

        let after = get_termios(slave.as_raw_fd());
        // Darwin sets the transient kernel state bit PENDIN (0x20000000) in c_lflag
        // when restoring termios on a PTY with pending input state.
        let lflag_mask = !libc::PENDIN;
        assert_eq!(
            after.c_lflag & lflag_mask,
            before.c_lflag & lflag_mask,
            "{label}: c_lflag not restored"
        );
        assert_eq!(
            after.c_iflag, before.c_iflag,
            "{label}: c_iflag not restored"
        );
        assert_eq!(
            after.c_oflag, before.c_oflag,
            "{label}: c_oflag not restored"
        );
        assert_eq!(
            after.c_cflag, before.c_cflag,
            "{label}: c_cflag not restored"
        );
    }
}

#[test]
fn raw_mode_primitives_are_private_to_the_standard_library() {
    use super::run;
    use std::ffi::OsStr;

    let directory = TestDirectory::create();
    for (name, call) in [
        ("private_raw_enter.ko", "streamRawEnter(0)"),
        ("private_raw_restore.ko", "streamRawRestore(0, 0L)"),
    ] {
        let source = directory.join(name);
        fs::write(
            &source,
            format!("import koven.io.stdin\nfun main(): Unit {{ val r = {call} }}\n"),
        )
        .unwrap();
        let checked = run([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&checked.stderr);
        assert_eq!(checked.status.code(), Some(1), "{name}: {checked:?}");
        assert!(stderr.contains("error[L0164]"), "{name}: {stderr}");
    }
}

const RAW_MODE_EXIT_PROGRAM: &str = r#"
import koven.io.stdin
import koven.io.stdout
import koven.system.exitProcess
import koven.system.getenv

fun leave(): Int {
    val mode = getenv("KOVEN_RAW_LEAVE")
    when (mode) {
        is Ok -> {
            val leaving = mode.success ?: "exit"
            if (leaving == "abort") { error("left raw mode by abort") }
        }
        is Err -> error("getenv failed")
    }
    exitProcess(3)
}

fun main(): Unit {
    val left = stdin.withRawMode({ leave() })
    println("unreachable")
}
"#;

#[test]
fn raw_mode_is_restored_when_the_block_exits_or_aborts_in_both_entries() {
    use std::os::fd::AsRawFd;

    let directory = TestDirectory::create();
    let entries = build_both_entries(&directory, RAW_MODE_EXIT_PROGRAM);
    for (label, executable) in &entries {
        for (leave, code) in [("exit", Some(3)), ("abort", None)] {
            let (_master, slave) = open_pty(24, 80);
            let before = get_termios(slave.as_raw_fd());
            let out = Command::new(executable)
                .env("KOVEN_RAW_LEAVE", leave)
                .stdin(Stdio::from(fs::File::from(slave.try_clone().unwrap())))
                .output()
                .unwrap();
            assert!(out.stdout.is_empty(), "{label} {leave}: {out:?}");
            if let Some(code) = code {
                assert_eq!(out.status.code(), Some(code), "{label} {leave}: {out:?}");
            } else {
                use std::os::unix::process::ExitStatusExt;
                assert_eq!(out.status.signal(), Some(libc::SIGABRT), "{label}: {out:?}");
                let stderr = String::from_utf8_lossy(&out.stderr);
                assert!(
                    stderr.starts_with("abort: left raw mode by abort\n"),
                    "{label}: {stderr}"
                );
            }
            let after = get_termios(slave.as_raw_fd());
            let lflag_mask = !libc::PENDIN;
            assert_eq!(
                after.c_lflag & lflag_mask,
                before.c_lflag & lflag_mask,
                "{label} {leave}: c_lflag left in raw mode"
            );
            assert_eq!(after.c_iflag, before.c_iflag, "{label} {leave}: c_iflag");
            assert_eq!(after.c_oflag, before.c_oflag, "{label} {leave}: c_oflag");
        }
    }
}

const RAW_MODE_THREAD_PROGRAM: &str = r#"
import koven.io.stdin
import koven.system.exitProcess
import koven.system.getenv
import koven.concurrent.thread

fun inner(): Int {
    val mode = getenv("KOVEN_RAW_THREAD")
    when (mode) {
        is Ok -> {
            val chosen = mode.success ?: "nested"
            if (chosen == "exit") { exitProcess(5) }
        }
        is Err -> error("getenv failed")
    }
    val nested = stdin.withRawMode({ 2 })
    when (nested) {
        is Ok -> return nested.success
        is Err -> return -1
    }
}

fun main(): Unit {
    val outer = stdin.withRawMode({ thread(move { inner() }).join() })
    when (outer) {
        is Ok -> exitProcess(outer.success)
        is Err -> exitProcess(9)
    }
}
"#;

/// 其他线程在原始模式作用域内进入同一终端的作用域，或直接结束进程：最后一个作用域结束或进程结束时
/// 都写回进入前的设置。
#[test]
fn raw_mode_scopes_across_threads_restore_once_in_both_entries() {
    use std::os::fd::AsRawFd;

    let directory = TestDirectory::create();
    let entries = build_both_entries(&directory, RAW_MODE_THREAD_PROGRAM);
    for (label, executable) in &entries {
        for (mode, code) in [("nested", 2), ("exit", 5)] {
            let (_master, slave) = open_pty(24, 80);
            let before = get_termios(slave.as_raw_fd());
            let out = Command::new(executable)
                .env("KOVEN_RAW_THREAD", mode)
                .stdin(Stdio::from(fs::File::from(slave.try_clone().unwrap())))
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(code), "{label} {mode}: {out:?}");
            let after = get_termios(slave.as_raw_fd());
            let lflag_mask = !libc::PENDIN;
            assert_eq!(
                after.c_lflag & lflag_mask,
                before.c_lflag & lflag_mask,
                "{label} {mode}: c_lflag"
            );
            assert_eq!(after.c_iflag, before.c_iflag, "{label} {mode}: c_iflag");
            assert_eq!(after.c_oflag, before.c_oflag, "{label} {mode}: c_oflag");
        }
    }
}

const RAW_MODE_TOGGLE_EXIT_PROGRAM: &str = r#"
import koven.io.stdin
import koven.system.exitProcess
import koven.concurrent.thread
import koven.time.sleep
import koven.time.milliseconds

fun toggle(): Int {
    var rounds = 0
    while (true) {
        val scope = stdin.withRawMode({ rounds })
        when (scope) {
            is Ok -> rounds = rounds + 1
            is Err -> return -1
        }
    }
    return rounds
}

fun main(): Unit {
    val toggler = thread(move { toggle() })
    sleep(20.milliseconds)
    exitProcess(7)
}
"#;

/// 另一线程不停进入与退出原始模式时主线程结束进程：紧急写回取同一把锁后不再释放，所以进程结束前
/// 对终端的最后一次变更是写回，不论结束落在对方切换的哪个阶段。重复多次以覆盖不同交错。
#[test]
fn exiting_while_another_thread_switches_raw_mode_leaves_the_terminal_restored_in_both_entries() {
    use std::os::fd::AsRawFd;

    let directory = TestDirectory::create();
    let entries = build_both_entries(&directory, RAW_MODE_TOGGLE_EXIT_PROGRAM);
    for (label, executable) in &entries {
        for round in 0..25 {
            let (_master, slave) = open_pty(24, 80);
            let before = get_termios(slave.as_raw_fd());
            let out = Command::new(executable)
                .stdin(Stdio::from(fs::File::from(slave.try_clone().unwrap())))
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(7), "{label} round {round}: {out:?}");
            let after = get_termios(slave.as_raw_fd());
            let lflag_mask = !libc::PENDIN;
            assert_eq!(
                after.c_lflag & lflag_mask,
                before.c_lflag & lflag_mask,
                "{label} round {round}: c_lflag left raw"
            );
            assert_eq!(
                after.c_iflag, before.c_iflag,
                "{label} round {round}: c_iflag"
            );
            assert_eq!(
                after.c_oflag, before.c_oflag,
                "{label} round {round}: c_oflag"
            );
        }
    }
}

const RAW_MODE_DOUBLE_ABORT_PROGRAM: &str = r#"
import koven.io.stdin
import koven.concurrent.thread
import koven.time.sleep
import koven.time.milliseconds

fun fail(label: String): Int {
    sleep(5.milliseconds)
    error("abort from " + label)
}

fun toggle(): Int {
    var rounds = 0
    while (true) {
        val scope = stdin.withRawMode({ rounds })
        when (scope) {
            is Ok -> rounds = rounds + 1
            is Err -> return rounds
        }
    }
    return rounds
}

fun both(): Int {
    val toggler = thread(move { toggle() })
    val first = thread(move { fail("first") })
    val second = thread(move { fail("second") })
    return first.join() + second.join() + toggler.join()
}

fun main(): Unit {
    val outcome = stdin.withRawMode({ both() })
    println("unreachable")
}
"#;

/// 两个线程在原始模式作用域内同时 abort，另一线程还在不停切换原始模式：报告按轮次排队，进程
/// 以 SIGABRT 结束（不卡在终端锁上），终端已写回。重复多次以覆盖不同交错。
#[test]
fn two_threads_aborting_in_raw_mode_terminate_and_restore_in_both_entries() {
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::os::unix::process::ExitStatusExt;
    use std::time::{Duration, Instant};

    let directory = TestDirectory::create();
    let entries = build_both_entries(&directory, RAW_MODE_DOUBLE_ABORT_PROGRAM);
    for (label, executable) in &entries {
        for round in 0..15 {
            let (_master, slave) = open_pty(24, 80);
            let before = get_termios(slave.as_raw_fd());
            let mut child = Command::new(executable)
                .stdin(Stdio::from(fs::File::from(slave.try_clone().unwrap())))
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let start = Instant::now();
            let status = loop {
                if let Some(status) = child.try_wait().unwrap() {
                    break status;
                }
                if start.elapsed() > Duration::from_secs(20) {
                    child.kill().unwrap();
                    let _ = child.wait();
                    panic!("{label} round {round}: process did not terminate");
                }
                std::thread::sleep(Duration::from_millis(10));
            };
            let mut stderr = String::new();
            child
                .stderr
                .take()
                .unwrap()
                .read_to_string(&mut stderr)
                .unwrap();
            assert_eq!(
                status.signal(),
                Some(libc::SIGABRT),
                "{label} round {round}: {stderr}"
            );
            assert!(
                stderr.contains("abort: abort from "),
                "{label} round {round}: {stderr}"
            );
            let after = get_termios(slave.as_raw_fd());
            let lflag_mask = !libc::PENDIN;
            assert_eq!(
                after.c_lflag & lflag_mask,
                before.c_lflag & lflag_mask,
                "{label} round {round}: c_lflag left raw"
            );
            assert_eq!(
                after.c_iflag, before.c_iflag,
                "{label} round {round}: c_iflag"
            );
            assert_eq!(
                after.c_oflag, before.c_oflag,
                "{label} round {round}: c_oflag"
            );
        }
    }
}

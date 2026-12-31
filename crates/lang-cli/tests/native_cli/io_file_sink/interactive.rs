//! SPEC-1593：需要外部观察者的 `FileSink` 场景。程序在两步之间打印一行并读 stdin 等待，
//! 测试端在此间检查或改动文件、FIFO，再写入一行让程序继续。所有等待都有外部超时。
use std::{
    ffi::CString,
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::ffi::OsStrExt,
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

use super::{for_both_entries, text};

const TIMEOUT: Duration = Duration::from_secs(30);

pub(super) fn make_fifo(path: &Path, mode: libc::mode_t) {
    let name = CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: `name` is a valid NUL-terminated path for the duration of the call.
    let status = unsafe { libc::mkfifo(name.as_ptr(), mode) };
    assert_eq!(
        status,
        0,
        "mkfifo {path:?}: {}",
        std::io::Error::last_os_error()
    );
    // mkfifo 受 umask 约束；显式设回期望权限。
    use std::os::unix::fs::PermissionsExt;
    // macOS 的 `mode_t` 是 u16，Linux 上是 u32。
    #[allow(clippy::unnecessary_cast)]
    fs::set_permissions(path, fs::Permissions::from_mode(mode as u32)).unwrap();
}

/// 运行中的程序：逐行读 stdout，按需写 stdin 放行 `pause()`。
struct Session {
    child: Child,
    stdin: ChildStdin,
    lines: mpsc::Receiver<String>,
    seen: String,
}

impl Session {
    fn start(executable: &Path) -> Self {
        let mut child = Command::new(executable)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("program must start");
        let stdin = child.stdin.take().unwrap();
        let stdout: ChildStdout = child.stdout.take().unwrap();
        let (sender, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            stdin,
            lines,
            seen: String::new(),
        }
    }

    /// 等程序打印 `expected` 这一行（超时即失败并杀掉子进程）。
    fn expect(&mut self, expected: &str) {
        match self.lines.recv_timeout(TIMEOUT) {
            Ok(line) => {
                assert_eq!(line, expected, "after {:?}", self.seen);
                self.seen.push_str(&line);
                self.seen.push('\n');
            }
            Err(error) => {
                let _ = self.child.kill();
                panic!("waiting for {expected:?} after {:?}: {error}", self.seen);
            }
        }
    }

    fn resume(&mut self) {
        self.stdin.write_all(b"go\n").unwrap();
        self.stdin.flush().unwrap();
    }

    /// 读完剩余输出并等待退出；返回的 stdout 含已逐行确认的部分。
    fn finish(mut self) -> Output {
        let deadline = std::time::Instant::now() + TIMEOUT;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                let mut stdout = self.seen.clone();
                while let Ok(line) = self.lines.recv_timeout(Duration::from_millis(200)) {
                    stdout.push_str(&line);
                    stdout.push('\n');
                }
                let mut stderr = Vec::new();
                self.child
                    .stderr
                    .take()
                    .unwrap()
                    .read_to_end(&mut stderr)
                    .unwrap();
                return Output {
                    status,
                    stdout: stdout.into_bytes(),
                    stderr,
                };
            }
            if std::time::Instant::now() > deadline {
                let _ = self.child.kill();
                panic!("program did not exit after {:?}", self.seen);
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

/// 打开成功后、首次写入前，截断模式已清空、追加模式保留旧内容。随后把两个原文件改名并在旧路径
/// 重建哨兵：旧 sink 的写入、flush 与关闭只影响改名后的文件，不碰新哨兵。
#[test]
fn sinks_open_immediately_and_stay_bound_to_the_opened_file_in_both_entries() {
    for_both_entries(
        r#"
fun step(trunc: String, app: String): Result<Unit, IoError> {
    val t = File.sink(trunc, false)?
    val a = File.sink(app, true)?
    println("opened")
    pause()
    t.write("new")?
    a.write("new")?
    t.flush()?
    a.flush()?
    t.close()?
    a.close()?
    return Ok(Unit)
}

fun main(): Unit {
    println(report(step(ROOT + "/t.txt", ROOT + "/a.txt")))
}
"#,
        |data| {
            fs::write(data.join("t.txt"), "old-t").unwrap();
            fs::write(data.join("a.txt"), "old-a").unwrap();
        },
        |label, executable, data| {
            let mut session = Session::start(executable);
            session.expect("opened");
            assert_eq!(text(data.join("t.txt")), "", "{label}: truncated at open");
            assert_eq!(text(data.join("a.txt")), "old-a", "{label}: append keeps");
            for name in ["t", "a"] {
                fs::rename(
                    data.join(format!("{name}.txt")),
                    data.join(format!("{name}.moved")),
                )
                .unwrap();
                fs::write(data.join(format!("{name}.txt")), "S").unwrap();
            }
            session.resume();
            session.finish()
        },
        "opened\nok\n",
        |label, data| {
            assert_eq!(text(data.join("t.moved")), "new", "{label}");
            assert_eq!(text(data.join("a.moved")), "old-anew", "{label}");
            assert_eq!(text(data.join("t.txt")), "S", "{label}");
            assert_eq!(text(data.join("a.txt")), "S", "{label}");
        },
    );
}

/// 唯一读者在 FIFO 上收到完整的 `a\nb\n`：一次打开，中间向 stdout 打印 `mid`，关闭后读者看到
/// EOF。截断与追加模式各跑一次；第二次打开会因没有读者而阻塞到超时。
#[test]
fn a_fifo_sink_opens_once_for_its_single_reader_in_both_entries() {
    for_both_entries(
        r#"
fun feed(path: String, append: Boolean): Result<Unit, IoError> {
    val s = File.sink(path, append)?
    s.write("a\n")?
    println("mid")
    s.write("b\n")?
    s.close()?
    return Ok(Unit)
}

fun main(): Unit {
    println(report(feed(ROOT + "/trunc.fifo", false)))
    println(report(feed(ROOT + "/append.fifo", true)))
}
"#,
        |data| {
            make_fifo(&data.join("trunc.fifo"), 0o644);
            make_fifo(&data.join("append.fifo"), 0o644);
        },
        |_, executable, data| {
            let readers: Vec<_> = ["trunc.fifo", "append.fifo"]
                .into_iter()
                .map(|name| {
                    let path = data.join(name);
                    thread::spawn(move || fs::read(path).unwrap())
                })
                .collect();
            let output = Session::start(executable).finish();
            for reader in readers {
                assert_eq!(reader.join().unwrap(), b"a\nb\n");
            }
            output
        },
        "mid\nok\nmid\nok\n",
        |_, _| {},
    );
}

/// 读者关闭后写入返回 Err（Other），进程不因 SIGPIPE 终止，后续语句照常执行。
#[test]
fn writing_to_a_closed_fifo_returns_an_error_in_both_entries() {
    for_both_entries(
        r#"
fun feed(path: String): Result<Unit, IoError> {
    val s = File.sink(path, false)?
    s.write("y")?
    println("wrote")
    pause()
    s.write("z")?
    s.close()?
    return Ok(Unit)
}

fun main(): Unit {
    println(report(feed(ROOT + "/pipe")))
    println("after")
}
"#,
        |data| make_fifo(&data.join("pipe"), 0o644),
        |_, executable, data| {
            let path = data.join("pipe");
            let reader = thread::spawn(move || {
                let mut file = fs::File::open(path).unwrap();
                let mut byte = [0u8; 1];
                file.read_exact(&mut byte).unwrap();
                byte
            });
            let mut session = Session::start(executable);
            session.expect("wrote");
            assert_eq!(&reader.join().unwrap(), b"y");
            session.resume();
            session.finish()
        },
        "wrote\nOther FileSink.write\nafter\n",
        |_, _| {},
    );
}

//! SPEC-1594：需要外部观察者的 `FileSource` 场景。程序在两步之间打印一行并读 stdin 等待，测试端在此间
//! 改名、重建或写 FIFO，再写入一行让程序继续。所有等待都有外部超时。
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

use super::{TestDirectory, build_both_entries, program};

const TIMEOUT: Duration = Duration::from_secs(30);

fn make_fifo(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: `name` is a valid NUL-terminated path for the duration of the call.
    let status = unsafe { libc::mkfifo(name.as_ptr(), 0o600) };
    assert_eq!(
        status,
        0,
        "mkfifo {path:?}: {}",
        std::io::Error::last_os_error()
    );
}

struct Session {
    child: Child,
    stdin: ChildStdin,
    lines: mpsc::Receiver<String>,
}

impl Session {
    fn start(executable: &Path) -> Self {
        let mut child = Command::new(executable)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("program must start");
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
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
        }
    }

    fn expect(&self, line: &str) {
        let got = self.lines.recv_timeout(TIMEOUT).expect("program line");
        assert_eq!(got, line);
    }

    fn resume(&mut self) {
        self.stdin.write_all(b"\n").unwrap();
        self.stdin.flush().unwrap();
    }

    fn finish(mut self) {
        let status = self.child.wait().unwrap();
        assert_eq!(status.code(), Some(0));
        assert!(self.lines.recv_timeout(TIMEOUT).is_err(), "no extra output");
    }
}

/// 打开后路径被改名、旧路径重建为另一份内容：读流仍读原打开的文件。
#[test]
fn a_file_source_keeps_reading_the_file_it_opened_after_a_rename() {
    let directory = TestDirectory::create();
    let data = directory.join("data");
    let body = r#"
fun follow(path: String): Result<Unit, IoError> {
    val source = File.source(path)?
    println("opened")
    val wait = stdin.readLine(64)
    println(chunkText(source.read(100)))
    println(chunkText(source.read(100)))
    source.close()?
    return Ok(Unit)
}

fun main(): Unit {
    val r = follow(ROOT + "/original.txt")
}
"#;
    for (label, executable) in build_both_entries(&directory, &program(&data, body)) {
        let _ = fs::remove_dir_all(&data);
        fs::create_dir(&data).unwrap();
        fs::write(data.join("original.txt"), "abc").unwrap();
        let mut session = Session::start(&executable);
        session.expect("opened");
        fs::rename(data.join("original.txt"), data.join("renamed.txt")).unwrap();
        fs::write(data.join("original.txt"), "XYZXYZ").unwrap();
        session.resume();
        session.expect("[97 98 99]");
        session.expect("eof");
        session.finish();
        assert_eq!(
            fs::read(data.join("original.txt")).unwrap(),
            b"XYZXYZ",
            "{label}"
        );
    }
}

/// FIFO 读端阻塞到写者出现；写者分两次写入时读流按到达交付短读（不凑满 maxBytes），写端关闭后为 EOF。
#[test]
fn a_fifo_source_delivers_short_reads_until_the_writer_closes() {
    let directory = TestDirectory::create();
    let data = directory.join("data");
    let body = r#"
fun drain(path: String): Result<Unit, IoError> {
    val source = File.source(path)?
    while (true) {
        val maybe = source.read(100)?
        val chunk = maybe ?: break
        println(render(chunk))
    }
    println("eof")
    source.close()?
    return Ok(Unit)
}

fun main(): Unit {
    val r = drain(ROOT + "/pipe")
}
"#;
    for (_label, executable) in build_both_entries(&directory, &program(&data, body)) {
        let _ = fs::remove_dir_all(&data);
        fs::create_dir(&data).unwrap();
        make_fifo(&data.join("pipe"));
        let session = Session::start(&executable);
        let mut writer = fs::OpenOptions::new()
            .write(true)
            .open(data.join("pipe"))
            .unwrap();
        writer.write_all(b"ab").unwrap();
        session.expect("[97 98]");
        writer.write_all(b"cd").unwrap();
        session.expect("[99 100]");
        drop(writer);
        session.expect("eof");
        session.finish();
    }
}

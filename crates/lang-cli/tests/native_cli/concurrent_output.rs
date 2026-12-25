//! SPEC-1337：并发 `println` 的整行写出与多线程 abort 的完整报告。
//!
//! 并发 abort 的用例不靠睡眠凑时机：测试先把子进程的 stderr 管道写满，任何报告都无法前进；等到子进程的
//! 全部线程都进入等待状态，才开始读取管道。此时每个线程都已进入报告路径，因此结果与调度无关。
use std::{
    io::{PipeReader, Read, Write, pipe},
    os::{fd::AsRawFd, unix::process::ExitStatusExt},
    path::{Path, PathBuf},
    process::{Child, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use super::*;

/// 只用来在失败时终止等待；正常路径由线程状态或进程结束推进。
const DEADLINE: Duration = Duration::from_secs(60);
const SIGABRT: i32 = libc::SIGABRT;

fn build_program(directory: &TestDirectory, name: &str, text: &str) -> PathBuf {
    let source = directory.join(&format!("{name}.ko"));
    let executable = directory.join(name);
    fs::write(&source, text).unwrap();
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    executable
}

/// 把管道写满并交还读端、写端与填充字节数；写端恢复为阻塞模式。
fn full_pipe() -> (PipeReader, std::io::PipeWriter, usize) {
    let (reader, mut writer) = pipe().unwrap();
    let descriptor = writer.as_raw_fd();
    // SAFETY: `descriptor` 是 `writer` 持有的有效描述符，F_GETFL/F_SETFL 只读写其状态标志。
    let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFL) };
    assert!(flags >= 0);
    let set = |value: libc::c_int| {
        // SAFETY: 同上。
        assert_eq!(unsafe { libc::fcntl(descriptor, libc::F_SETFL, value) }, 0);
    };
    set(flags | libc::O_NONBLOCK);
    let mut filled = 0;
    for chunk in [&[b'.'; 4096][..], &[b'.'; 1][..]] {
        while let Ok(count) = writer.write(chunk) {
            filled += count;
        }
    }
    set(flags);
    (reader, writer, filled)
}

/// 子进程恰有 `expected` 个线程且全部处于等待状态。可运行或刚创建的线程不算等待，所以此时没有线程
/// 还在走向 abort。
#[cfg(target_os = "linux")]
fn all_threads_wait(pid: u32, expected: usize) -> bool {
    let Ok(tasks) = fs::read_dir(format!("/proc/{pid}/task")) else {
        return false;
    };
    let states: Vec<bool> = tasks
        .filter_map(Result::ok)
        .map(|task| {
            // `pid (comm) state ...`；comm 可能含空格，取最后一个右括号之后。
            fs::read_to_string(task.path().join("stat")).is_ok_and(|stat| {
                stat.rsplit_once(") ")
                    .is_some_and(|(_, rest)| rest.starts_with('S'))
            })
        })
        .collect();
    states.len() == expected && states.into_iter().all(|waiting| waiting)
}

#[cfg(target_os = "macos")]
fn all_threads_wait(pid: u32, expected: usize) -> bool {
    // <sys/proc_info.h>；libc crate 没有导出这个 flavor。
    const PROC_PIDLISTTHREADS: libc::c_int = 6;
    let pid = libc::c_int::try_from(pid).unwrap();
    let mut handles = vec![0_u64; expected + 8];
    let bytes = libc::c_int::try_from(size_of_val(handles.as_slice())).unwrap();
    // SAFETY: 缓冲区可写且长度为 `bytes`。
    let written = unsafe {
        libc::proc_pidinfo(
            pid,
            PROC_PIDLISTTHREADS,
            0,
            handles.as_mut_ptr().cast(),
            bytes,
        )
    };
    let count = usize::try_from(written).unwrap_or(0) / size_of::<u64>();
    count == expected
        && handles[..count].iter().all(|&handle| {
            // SAFETY: 全零是 proc_threadinfo 的有效值；缓冲区长度与类型一致。
            unsafe {
                let mut info: libc::proc_threadinfo = std::mem::zeroed();
                let size = libc::c_int::try_from(size_of_val(&info)).unwrap();
                libc::proc_pidinfo(
                    pid,
                    libc::PROC_PIDTHREADINFO,
                    handle,
                    (&raw mut info).cast(),
                    size,
                ) == size
                    && info.pth_run_state == libc::TH_STATE_WAITING
            }
        })
}

fn bounded_wait(child: &mut Child) -> ExitStatus {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if start.elapsed() >= DEADLINE {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("child did not terminate within {DEADLINE:?}");
        }
        thread::sleep(Duration::from_millis(1));
    }
}

/// 阻住 stderr，等 `workers` 个 worker 与 main 全部停下，再放行；返回终止状态与报告文本。
fn abort_together(executable: &Path, stdout: Stdio, workers: usize) -> (ExitStatus, String) {
    let (mut reader, writer, filled) = full_pipe();
    let mut child = Command::new(executable)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(writer)
        .spawn()
        .unwrap();
    let start = Instant::now();
    // 单次采样可能撞上线程短暂等锁或缺页；连续多次都在等待才算全部停在报告路径上。
    let mut settled = 0;
    while settled < 5 {
        settled = if all_threads_wait(child.id(), workers + 1) {
            settled + 1
        } else {
            0
        };
        if start.elapsed() >= DEADLINE {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("workers never blocked on their reports");
        }
        thread::sleep(Duration::from_millis(1));
    }
    let drained = thread::spawn(move || {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).unwrap();
        bytes
    });
    let status = bounded_wait(&mut child);
    let bytes = drained.join().unwrap();
    assert!(bytes[..filled].iter().all(|&byte| byte == b'.'));
    (status, String::from_utf8(bytes[filled..].to_vec()).unwrap())
}

/// 把输出切成两行一份的报告并排序；任何残缺或交错都会得到不在期望中的条目。
fn sorted_reports(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut reports: Vec<String> = lines.chunks(2).map(<[&str]>::concat).collect();
    reports.sort();
    reports
}

fn line_and_column(text: &str, needle: &str) -> (usize, usize) {
    let at = text.find(needle).unwrap();
    let line_start = text[..at].rfind('\n').map_or(0, |index| index + 1);
    (
        text[..at].matches('\n').count() + 1,
        text[line_start..at].chars().count() + 1,
    )
}

const ABORT_PROGRAM: &str = r#"import koven.concurrent.*

fun repeated(id: Int): String {
    var text = "<${id}>"
    var round = 0
    while (round < 14) {
        text = "${text}${text}"
        round = round + 1
    }
    return text
}

fun failWithMessage(id: Int): Unit {
    error(repeated(id))
}

fun failWithIndex(index: Int): Int {
    val items = listOf(1, 2, 3)
    return items[index]
}

fun failWithOverflow(value: Int): Int = value + 1

fun failWithNull(value: Int?): Int = value!!

fun main(): Unit {
    val a = thread(move { failWithMessage(1) })
    val b = thread(move { failWithMessage(2) })
    val c = thread(move { failWithMessage(3) })
    val d = thread(move { failWithIndex(17) })
    val e = thread(move { failWithIndex(-4) })
    val f = thread(move { failWithOverflow(2147483647) })
    val g = thread(move { failWithNull(null) })
    val h = thread(move { failWithMessage(4) })
}
"#;

/// 八个线程同时 abort：长短报告、固定文本与索引文本混合，每份恰好一次且完整，进程以 SIGABRT 终止。
#[test]
fn simultaneous_aborts_each_report_exactly_once() {
    let directory = TestDirectory::create();
    let executable = build_program(&directory, "aborts", ABORT_PROGRAM);
    let source = directory.join("aborts.ko");
    let report = |message: &str, needle: &str| {
        let (line, column) = line_and_column(ABORT_PROGRAM, needle);
        format!(
            "abort: {message}\n  at {}:{line}:{column}\n",
            source.to_str().unwrap()
        )
    };
    let mut expected: Vec<String> = (1..=4)
        .map(|id| report(&format!("<{id}>").repeat(1 << 14), "error(repeated"))
        .collect();
    for index in ["17", "-4"] {
        expected.push(report(
            &format!("index {index} out of bounds for size 3"),
            "items[index]",
        ));
    }
    expected.push(report("integer overflow in +", "value + 1"));
    expected.push(report("null assertion failed", "value!!"));
    expected.sort();
    for round in 0..5 {
        let (status, text) = abort_together(&executable, Stdio::null(), 8);
        assert_eq!(status.signal(), Some(SIGABRT), "round {round}: {status:?}");
        let reports = sorted_reports(&text);
        let summary: Vec<String> = reports
            .iter()
            .map(|report| report.chars().take(60).collect())
            .collect();
        assert!(reports == expected, "round {round}: {summary:#?}");
    }
}

/// stdout 写失败触发的 abort 走同一条路径：每个线程的 `println` 都失败，每份报告都完整。
#[test]
fn simultaneous_stdout_failures_each_report_exactly_once() {
    let text = r#"import koven.concurrent.*

fun main(): Unit {
    val a = thread(move { println("a") })
    val b = thread(move { println("b".clone()) })
    val c = thread(move { println("${3}") })
    val d = thread(move { println("d") })
}
"#;
    let directory = TestDirectory::create();
    let executable = build_program(&directory, "stdout", text);
    let source = directory.join("stdout.ko");
    let read_only = directory.join("read-only");
    fs::write(&read_only, b"").unwrap();
    let mut expected: Vec<String> = ["\"a\"", "\"b\"", "\"${3}\"", "\"d\""]
        .iter()
        .map(|argument| {
            let (line, column) = line_and_column(text, &format!("println({argument}"));
            format!(
                "abort: stdout write failed\n  at {}:{line}:{column}\n",
                source.to_str().unwrap()
            )
        })
        .collect();
    expected.sort();
    let stdout = Stdio::from(fs::File::open(&read_only).unwrap());
    let (status, text) = abort_together(&executable, stdout, 4);
    assert_eq!(status.signal(), Some(SIGABRT), "{status:?}");
    assert_eq!(sorted_reports(&text), expected);
}

/// stderr 关闭，或读端已关且 SIGPIPE 被忽略：报告写不出去，进程仍须以 SIGABRT 结束而不是挂起。
#[test]
fn simultaneous_aborts_terminate_without_a_usable_stderr() {
    let directory = TestDirectory::create();
    let executable = build_program(&directory, "aborts", ABORT_PROGRAM);
    let (reader, writer) = pipe().unwrap();
    drop(reader);
    for (script, stderr) in [
        ("exec \"$0\" 2>&-", Stdio::null()),
        ("trap '' PIPE; exec \"$0\"", Stdio::from(writer)),
    ] {
        let mut child = Command::new("/bin/sh")
            .args(["-c", script])
            .arg(&executable)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(stderr)
            .spawn()
            .unwrap();
        let status = bounded_wait(&mut child);
        assert_eq!(status.signal(), Some(SIGABRT), "{script}: {status:?}");
    }
}

/// 四个线程各打印多行（动态字符串、字面量、空串）；读到的每一行都必须是某个线程打印的完整一行，
/// 同一线程的动态行保持自身顺序。
#[test]
fn concurrent_println_never_splits_a_line() {
    const LINES: usize = 2000;
    let directory = TestDirectory::create();
    let executable = build_program(
        &directory,
        "lines",
        r#"import koven.concurrent.*

fun work(id: Int): Unit {
    var line = 0
    while (line < 2000) {
        println("worker ${id} line ${line} end")
        println("literal")
        println("")
        line = line + 1
    }
}

fun main(): Unit {
    val a = thread(move { work(0) })
    val b = thread(move { work(1) })
    val c = thread(move { work(2) })
    val d = thread(move { work(3) })
}
"#,
    );
    let output = Command::new(&executable).output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{:?}", output.status);
    assert!(output.stderr.is_empty(), "{:?}", output.stderr);
    let text = String::from_utf8(output.stdout).unwrap();
    let mut next = [0_usize; 4];
    let (mut literal, mut empty) = (0, 0);
    for line in text.lines() {
        match line {
            "literal" => literal += 1,
            "" => empty += 1,
            _ => {
                let worker = (0..4)
                    .find(|&id| line == format!("worker {id} line {} end", next[id]))
                    .unwrap_or_else(|| panic!("broken line {line:?}, expected next {next:?}"));
                next[worker] += 1;
            }
        }
    }
    assert_eq!((next, literal, empty), ([LINES; 4], 4 * LINES, 4 * LINES));
}

/// 单线程输出字节不变：空串、U+0000、非 ASCII 与超过管道容量的正文。
#[test]
fn println_bytes_are_unchanged_for_empty_nul_and_large_text() {
    let directory = TestDirectory::create();
    let executable = build_program(
        &directory,
        "bytes",
        r#"fun main(): Unit {
    var large = "0123456789abcdef"
    var round = 0
    while (round < 16) {
        large = "${large}${large}"
        round = round + 1
    }
    println("")
    println("".clone())
    println("北\0é")
    println("a\0".clone())
    println(large)
    println("tail")
}
"#,
    );
    let output = Command::new(&executable).output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{:?}", output.status);
    let expected = format!(
        "\n\n北\0é\na\0\n{}\ntail\n",
        "0123456789abcdef".repeat(1 << 16)
    );
    assert!(
        output.stdout == expected.as_bytes(),
        "{} bytes, expected {}",
        output.stdout.len(),
        expected.len()
    );
}

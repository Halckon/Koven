//! STD-B2：`FileSource.readAt(offset, maxBytes)`、`FileSink.sync()` 与 `IoErrorReason.NotSeekable`（Guide 13）。
use std::{
    ffi::{CString, OsStr},
    fs,
    io::Write,
    os::unix::ffi::OsStrExt,
    path::Path,
    process::{Command, Output, Stdio},
    thread,
};

use super::{TestDirectory, net_timeout::build_both_entries, run};

const PRELUDE: &str = r#"
import koven.io.File
import koven.io.FileSink
import koven.io.FileSource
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

fun describe(err: IoError): String = err.operation + " " + kindName(err.kind) + " " + reasonName(err.reason)

fun unitText(result: Result<Unit, IoError>): String = when (result) {
    is Ok -> "ok"
    is Err -> describe(result.error)
}

fun render(bytes: Array<UByte>): String {
    var out = "["
    var index = 0
    while (index < bytes.size) {
        if (index > 0) { out = out + " " }
        out = out + "${bytes[index].toInt()}"
        index = index + 1
    }
    return out + "]"
}

fun optionalChunk(chunk: Array<UByte>?): String {
    if (chunk == null) { return "eof" }
    return render(chunk)
}

fun chunkText(result: Result<Array<UByte>?, IoError>): String = when (result) {
    is Ok -> optionalChunk(result.success)
    is Err -> describe(result.error)
}
"#;

fn program(root: &Path, body: &str) -> String {
    let root = root.to_str().expect("UTF-8 test directory");
    format!("{PRELUDE}\nconst val ROOT: String = \"{root}\"\n{body}")
}

fn for_both_entries(
    body: &str,
    prepare: impl Fn(&Path),
    launch: impl Fn(&Path, &Path) -> Output,
    expected_stdout: &str,
    expected_stderr: &str,
) {
    let directory = TestDirectory::create();
    let data = directory.join("data");
    let entries = build_both_entries(&directory, &program(&data, body));
    for (label, executable) in entries {
        if data.exists() {
            fs::remove_dir_all(&data).unwrap();
        }
        fs::create_dir(&data).unwrap();
        prepare(&data);
        let output = launch(&executable, &data);
        assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected_stdout,
            "{label}"
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            expected_stderr,
            "{label}"
        );
    }
}

fn plain(executable: &Path, _: &Path) -> Output {
    Command::new(executable)
        .stdin(Stdio::null())
        .output()
        .expect("program must start")
}

fn make_fifo(path: &Path) {
    let c_path = CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: mkfifo receives a valid NUL-terminated path and mode bits.
    let status = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
    assert_eq!(
        status,
        0,
        "mkfifo failed: {}",
        std::io::Error::last_os_error()
    );
}

/// 顺序 read 与 readAt 互不干扰；边界（偏移 0、中间、末尾、越过 EOF、maxBytes=0、负参数）符合合同。
#[test]
fn file_source_read_at_preserves_sequential_offset_and_boundaries_in_both_entries() {
    for_both_entries(
        r#"
fun exercise(path: String): Result<Unit, IoError> {
    val source = File.source(path)?
    println(chunkText(source.read(3)))
    println(chunkText(source.readAt(6L, 4)))
    println(chunkText(source.readAt(0L, 2)))
    println(chunkText(source.read(3)))
    println(chunkText(source.readAt(12L, 4)))
    println(chunkText(source.readAt(100L, 4)))
    println(chunkText(source.readAt(2L, 0)))
    println(chunkText(source.readAt(-1L, 4)))
    println(chunkText(source.readAt(0L, -1)))
    println(chunkText(source.readAt(9223372036854775807L, 8)))
    println(chunkText(source.readAt(9223372036854775800L, 100)))
    println(unitText(source.close()))
    return Ok(Unit)
}

fun main() {
    val r = exercise(ROOT + "/data.txt")
    if (r is Err) { println(describe(r.error)) }
}
"#,
        |data| fs::write(data.join("data.txt"), "0123456789ab").unwrap(),
        plain,
        "[48 49 50]\n[54 55 56 57]\n[48 49]\n[51 52 53]\neof\neof\n[]\n\
         FileSource.readAt InvalidInput Unspecified\n\
         FileSource.readAt InvalidInput Unspecified\neof\neof\nok\n",
        "",
    );
}

/// 稀疏文件偏移 2^32 + 17：低位 17 处写不同标记，同时验证前后顺序 read 的游标不变（捕获 32 位截断）。
#[test]
fn file_source_read_at_handles_64bit_sparse_offset_without_truncation_in_both_entries() {
    for_both_entries(
        r#"
fun exercise(path: String): Result<Unit, IoError> {
    val source = File.source(path)?
    println(chunkText(source.read(4)))
    println(chunkText(source.readAt(4294967313L, 4)))
    println(chunkText(source.readAt(17L, 4)))
    println(chunkText(source.read(4)))
    println(unitText(source.close()))
    return Ok(Unit)
}

fun main() {
    val r = exercise(ROOT + "/sparse.bin")
    if (r is Err) { println(describe(r.error)) }
}
"#,
        |data| {
            use std::io::{Seek, SeekFrom};
            let mut file = fs::File::create(data.join("sparse.bin")).unwrap();
            file.write_all(b"HEADTAIL").unwrap();
            file.seek(SeekFrom::Start(17)).unwrap();
            file.write_all(b"LOW!").unwrap();
            file.seek(SeekFrom::Start((1u64 << 32) + 17)).unwrap();
            file.write_all(b"HIGH").unwrap();
        },
        plain,
        "[72 69 65 68]\n[72 73 71 72]\n[76 79 87 33]\n[84 65 73 76]\nok\n",
        "",
    );
}

/// 1 MiB 是内部缓冲上限而非 API 拒绝上限：请求 16 MiB 时按短读语义返回 1..=1 MiB 字节，不报错。
#[test]
fn file_source_read_at_short_reads_large_requests_in_both_entries() {
    let payload: Vec<u8> = (0..(1024 * 1024 + 512))
        .map(|i: u32| ((i.wrapping_mul(13).wrapping_add(5)) % 256) as u8)
        .collect();
    let expected_first = payload[0];
    let expected_last_in_chunk = payload[1024 * 1024 - 1];
    let expected =
        format!("ok withinCap=true first={expected_first} last={expected_last_in_chunk}\nok\n");
    for_both_entries(
        r#"
fun exercise(path: String): Result<Unit, IoError> {
    val source = File.source(path)?
    val r = source.readAt(0L, 16777216)
    when (r) {
        is Ok -> {
            val chunk = r.success
            if (chunk == null) {
                println("unexpected eof")
            } else {
                val n = chunk.size
                val first = chunk[0].toInt()
                val last = chunk[n - 1].toInt()
                println("ok withinCap=${n > 0 && n <= 1048576} first=${first} last=${last}")
            }
        }
        is Err -> println(describe(r.error))
    }
    println(unitText(source.close()))
    return Ok(Unit)
}

fun main() {
    val r = exercise(ROOT + "/large.bin")
    if (r is Err) { println(describe(r.error)) }
}
"#,
        |data| fs::write(data.join("large.bin"), &payload).unwrap(),
        plain,
        &expected,
        "",
    );
}

/// 打开后路径被改名并由新文件替代，readAt 仍从原打开描述符读取。
#[test]
fn file_source_read_at_keeps_reading_original_descriptor_after_rename_in_both_entries() {
    for_both_entries(
        r#"
fun exercise(path: String): Result<Unit, IoError> {
    val source = File.source(path)?
    println("ready")
    val ack = stdin.readLine(16)
    println(chunkText(source.readAt(6L, 4)))
    println(unitText(source.close()))
    return Ok(Unit)
}

fun main() {
    val r = exercise(ROOT + "/target.txt")
    if (r is Err) { println(describe(r.error)) }
}
"#,
        |data| fs::write(data.join("target.txt"), "alpha-beta-gamma").unwrap(),
        |executable, data| {
            let mut child = Command::new(executable)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("program must start");
            use std::io::BufRead;
            let mut stdout = std::io::BufReader::new(child.stdout.take().unwrap());
            let mut first = String::new();
            stdout.read_line(&mut first).unwrap();
            assert_eq!(first, "ready\n");
            fs::rename(data.join("target.txt"), data.join("moved.txt")).unwrap();
            fs::write(data.join("target.txt"), "NEW-CONTENT-HERE").unwrap();
            child.stdin.as_mut().unwrap().write_all(b"go\n").unwrap();
            drop(child.stdin.take());
            let mut rest = String::new();
            std::io::Read::read_to_string(&mut stdout, &mut rest).unwrap();
            let output = child.wait_with_output().unwrap();
            Output {
                status: output.status,
                stdout: format!("{first}{rest}").into_bytes(),
                stderr: output.stderr,
            }
        },
        "ready\n[98 101 116 97]\nok\n",
        "",
    );
}

/// FileSink.sync 在关闭前成功，且写入数据完整落盘。
#[test]
fn file_sink_sync_succeeds_before_close_in_both_entries() {
    for_both_entries(
        r#"
fun exercise(path: String): Result<Unit, IoError> {
    val sink = File.sink(path, false)?
    sink.write("synced")?
    println(unitText(sink.sync()))
    sink.write("!")?
    println(unitText(sink.sync()))
    println(unitText(sink.close()))
    val readBack = File.readText(path, 128)?
    println(readBack)
    return Ok(Unit)
}

fun main() {
    val r = exercise(ROOT + "/out.txt")
    if (r is Err) { println(describe(r.error)) }
}
"#,
        |_| {},
        plain,
        "ok\nok\nok\nsynced!\n",
        "",
    );
}

/// 在 FIFO（不可定位句柄）上调用 readAt 返回 Other + IoErrorReason.NotSeekable；offset 接近或等于 Long 上限时
/// 仍询问宿主，不可定位优先于上限处的 EOF（普通文件的正控见第一个用例）。
#[test]
fn file_source_read_at_on_fifo_reports_not_seekable_in_both_entries() {
    for_both_entries(
        r#"
fun exercise(path: String): Result<Unit, IoError> {
    val source = File.source(path)?
    println(chunkText(source.readAt(0L, 4)))
    println(chunkText(source.readAt(9223372036854775807L, 4)))
    println(chunkText(source.readAt(9223372036854775800L, 100)))
    println(unitText(source.close()))
    return Ok(Unit)
}

fun main() {
    val r = exercise(ROOT + "/pipe.fifo")
    if (r is Err) { println(describe(r.error)) }
}
"#,
        |data| make_fifo(&data.join("pipe.fifo")),
        |executable, data| {
            let fifo = data.join("pipe.fifo");
            let writer = thread::spawn(move || {
                if let Ok(mut file) = fs::OpenOptions::new().write(true).open(&fifo) {
                    let _ = file.write_all(b"hi");
                }
            });
            let output = Command::new(executable)
                .stdin(Stdio::null())
                .output()
                .expect("program must start");
            writer.join().unwrap();
            output
        },
        "FileSource.readAt Other NotSeekable\nFileSource.readAt Other NotSeekable\n\
         FileSource.readAt Other NotSeekable\nok\n",
        "",
    );
}

/// 私有原语不可直调，关闭后调用 readAt/sync 报 L0131。
#[test]
fn read_at_and_sync_privacy_and_lifetime_are_checked_at_compile_time() {
    let directory = TestDirectory::create();
    let cases = [
        ("val n = fileSourceReadAt(s, 0L, 1)", "error[L0164]"),
        ("val n = fileSinkSync(w)", "error[L0164]"),
        ("s.close()?\n    val x = s.readAt(0L, 1)?", "error[L0131]"),
        ("w.close()?\n    w.sync()?", "error[L0131]"),
    ];
    for (index, (statements, code)) in cases.iter().enumerate() {
        let body = format!(
            "fun f(path: String): Result<Unit, IoError> {{\n    val s = File.source(path)?\n    val w = File.sink(path, true)?\n    {statements}\n    return Ok(Unit)\n}}\nfun main(): Unit {{}}\n"
        );
        let source = directory.join(&format!("case{index}.ko"));
        fs::write(&source, program(&directory.join("data"), &body)).unwrap();
        let checked = run([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&checked.stderr);
        assert_eq!(checked.status.code(), Some(1), "{statements}: {checked:?}");
        assert!(stderr.contains(code), "{statements}: {stderr}");
    }
}

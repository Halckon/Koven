//! SPEC-1595：`File.metadata`／`linkMetadata`／`isSameFile`、读写流的 `metadata()` 与
//! `Directory.create`／`createAll`（Guide 13 文件元数据与目录创建）。
//!
//! 每个程序在单文件与项目两种入口各构建一次，每次运行前重建独立的数据目录。宿主注入类用例
//! （EINTR、§3.4 时间边界、EEXIST 后复核失败、失败不回滚）在 runtime 的 `metadata_tests`。
use std::{
    ffi::OsStr,
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::Path,
    process::{Command, Output, Stdio},
    time::{Duration, SystemTime},
};

use super::{TestDirectory, net_timeout::build_both_entries, run};

/// 共用前缀：错误打印 kind、operation 与 description；元数据打印 kind、size 与修改时间。
fn program(root: &Path, body: &str) -> String {
    let root = root.to_str().expect("UTF-8 test directory");
    let fd_dir = if cfg!(target_os = "linux") {
        "/proc/self/fd"
    } else {
        "/dev/fd"
    };
    format!(
        r#"
import koven.io.*

const val ROOT: String = "{root}"
const val FD_DIR: String = "{fd_dir}"

fun kindName(kind: IoErrorKind): String {{
    if (kind == IoErrorKind.InvalidInput) {{ return "InvalidInput" }}
    if (kind == IoErrorKind.NotFound) {{ return "NotFound" }}
    if (kind == IoErrorKind.PermissionDenied) {{ return "PermissionDenied" }}
    if (kind == IoErrorKind.InvalidEncoding) {{ return "InvalidEncoding" }}
    if (kind == IoErrorKind.LimitExceeded) {{ return "LimitExceeded" }}
    return "Other"
}}

fun describe(err: IoError): String = kindName(err.kind) + " " + err.operation + " " + err.description

fun entryKind(kind: DirectoryEntryKind): String {{
    if (kind == DirectoryEntryKind.File) {{ return "File" }}
    if (kind == DirectoryEntryKind.Directory) {{ return "Directory" }}
    if (kind == DirectoryEntryKind.Symlink) {{ return "Symlink" }}
    return "Other"
}}

fun field(value: Long?): String {{
    if (value == null) {{ return "null" }}
    return "${{value}}"
}}

fun present(value: Long?): String {{
    if (value == null) {{ return "null" }}
    return "set"
}}

fun meta(result: Result<FileMetadata, IoError>): String = when (result) {{
    is Ok -> entryKind(result.success.kind) + " size=" + field(result.success.size) + " mtime=" + field(result.success.modifiedTimeNanos)
    is Err -> describe(result.error)
}}

fun metaShape(result: Result<FileMetadata, IoError>): String = when (result) {{
    is Ok -> entryKind(result.success.kind) + " size=" + field(result.success.size) + " mtime=" + present(result.success.modifiedTimeNanos)
    is Err -> describe(result.error)
}}

fun unit(result: Result<Unit, IoError>): String = when (result) {{
    is Ok -> "ok"
    is Err -> describe(result.error)
}}

fun openFds(): Int {{
    val listed = Directory.list(FD_DIR, 100000)
    return when (listed) {{
        is Ok -> listed.success.size
        is Err -> -1
    }}
}}
{body}
"#
    )
}

/// 构建两个入口；每次运行前重建 `data` 目录并由 `prepare` 填充，再由 `launch` 运行。
fn for_both_entries(
    body: &str,
    prepare: impl Fn(&Path),
    launch: impl Fn(&Path, &Path) -> Output,
    expected_stdout: &str,
    after: impl Fn(&str, &Path),
) {
    let directory = TestDirectory::create();
    let data = directory.join("data");
    let entries = build_both_entries(&directory, &program(&data, body));
    for (label, executable) in entries {
        if data.exists() {
            make_writable(&data);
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
        assert!(output.stderr.is_empty(), "{label}: {output:?}");
        after(label, &data);
    }
}

fn make_writable(path: &Path) {
    for entry in fs::read_dir(path).unwrap().flatten() {
        let meta = entry.path().symlink_metadata().unwrap();
        if meta.is_dir() {
            fs::set_permissions(entry.path(), fs::Permissions::from_mode(0o755)).unwrap();
            make_writable(&entry.path());
        }
    }
}

fn plain(executable: &Path, _: &Path) -> Output {
    Command::new(executable)
        .stdin(Stdio::null())
        .output()
        .expect("program must start")
}

fn set_mtime(path: &Path, time: SystemTime) {
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(time)
        .unwrap();
}

fn is_root() -> bool {
    // SAFETY: geteuid has no preconditions.
    unsafe { libc::geteuid() == 0 }
}

/// 路径元数据（stat 跟随、lstat 不跟随）、修改时间纳秒（含 1970 年以前的负值）、错误与 isSameFile
/// 的 NUL 检查顺序、查询顺序和 `path` 归属。
#[test]
fn path_metadata_and_same_file_follow_the_contract_in_both_entries() {
    for_both_entries(
        r#"
fun which(err: IoError, a: String, b: String): String {
    if (err.path == null) { return "null" }
    if (err.path == a) { return "a" }
    if (err.path == b) { return "b" }
    return "?"
}

fun same(a: String, b: String): String {
    val result = File.isSameFile(a, b)
    return when (result) {
        is Ok -> "${result.success}"
        is Err -> describe(result.error) + " path=" + which(result.error, a, b)
    }
}

fun main(): Unit {
    println(meta(File.metadata(ROOT + "/ten.txt")))
    println(meta(File.metadata(ROOT + "/link")))
    println(metaShape(File.linkMetadata(ROOT + "/link")))
    println(meta(File.metadata(ROOT + "/old.txt")))
    println(metaShape(File.metadata(ROOT + "/dir")))
    println(metaShape(File.metadata("/dev/null")))
    println(meta(File.metadata(ROOT + "/missing")))
    println(meta(File.metadata("")))
    println(meta(File.metadata(ROOT + "/ten.txt\0x")))
    println(meta(File.linkMetadata(ROOT + "/ten.txt\0x")))
    println(meta(File.metadata(ROOT + "/dangling")))
    println(metaShape(File.linkMetadata(ROOT + "/dangling")))
    println(same(ROOT + "/ten.txt", ROOT + "/hard.txt"))
    println(same(ROOT + "/ten.txt", ROOT + "/link"))
    println(same(ROOT + "/ten.txt", ROOT + "/./ten.txt"))
    println(same(ROOT + "/ten.txt", ROOT + "/other.txt"))
    println(same(ROOT + "/dir", ROOT + "/dir/"))
    println(same(ROOT + "/x\0", ROOT + "/y\0"))
    println(same(ROOT + "/ten.txt", ROOT + "/y\0"))
    println(same(ROOT + "/missing", ROOT + "/y"))
    println(same(ROOT + "/ten.txt", ROOT + "/missing"))
}
"#,
        |data| {
            fs::write(data.join("ten.txt"), "0123456789").unwrap();
            set_mtime(
                &data.join("ten.txt"),
                SystemTime::UNIX_EPOCH + Duration::new(1_700_000_000, 123_456_789),
            );
            fs::write(data.join("old.txt"), "").unwrap();
            set_mtime(
                &data.join("old.txt"),
                SystemTime::UNIX_EPOCH - Duration::from_secs(315_619_200),
            );
            fs::write(data.join("other.txt"), "x").unwrap();
            fs::hard_link(data.join("ten.txt"), data.join("hard.txt")).unwrap();
            std::os::unix::fs::symlink("ten.txt", data.join("link")).unwrap();
            std::os::unix::fs::symlink("missing-target", data.join("dangling")).unwrap();
            fs::create_dir(data.join("dir")).unwrap();
        },
        plain,
        "File size=10 mtime=1700000000123456789\n\
         File size=10 mtime=1700000000123456789\n\
         Symlink size=null mtime=set\n\
         File size=0 mtime=-315619200000000000\n\
         Directory size=null mtime=set\n\
         Other size=null mtime=set\n\
         NotFound File.metadata file or parent directory not found\n\
         NotFound File.metadata file or parent directory not found\n\
         InvalidInput File.metadata path contains NUL\n\
         InvalidInput File.linkMetadata path contains NUL\n\
         NotFound File.metadata file or parent directory not found\n\
         Symlink size=null mtime=set\n\
         true\ntrue\ntrue\nfalse\ntrue\n\
         InvalidInput File.isSameFile path contains NUL path=a\n\
         InvalidInput File.isSameFile path contains NUL path=b\n\
         NotFound File.isSameFile file or parent directory not found path=a\n\
         NotFound File.isSameFile file or parent directory not found path=b\n",
        |_, _| {},
    );
}

/// 读写流的 metadata：同一描述符 fstat，不移动读取位置；另一写者追加后反映宿主当前大小；
/// 未 flush 的 FileSink 大小与宿主随后 stat 的真实大小一致；Map 借用视图上调用、Map 析构关闭、
/// remove 取回 owner 再 close，描述符不泄漏。
#[test]
fn stream_metadata_reads_the_open_descriptor_in_both_entries() {
    for_both_entries(
        r#"
fun digits(bytes: Array<UByte>?): String {
    if (bytes == null) { return "eof" }
    var out = ""
    var index = 0
    while (index < bytes.size) {
        out = out + "${bytes[index].toInt() - 48}"
        index = index + 1
    }
    return out
}

fun render(chunk: Result<Array<UByte>?, IoError>): String = when (chunk) {
    is Ok -> digits(chunk.success)
    is Err -> describe(chunk.error)
}

fun streams(): Result<Unit, IoError> {
    val source = File.source(ROOT + "/ten.txt")?
    println(render(source.read(3)))
    println(meta(source.metadata()))
    println(render(source.read(3)))
    val appender = File.sink(ROOT + "/ten.txt", true)?
    appender.write("abcde")?
    appender.close()?
    println(metaShape(source.metadata()))
    source.close()?
    val sink = File.sink(ROOT + "/w.txt", false)?
    sink.writeBytes(Array<UByte>(7, { index -> 65u }))?
    println(metaShape(sink.metadata()))
    sink.close()?
    val device = File.source("/dev/null")?
    println(metaShape(device.metadata()))
    device.close()?
    return Ok(Unit)
}

fun fill(inout sources: MutableMap<String, FileSource>, key: String): Result<Unit, IoError> {
    val source = File.source(ROOT + "/ten.txt")?
    sources.put(key.clone(), source)
    return Ok(Unit)
}

fun viewed(sources: MutableMap<String, FileSource>, key: String): String {
    borrow val source = sources.requireValue(key)
    return metaShape(source.metadata())
}

fun mapped(): Result<Unit, IoError> {
    var sources: MutableMap<String, FileSource> = mutableMapOf()
    fill(&sources, "a")?
    fill(&sources, "b")?
    println(viewed(sources, "a"))
    val taken = sources.remove("a")
    if (taken != null) {
        println(unit(taken.close()))
    }
    return Ok(Unit)
}

fun main(): Unit {
    val ran = streams()
    when (ran) {
        is Ok -> println("streams done")
        is Err -> println(describe(ran.error))
    }
    val before = openFds()
    val viewedMap = mapped()
    when (viewedMap) {
        is Ok -> println("map done")
        is Err -> println(describe(viewedMap.error))
    }
    println("leaked=${openFds() - before}")
}
"#,
        |data| {
            fs::write(data.join("ten.txt"), "0123456789").unwrap();
            set_mtime(
                &data.join("ten.txt"),
                SystemTime::UNIX_EPOCH + Duration::new(1_600_000_000, 5),
            );
        },
        plain,
        "012\nFile size=10 mtime=1600000000000000005\n345\n\
         File size=15 mtime=set\nFile size=7 mtime=set\nOther size=null mtime=set\n\
         streams done\nFile size=15 mtime=set\nok\nmap done\nleaked=0\n",
        |label, data| {
            assert_eq!(
                fs::metadata(data.join("w.txt")).unwrap().len(),
                7,
                "{label}: FileSink.metadata must match the host size"
            );
        },
    );
}

/// 打开后路径被改名并重建、随后原文件被删除：metadata 仍报打开时的文件（不按路径重新查找）。
#[test]
fn stream_metadata_survives_rename_and_unlink_in_both_entries() {
    for_both_entries(
        r#"
fun wait(): Unit {
    val line = stdin.readLine(16)
}

fun run(): Result<Unit, IoError> {
    val source = File.source(ROOT + "/ten.txt")?
    println("opened")
    wait()
    println(metaShape(source.metadata()))
    wait()
    println(metaShape(source.metadata()))
    source.close()?
    return Ok(Unit)
}

fun main(): Unit {
    val ran = run()
    when (ran) {
        is Ok -> println("done")
        is Err -> println(describe(ran.error))
    }
}
"#,
        |data| fs::write(data.join("ten.txt"), "0123456789").unwrap(),
        |executable, data| {
            let mut child = Command::new(executable)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("program must start");
            let mut stdin = child.stdin.take().unwrap();
            let mut stdout = BufReader::new(child.stdout.take().unwrap());
            let mut transcript = String::new();
            stdout.read_line(&mut transcript).unwrap();
            assert_eq!(transcript, "opened\n");
            fs::rename(data.join("ten.txt"), data.join("moved.txt")).unwrap();
            fs::write(data.join("ten.txt"), [b'z'; 99]).unwrap();
            stdin.write_all(b"go\n").unwrap();
            stdout.read_line(&mut transcript).unwrap();
            fs::remove_file(data.join("moved.txt")).unwrap();
            stdin.write_all(b"go\n").unwrap();
            drop(stdin);
            let mut rest = String::new();
            std::io::Read::read_to_string(&mut stdout, &mut rest).unwrap();
            let output = child.wait_with_output().unwrap();
            Output {
                status: output.status,
                stdout: (transcript + &rest).into_bytes(),
                stderr: output.stderr,
            }
        },
        "opened\nFile size=10 mtime=set\nFile size=10 mtime=set\ndone\n",
        |_, _| {},
    );
}

/// Directory.create／createAll 的双平台正负例（SPEC-1595 §5.1）；umask 027 下新目录为 0750。
#[test]
fn directory_create_follows_the_contract_in_both_entries() {
    let denied = if is_root() {
        "ok"
    } else {
        "PermissionDenied Directory.createAll permission denied"
    };
    let expected = format!(
        "ok\n\
         Other Directory.create already exists\n\
         Other Directory.create already exists\n\
         Other Directory.create already exists\n\
         NotFound Directory.create file or parent directory not found\n\
         NotFound Directory.create file or parent directory not found\n\
         InvalidInput Directory.create path contains NUL\n\
         ok\nok\nok\nok\nok\nok\n\
         NotFound Directory.createAll file or parent directory not found\n\
         InvalidInput Directory.createAll path contains NUL\n\
         ok\nok\n\
         Other Directory.createAll already exists and is not a directory\n\
         Other Directory.createAll already exists and is not a directory\n\
         Other Directory.createAll already exists and is not a directory\n\
         NotFound Directory.createAll file or parent directory not found\n\
         ok\n{denied}\n"
    );
    let case_insensitive = std::cell::Cell::new(false);
    for_both_entries(
        r#"
fun main(): Unit {
    println(unit(Directory.create(ROOT + "/single")))
    println(unit(Directory.create(ROOT + "/single")))
    println(unit(Directory.create(ROOT + "/ten.txt")))
    println(unit(Directory.create("/")))
    println(unit(Directory.create(ROOT + "/missing/x")))
    println(unit(Directory.create("")))
    println(unit(Directory.create(ROOT + "/n\0")))
    println(unit(Directory.createAll(ROOT + "/a/b/c")))
    println(unit(Directory.createAll(ROOT + "/a/b/c")))
    println(unit(Directory.createAll(ROOT + "//a//b/c//")))
    println(unit(Directory.createAll("/")))
    println(unit(Directory.createAll("//")))
    println(unit(Directory.createAll(".")))
    println(unit(Directory.createAll("")))
    println(unit(Directory.createAll(ROOT + "/n\0")))
    println(unit(Directory.createAll(ROOT + "/dirlink")))
    println(unit(Directory.createAll(ROOT + "/dirlink/x")))
    println(unit(Directory.createAll(ROOT + "/ten.txt")))
    println(unit(Directory.createAll(ROOT + "/ten.txt/x/y")))
    println(unit(Directory.createAll(ROOT + "/link")))
    println(unit(Directory.createAll(ROOT + "/dangling")))
    println(unit(Directory.createAll(ROOT + "/DIR")))
    println(unit(Directory.createAll(ROOT + "/locked/b/c")))
}
"#,
        |data| {
            fs::write(data.join("ten.txt"), "0123456789").unwrap();
            std::os::unix::fs::symlink("ten.txt", data.join("link")).unwrap();
            std::os::unix::fs::symlink("missing-target", data.join("dangling")).unwrap();
            fs::create_dir(data.join("dir")).unwrap();
            std::os::unix::fs::symlink("dir", data.join("dirlink")).unwrap();
            fs::create_dir(data.join("locked")).unwrap();
            fs::set_permissions(data.join("locked"), fs::Permissions::from_mode(0o555)).unwrap();
            fs::create_dir(data.join("probe")).unwrap();
            case_insensitive.set(data.join("PROBE").exists());
            fs::remove_dir(data.join("probe")).unwrap();
        },
        |executable, _| {
            let mut command = Command::new(executable);
            command.stdin(Stdio::null());
            // SAFETY: umask is async-signal-safe and only changes the child's file creation mask.
            unsafe {
                command.pre_exec(|| {
                    libc::umask(0o027);
                    Ok(())
                });
            }
            command.output().expect("program must start")
        },
        &expected,
        |label, data| {
            let mode = |path: &str| fs::metadata(data.join(path)).unwrap().permissions().mode();
            assert_eq!(mode("single") & 0o777, 0o750, "{label}");
            assert_eq!(mode("a/b/c") & 0o777, 0o750, "{label}");
            assert!(data.join("dir/x").is_dir(), "{label}");
            assert!(!data.join("missing").exists(), "{label}");
            assert_eq!(
                fs::read(data.join("ten.txt")).unwrap(),
                b"0123456789",
                "{label}"
            );
            assert!(
                data.join("link").symlink_metadata().unwrap().is_symlink(),
                "{label}"
            );
            assert!(
                data.join("dangling")
                    .symlink_metadata()
                    .unwrap()
                    .is_symlink(),
                "{label}"
            );
            // 大小写不敏感的卷（Darwin 默认 APFS）上 DIR 即 dir，不新建第二个目录。
            let names: Vec<_> = fs::read_dir(data)
                .unwrap()
                .flatten()
                .map(|entry| entry.file_name())
                .filter(|name| name.eq_ignore_ascii_case("dir"))
                .collect();
            assert_eq!(
                names.len(),
                if case_insensitive.get() { 1 } else { 2 },
                "{label}"
            );
            assert_eq!(data.join("locked/b").exists(), is_root(), "{label}");
        },
    );
}

/// 两个进程同时逐级创建同一批路径（每次换新根），双方都成功。
#[test]
fn concurrent_create_all_succeeds_in_both_processes() {
    let directory = TestDirectory::create();
    let data = directory.join("data");
    fs::create_dir(&data).unwrap();
    let entries = build_both_entries(
        &directory,
        &program(
            &data,
            r#"
fun main(): Unit {
    var failures = 0
    var index = 0
    while (index < 200) {
        val created = Directory.createAll(ROOT + "/race${index}/q/r")
        when (created) {
            is Ok -> {}
            is Err -> { failures = failures + 1 }
        }
        index = index + 1
    }
    println("failures=${failures}")
}
"#,
        ),
    );
    for (label, executable) in entries {
        if data.exists() {
            fs::remove_dir_all(&data).unwrap();
        }
        fs::create_dir(&data).unwrap();
        let children: Vec<_> = (0..2)
            .map(|_| {
                Command::new(&executable)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .spawn()
                    .expect("program must start")
            })
            .collect();
        for child in children {
            let output = child.wait_with_output().unwrap();
            assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
            assert_eq!(output.stdout, b"failures=0\n", "{label}");
        }
        assert!(data.join("race199/q/r").is_dir(), "{label}");
    }
}

/// 关闭后与借用绑定上的 close 在编译期拒绝；宿主原语对用户源不可见。
#[test]
fn metadata_lifetime_and_privacy_are_checked_at_compile_time() {
    let directory = TestDirectory::create();
    let cases = [
        ("s.close()?\n    val m = s.metadata()?", "error[L0131]"),
        (
            "var map: MutableMap<String, FileSource> = mutableMapOf()\n    map.put(\"k\", s)\n    borrow val v = map.requireValue(\"k\")\n    val c = v.close()",
            "error[L0133]",
        ),
        ("val n = fileMetadata(path, 1)", "error[L0164]"),
        ("val n = fileHandleMetadata(s)", "error[L0164]"),
        ("val n = directoryCreate(path, 1)", "error[L0164]"),
    ];
    for (index, (statements, code)) in cases.iter().enumerate() {
        let body = format!(
            "fun f(path: String): Result<Unit, IoError> {{\n    val s = File.source(path)?\n    {statements}\n    return Ok(Unit)\n}}\nfun main(): Unit {{}}\n"
        );
        let source = directory.join(&format!("case{index}.ko"));
        fs::write(&source, program(&directory.join("data"), &body)).unwrap();
        let checked = run([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&checked.stderr);
        assert_eq!(checked.status.code(), Some(1), "{statements}: {checked:?}");
        assert!(stderr.contains(code), "{statements}: {stderr}");
    }
}

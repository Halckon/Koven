//! SPEC-1598：`File.remove`、`File.rename`、`File.create`、`FileSource.readAt` 与 `FileSink.sync`
//! （Guide 13 文件删除、改名与排他创建；同一句柄的定位读与 sync）。
//!
//! 每个程序在单文件与项目两种入口各构建一次，并在每次运行后由测试直接检查目录内容与文件字节，
//! 不只看返回值。宿主注入（EINTR、macOS 目录 EPERM、不替换改名不支持）在
//! `lang-codegen` 的 `runtime/file/mutation_tests.rs`。
use std::{
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, symlink},
    path::Path,
    process::{Command, Output, Stdio},
};

use super::{TestDirectory, io_error_reasons::program, net_timeout::build_both_entries};

/// 两个入口各跑一次：`prepare` 布置 `data` 目录，`launch` 运行，`verify` 检查运行后的目录。
fn for_both_entries(
    body: &str,
    prepare: impl Fn(&Path),
    launch: impl Fn(&Path) -> Output,
    expected_stdout: &str,
    verify: impl Fn(&Path),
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
        let output = launch(&executable);
        assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected_stdout,
            "{label}"
        );
        assert_eq!(String::from_utf8_lossy(&output.stderr), "", "{label}");
        verify(&data);
    }
}

fn plain(executable: &Path) -> Output {
    Command::new(executable)
        .stdin(Stdio::null())
        .output()
        .expect("program must start")
}

fn text(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{path:?}: {error}"))
}

fn absent(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err()
}

/// 删除：普通文件、末段链接（删链接本身）、硬链接的一个名字；目录、缺失与 NUL 路径失败且无副作用。
#[test]
fn remove_deletes_one_non_directory_entry() {
    for_both_entries(
        r#"
fun main() {
    println(unitText(File.remove(ROOT + "/plain")))
    println(unitText(File.remove(ROOT + "/plain")))
    println(unitText(File.remove(ROOT + "/dir-link")))
    println(unitText(File.remove(ROOT + "/dangling")))
    println(unitText(File.remove(ROOT + "/hard-a")))
    println(unitText(File.remove(ROOT + "/dir")))
    println(unitText(File.remove(ROOT + "/plain/child")))
    println(unitText(File.remove(ROOT + "/keep/child")))
    println(unitText(File.remove(ROOT + "/a\0b")))
}
"#,
        |data| {
            fs::write(data.join("plain"), "p").unwrap();
            fs::create_dir(data.join("dir")).unwrap();
            fs::write(data.join("dir/inside"), "i").unwrap();
            symlink("dir", data.join("dir-link")).unwrap();
            symlink("nowhere", data.join("dangling")).unwrap();
            fs::write(data.join("hard-a"), "shared").unwrap();
            fs::hard_link(data.join("hard-a"), data.join("hard-b")).unwrap();
            fs::write(data.join("keep"), "k").unwrap();
        },
        plain,
        "ok\nFile.remove NotFound NotFound\nok\nok\nok\nFile.remove Other Unspecified\n\
         File.remove NotFound NotFound\nFile.remove NotFound NotADirectory\n\
         File.remove InvalidInput Unspecified\n",
        |data| {
            assert!(absent(&data.join("plain")));
            assert!(absent(&data.join("dir-link")) && absent(&data.join("dangling")));
            assert_eq!(text(&data.join("dir/inside")), "i");
            assert!(absent(&data.join("hard-a")));
            assert_eq!(text(&data.join("hard-b")), "shared");
            assert_eq!(fs::metadata(data.join("hard-b")).unwrap().nlink(), 1);
            assert_eq!(text(&data.join("keep")), "k");
        },
    );
}

/// 改名：替换与不替换，目录放行，链接按自身移动；失败不改动任一路径。错误的 path 是 from。
#[test]
fn rename_is_atomic_and_never_falls_back() {
    for_both_entries(
        r#"
fun side(error: IoError, from: String, to: String): String {
    if (error.path == ROOT + from) { return "from" }
    if (error.path == ROOT + to) { return "to" }
    return "other"
}

fun renamed(from: String, to: String, replace: Boolean): String {
    val result = File.rename(ROOT + from, ROOT + to, replace)
    return when (result) {
        is Ok -> "ok"
        is Err -> describe(result.error) + " @" + side(result.error, from, to)
    }
}

fun main() {
    println(renamed("/a", "/b", false))
    println(renamed("/b", "/taken", false))
    println(renamed("/b", "/dangling", false))
    println(renamed("/b", "/taken", true))
    println(renamed("/dir", "/moved", false))
    println(renamed("/moved", "/full", true))
    println(renamed("/moved", "/empty", true))
    println(renamed("/link", "/link2", false))
    println(renamed("/missing", "/x", false))
    println(renamed("/taken", "/none/x", true))
    println(renamed("/taken", "/a\0b", true))
    println(renamed("/a\0b", "/taken", true))
}
"#,
        |data| {
            fs::write(data.join("a"), "A").unwrap();
            fs::write(data.join("taken"), "T").unwrap();
            symlink("nowhere", data.join("dangling")).unwrap();
            fs::create_dir(data.join("dir")).unwrap();
            fs::write(data.join("dir/inside"), "i").unwrap();
            fs::create_dir(data.join("full")).unwrap();
            fs::write(data.join("full/other"), "o").unwrap();
            fs::create_dir(data.join("empty")).unwrap();
            symlink("taken", data.join("link")).unwrap();
        },
        plain,
        "ok\nFile.rename Other AlreadyExists @from\nFile.rename Other AlreadyExists @from\nok\nok\n\
         File.rename Other Unspecified @from\nok\nok\nFile.rename NotFound NotFound @from\n\
         File.rename NotFound NotFound @from\nFile.rename InvalidInput Unspecified @to\n\
         File.rename InvalidInput Unspecified @from\n",
        |data| {
            assert!(absent(&data.join("a")) && absent(&data.join("b")));
            assert_eq!(text(&data.join("taken")), "A");
            assert_eq!(
                fs::read_link(data.join("dangling")).unwrap(),
                Path::new("nowhere")
            );
            assert!(absent(&data.join("dir")) && absent(&data.join("moved")));
            assert_eq!(text(&data.join("empty/inside")), "i");
            assert_eq!(text(&data.join("full/other")), "o");
            assert!(absent(&data.join("link")));
            assert_eq!(
                fs::read_link(data.join("link2")).unwrap(),
                Path::new("taken")
            );
        },
    );
}

/// 排他创建：已存在（含悬空链接）即失败且不改动；成功后句柄照 FileSink 写入。同句柄 sync 在路径
/// 被改名之后仍作用于正在写的对象。
#[test]
fn create_is_exclusive_and_sink_sync_follows_the_handle() {
    for_both_entries(
        r#"
fun main() {
    println(unitText(File.writeText(ROOT + "/exists", "old")))
    val clash = File.create(ROOT + "/exists")
    when (clash) {
        is Ok -> println("clash ok")
        is Err -> println(describe(clash.error) + " " + clash.error.description)
    }
    val dangling = File.create(ROOT + "/dangling")
    when (dangling) {
        is Ok -> println("dangling ok")
        is Err -> println(describe(dangling.error))
    }
    val created = File.create(ROOT + "/fresh")
    when (created) {
        is Ok -> {
            val sink = created.success
            println(unitText(sink.write("first ")))
            println(unitText(File.rename(ROOT + "/fresh", ROOT + "/renamed", false)))
            println(unitText(sink.write("second")))
            println(unitText(sink.sync()))
            println(unitText(sink.close()))
        }
        is Err -> println(describe(created.error))
    }
    val missing = File.create(ROOT + "/none/fresh")
    when (missing) {
        is Ok -> println("missing ok")
        is Err -> println(describe(missing.error))
    }
}
"#,
        |data| symlink("target", data.join("dangling")).unwrap(),
        plain,
        "ok\nFile.create Other AlreadyExists already exists\nFile.create Other AlreadyExists\n\
         ok\nok\nok\nok\nok\nFile.create NotFound NotFound\n",
        |data| {
            assert_eq!(text(&data.join("exists")), "old");
            assert!(absent(&data.join("target")));
            assert!(absent(&data.join("fresh")));
            assert_eq!(text(&data.join("renamed")), "first second");
        },
    );
}

const READ_AT_BODY: &str = r##"
fun digits(bytes: Array<UByte>): String {
    var out = "#"
    var index = 0
    while (index < bytes.size) {
        out = out + "${bytes[index].toInt() - 48}"
        index = index + 1
    }
    return out
}

fun optionalDigits(bytes: Array<UByte>?): String {
    if (bytes == null) { return "eof" }
    return digits(bytes)
}

fun bytesText(result: Result<Array<UByte>?, IoError>): String = when (result) {
    is Ok -> optionalDigits(result.success)
    is Err -> describe(result.error)
}

fun main() {
    val opened = File.source(ROOT + "/data")
    when (opened) {
        is Ok -> {
            val source = opened.success
            println(bytesText(source.read(2)))
            println(bytesText(source.readAt(5L, 3)))
            println(bytesText(source.read(2)))
            println(bytesText(source.readAt(8L, 100)))
            println(bytesText(source.readAt(10L, 1)))
            println(bytesText(source.readAt(9223372036854775807L, 1)))
            println(bytesText(source.readAt(9223372036854775806L, 4)))
            println(bytesText(source.readAt(0L, 0)))
            println(bytesText(source.readAt(-1L, 1)))
            println(bytesText(source.readAt(0L, -1)))
            println(unitText(File.remove(ROOT + "/data")))
            println(unitText(File.writeText(ROOT + "/data", "999")))
            println(bytesText(source.readAt(0L, 4)))
            println(unitText(source.close()))
        }
        is Err -> println(describe(opened.error))
    }
    val piped = File.source("/dev/stdin")
    when (piped) {
        is Ok -> {
            val source = piped.success
            println(bytesText(source.readAt(0L, 1)))
            println(bytesText(source.read(5)))
            println(unitText(source.close()))
        }
        is Err -> println(describe(piped.error))
    }
}
"##;

/// 定位读：不移动 read 的位置；越过末尾为 null；检查顺序同 read；打开后路径被删除重建仍读原对象；
/// 管道（经 /dev/stdin 打开）报 NotSeekable，之后仍可顺序读。
#[test]
fn read_at_reads_the_open_object_without_moving_the_position() {
    for_both_entries(
        READ_AT_BODY,
        |data| fs::write(data.join("data"), "0123456789").unwrap(),
        |executable| {
            let mut child = Command::new(executable)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("program must start");
            child.stdin.take().unwrap().write_all(b"97531").unwrap();
            child.wait_with_output().unwrap()
        },
        "#01\n#567\n#23\n#89\neof\neof\neof\n#\nFileSource.readAt InvalidInput Unspecified\n\
         FileSource.readAt InvalidInput Unspecified\nok\nok\n#0123\nok\n\
         FileSource.readAt Other NotSeekable\n#97531\nok\n",
        |data| assert_eq!(text(&data.join("data")), "999"),
    );
}

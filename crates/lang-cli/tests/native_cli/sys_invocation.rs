//! SPEC-1600：`koven.system.invocationName` 与 `koven.system.currentDirectory`（Guide 13）。
//!
//! 每个程序在单文件与项目两种入口各构建一次。调用名按调用者写法原样返回（绝对路径、`./name`、
//! PATH 中的裸名、符号链接别名、自定义 argv[0]、空串、非 UTF-8），与可执行文件路径和工作目录互不替代；
//! 工作目录取宿主 getcwd，不随 `PWD`；零参数与 `Result` 入口同样可查询。
use std::{
    ffi::OsStr,
    fs,
    os::unix::{ffi::OsStrExt, fs::symlink, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Output},
};

use super::{TestDirectory, net_timeout::build_both_entries, run};

const PRELUDE: &str = r#"
import koven.io.IoError
import koven.io.IoErrorKind
import koven.system.invocationName
import koven.system.currentDirectory

fun kindName(kind: IoErrorKind): String {
    if (kind == IoErrorKind.NotFound) { return "NotFound" }
    if (kind == IoErrorKind.PermissionDenied) { return "PermissionDenied" }
    if (kind == IoErrorKind.InvalidEncoding) { return "InvalidEncoding" }
    if (kind == IoErrorKind.LimitExceeded) { return "LimitExceeded" }
    return "Other"
}

fun describe(err: IoError): String = kindName(err.kind) + " " + err.operation + " path=${err.path == null}"

fun optionalValue(value: String?): String {
    if (value == null) { return "absent" }
    return "[" + value + "]"
}

fun nameText(): String {
    val r = invocationName()
    return when (r) {
        is Ok -> optionalValue(r.success)
        is Err -> describe(r.error)
    }
}

fun directoryText(): String {
    val r = currentDirectory()
    return when (r) {
        is Ok -> r.success
        is Err -> describe(r.error)
    }
}
"#;

/// 打印调用名、工作目录与 args（args 不含 argv[0]）。
const WITH_ARGUMENTS: &str = r#"
fun main(args: Array<String>): Unit {
    println(nameText())
    println(directoryText())
    var out = "args"
    var index = 0
    while (index < args.size) {
        out = out + " [" + args[index] + "]"
        index = index + 1
    }
    println(out)
}
"#;

struct Built {
    _directory: TestDirectory,
    bin: PathBuf,
    entries: [(&'static str, PathBuf); 2],
}

fn build(main: &str) -> Built {
    let directory = TestDirectory::create();
    let entries = build_both_entries(&directory, &format!("{PRELUDE}{main}"));
    let bin = directory.join("bin");
    fs::create_dir(&bin).unwrap();
    Built {
        _directory: directory,
        bin,
        entries,
    }
}

fn expect(label: &str, output: &Output, stdout: &str) {
    assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout), stdout, "{label}");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "", "{label}");
}

fn real(path: &Path) -> String {
    fs::canonicalize(path)
        .unwrap()
        .to_str()
        .expect("UTF-8 test path")
        .to_owned()
}

/// jq 的四种程序名：绝对路径、`./name`、PATH 中的裸名与符号链接别名；调用名逐字节等于调用者写法，
/// 不取 basename，不换成真实可执行文件；args 不含它。
#[test]
fn invocation_name_keeps_the_callers_spelling_in_both_entries() {
    let built = build(WITH_ARGUMENTS);
    for (label, executable) in &built.entries {
        let name = executable.file_name().unwrap().to_str().unwrap();
        let folder = executable.parent().unwrap();
        let folder_text = real(folder);
        let absolute = executable.to_str().unwrap();
        let output = Command::new(executable)
            .args(["-n", "x y"])
            .current_dir(folder)
            .output()
            .unwrap();
        expect(
            label,
            &output,
            &format!("[{absolute}]\n{folder_text}\nargs [-n] [x y]\n"),
        );

        let output = Command::new(format!("./{name}"))
            .current_dir(folder)
            .output()
            .unwrap();
        expect(
            label,
            &output,
            &format!("[./{name}]\n{folder_text}\nargs\n"),
        );

        let output = Command::new(name)
            .env("PATH", folder)
            .current_dir(folder)
            .output()
            .unwrap();
        expect(label, &output, &format!("[{name}]\n{folder_text}\nargs\n"));

        let alias = built.bin.join(format!("jq-{label}"));
        symlink(executable, &alias).unwrap();
        let alias_name = format!("jq-{label}");
        let output = Command::new(&alias_name)
            .env("PATH", &built.bin)
            .current_dir(folder)
            .output()
            .unwrap();
        expect(
            label,
            &output,
            &format!("[{alias_name}]\n{folder_text}\nargs\n"),
        );
        let output = Command::new(&alias).current_dir(folder).output().unwrap();
        expect(
            label,
            &output,
            &format!("[{}]\n{folder_text}\nargs\n", alias.to_str().unwrap()),
        );
    }
}

/// 调用名、可执行文件路径与工作目录三者不同：自定义 argv[0] 原样返回，工作目录是启动时所在目录；
/// 空 argv[0] 为空串；非 UTF-8 argv[0] 在查询时报 InvalidEncoding，不影响进入 main 与 args。
#[test]
fn invocation_name_is_neither_the_executable_nor_the_directory_in_both_entries() {
    let built = build(WITH_ARGUMENTS);
    let elsewhere = built.bin.join("work dir");
    fs::create_dir(&elsewhere).unwrap();
    let elsewhere_text = real(&elsewhere);
    for (label, executable) in &built.entries {
        assert_ne!(real(executable.parent().unwrap()), elsewhere_text);
        let output = Command::new(executable)
            .arg0("custom name")
            .arg("é")
            .current_dir(&elsewhere)
            .output()
            .unwrap();
        expect(
            label,
            &output,
            &format!("[custom name]\n{elsewhere_text}\nargs [é]\n"),
        );

        let output = Command::new(executable)
            .arg0("")
            .current_dir(&elsewhere)
            .output()
            .unwrap();
        expect(label, &output, &format!("[]\n{elsewhere_text}\nargs\n"));

        let output = Command::new(executable)
            .arg0(OsStr::from_bytes(b"jq\xff"))
            .arg("tail")
            .current_dir(&elsewhere)
            .output()
            .unwrap();
        expect(
            label,
            &output,
            &format!("InvalidEncoding invocationName path=true\n{elsewhere_text}\nargs [tail]\n"),
        );
    }
}

/// 工作目录取宿主 getcwd：经符号链接进入的目录报告物理路径，`PWD` 被改写或删除都不影响。
#[test]
fn current_directory_comes_from_the_host_not_pwd_in_both_entries() {
    let built = build(WITH_ARGUMENTS);
    let target = built.bin.join("target");
    fs::create_dir(&target).unwrap();
    let link = built.bin.join("link");
    symlink(&target, &link).unwrap();
    for (label, executable) in &built.entries {
        let output = Command::new(executable)
            .arg0("p")
            .current_dir(&link)
            .env("PWD", &link)
            .output()
            .unwrap();
        expect(label, &output, &format!("[p]\n{}\nargs\n", real(&target)));

        let output = Command::new(executable)
            .arg0("p")
            .current_dir(&target)
            .env("PWD", "/definitely/not/here")
            .output()
            .unwrap();
        expect(label, &output, &format!("[p]\n{}\nargs\n", real(&target)));
    }
}

/// 超过初始 4096 字节缓冲（也超过 PATH_MAX）的工作目录完整返回。目录逐级相对创建与进入，
/// 路径本身无法一次交给宿主。
#[cfg(target_os = "linux")]
#[test]
fn a_current_directory_longer_than_the_first_buffer_is_returned_whole_in_both_entries() {
    let built = build(WITH_ARGUMENTS);
    let component = "d".repeat(200);
    let depth = 30;
    let create = component.clone();
    // SAFETY: the closure only creates and enters directories in the forked child before exec.
    let created = unsafe {
        Command::new("true")
            .current_dir(&built.bin)
            .pre_exec(move || {
                for _ in 0..depth {
                    fs::create_dir(&create)?;
                    std::env::set_current_dir(&create)?;
                }
                Ok(())
            })
            .status()
            .unwrap()
    };
    assert!(created.success());
    let expected = format!(
        "{}{}",
        real(&built.bin),
        format!("/{component}").repeat(depth)
    );
    assert!(expected.len() > 6000);
    for (label, executable) in &built.entries {
        let step = component.clone();
        // SAFETY: the closure only changes the forked child's directory before exec.
        let output = unsafe {
            Command::new(executable)
                .arg0("p")
                .current_dir(&built.bin)
                .env_remove("PWD")
                .pre_exec(move || {
                    for _ in 0..depth {
                        std::env::set_current_dir(&step)?;
                    }
                    Ok(())
                })
                .output()
                .unwrap()
        };
        expect(label, &output, &format!("[p]\n{expected}\nargs\n"));
    }
    // 清理同样逐级进行。
    let removed = Command::new("rm")
        .args(["-rf", &component])
        .current_dir(&built.bin)
        .status()
        .unwrap();
    assert!(removed.success());
}

/// 启动后工作目录被删除（Linux getcwd 报 ENOENT）时为 NotFound，`path` 为 null；调用名不受影响。
#[cfg(target_os = "linux")]
#[test]
fn a_removed_current_directory_is_not_found_in_both_entries() {
    let built = build(WITH_ARGUMENTS);
    for (label, executable) in &built.entries {
        let gone = built.bin.join(format!("gone-{label}"));
        fs::create_dir(&gone).unwrap();
        let removed = gone.clone();
        // SAFETY: the closure only calls rmdir in the forked child before exec.
        let output = unsafe {
            Command::new(executable)
                .arg0("p")
                .current_dir(&gone)
                .pre_exec(move || fs::remove_dir(&removed))
                .output()
                .unwrap()
        };
        expect(
            label,
            &output,
            "[p]\nNotFound currentDirectory path=true\nargs\n",
        );
    }
}

/// 零参数入口与 `Result` 入口也能查询；`?` 把错误交给入口。
#[test]
fn zero_argument_and_result_entries_can_query_in_both_entries() {
    let built = build(
        r#"
fun main(): Result<Unit, IoError> {
    val name = invocationName()?
    println(optionalValue(name))
    println(currentDirectory()?)
    return Ok(Unit)
}
"#,
    );
    let folder = built.bin.clone();
    for (label, executable) in &built.entries {
        let output = Command::new(executable)
            .arg0("zero")
            .current_dir(&folder)
            .output()
            .unwrap();
        expect(label, &output, &format!("[zero]\n{}\n", real(&folder)));
        let output = Command::new(executable)
            .arg0(OsStr::from_bytes(b"\xff"))
            .current_dir(&folder)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{label}: {output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "", "{label}");
    }
}

/// 用户源码不能直接调用宿主原语 `processInvocationName`、`processCurrentDirectory`；只导入 exitProcess 时
/// 新函数不可见。
#[test]
fn process_info_primitive_is_private_to_the_standard_library() {
    let directory = TestDirectory::create();
    let cases = [
        (
            "import koven.system.invocationName\nfun main(): Unit { val n = processInvocationName(0) }\n",
            "error[L0164]",
        ),
        (
            "import koven.system.currentDirectory\nfun main(): Unit { val n = processCurrentDirectory(0) }\n",
            "error[L0164]",
        ),
        (
            "import koven.system.exitProcess\nfun main(): Unit { val n = invocationName() }\n",
            "error[",
        ),
    ];
    for (index, (text, code)) in cases.iter().enumerate() {
        let source = directory.join(&format!("case{index}.ko"));
        fs::write(&source, text).unwrap();
        let checked = run([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&checked.stderr);
        assert_eq!(checked.status.code(), Some(1), "{text}: {checked:?}");
        assert!(stderr.contains(code), "{text}: {stderr}");
    }
}

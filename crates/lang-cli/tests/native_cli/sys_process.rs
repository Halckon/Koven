//! SYS-PROC：`Process.status(program, args)` 与 `ExitStatus` 验收。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

#[test]
fn process_status_reports_exit_codes_signals_and_errors() {
    let source = r#"
import koven.system.Process
import koven.system.ExitStatus
import koven.io.IoError
import koven.io.IoErrorKind

fun checkOk(label: String, result: Result<ExitStatus, IoError>, wantCode: Int, wantSuccess: Boolean): Unit {
    when (result) {
        is Ok -> {
            val code = result.success.code ?: -1
            if (code != wantCode) { error(label + ": bad code") }
            if (result.success.signal != null) { error(label + ": unexpected signal") }
            if (result.success.isSuccess() != wantSuccess) { error(label + ": bad isSuccess") }
        }
        is Err -> error(label + ": unexpected err " + result.error.description)
    }
}

fun main(): Unit {
    val okArgs = arrayOf<String>()
    checkOk("true", Process.status("/usr/bin/true", okArgs), 0, true)

    val falseArgs = arrayOf<String>()
    checkOk("false", Process.status("/usr/bin/false", falseArgs), 1, false)

    val shArgs = arrayOf<String>("-c", "exit 42")
    checkOk("sh42", Process.status("/bin/sh", shArgs), 42, false)

    val sigArgs = arrayOf<String>("-c", "kill -TERM $$")
    val sigResult = Process.status("/bin/sh", sigArgs)
    when (sigResult) {
        is Ok -> {
            if (sigResult.success.code != null) { error("sig: expected null code") }
            val sig = sigResult.success.signal ?: -1
            if (sig != 15) { error("sig: expected 15") }
            if (sigResult.success.isSuccess()) { error("sig: must not be success") }
        }
        is Err -> error("sig: unexpected err " + sigResult.error.description)
    }

    val pathArgs = arrayOf<String>("-c", "exit 7")
    checkOk("path", Process.status("sh", pathArgs), 7, false)

    val emptyArgs = arrayOf<String>()
    val emptyResult = Process.status("", emptyArgs)
    when (emptyResult) {
        is Ok -> error("empty: expected Err")
        is Err -> {
            if (emptyResult.error.kind != IoErrorKind.InvalidInput) { error("empty: expected InvalidInput") }
        }
    }

    val nulArgs = arrayOf<String>("a\0b")
    val nulResult = Process.status("/bin/sh", nulArgs)
    when (nulResult) {
        is Ok -> error("nul: expected Err")
        is Err -> {
            if (nulResult.error.kind != IoErrorKind.InvalidInput) { error("nul: expected InvalidInput") }
        }
    }

    val missingArgs = arrayOf<String>()
    val missingResult = Process.status("/nonexistent/koven-no-such-program-xyz", missingArgs)
    when (missingResult) {
        is Ok -> error("missing: expected Err")
        is Err -> {
            if (missingResult.error.kind != IoErrorKind.NotFound) { error("missing: expected NotFound") }
        }
    }

    println("sys_process ok")
}
"#;
    assert_both_native_entries(source, b"sys_process ok\n");
}

#[test]
fn process_status_primitive_is_private_to_the_standard_library() {
    let directory = TestDirectory::create();
    let source = directory.join("private_proc.ko");
    fs::write(
        &source,
        "import koven.system.Process\nfun main(): Unit { val bytes = arrayOf<UByte>(0u); val r = processStatus(1, bytes) }\n",
    )
    .unwrap();
    let checked = run([OsStr::new("check"), source.as_os_str()]);
    let stderr = String::from_utf8_lossy(&checked.stderr);
    assert_eq!(checked.status.code(), Some(1), "{checked:?}");
    assert!(stderr.contains("error[L0164]"), "{stderr}");
}

#[test]
fn process_output_captures_streams_handles_binary_limits_and_errors() {
    let source = r#"
import koven.system.Process
import koven.system.ProcessOutput
import koven.system.ExitStatus
import koven.io.IoError
import koven.io.IoErrorKind

fun main(): Unit {
    val args = arrayOf<String>("-c", "printf out; printf err >&2")
    val result = Process.output("/bin/sh", args, 64)
    when (result) {
        is Ok -> {
            val code = result.success.status.code ?: -1
            if (code != 0) { error("out: bad code") }
            if (!result.success.status.isSuccess()) { error("out: expected success") }
            if (result.success.stdout.size != 3) { error("out: bad stdout len") }
            if (result.success.stdout[0].toInt() != 111 || result.success.stdout[1].toInt() != 117 || result.success.stdout[2].toInt() != 116) {
                error("out: bad stdout bytes")
            }
            if (result.success.stderr.size != 3) { error("out: bad stderr len") }
            if (result.success.stderr[0].toInt() != 101 || result.success.stderr[1].toInt() != 114 || result.success.stderr[2].toInt() != 114) {
                error("out: bad stderr bytes")
            }
        }
        is Err -> error("out: unexpected err " + result.error.description)
    }

    val binArgs = arrayOf<String>("-c", "printf '\\000\\377\\001'")
    val binResult = Process.output("/bin/sh", binArgs, 16)
    when (binResult) {
        is Ok -> {
            if (binResult.success.stdout.size != 3) { error("bin: bad len") }
            if (binResult.success.stdout[0].toInt() != 0 || binResult.success.stdout[1].toInt() != 255 || binResult.success.stdout[2].toInt() != 1) {
                error("bin: bad bytes")
            }
            if (binResult.success.stderr.size != 0) { error("bin: expected empty stderr") }
        }
        is Err -> error("bin: unexpected err " + binResult.error.description)
    }

    val failArgs = arrayOf<String>("-c", "printf fail >&2; exit 23")
    val failResult = Process.output("/bin/sh", failArgs, 64)
    when (failResult) {
        is Ok -> {
            val code = failResult.success.status.code ?: -1
            if (code != 23) { error("fail: bad code") }
            if (failResult.success.status.isSuccess()) { error("fail: must not be success") }
            if (failResult.success.stdout.size != 0) { error("fail: expected empty stdout") }
            if (failResult.success.stderr.size != 4) { error("fail: bad stderr len") }
        }
        is Err -> error("fail: unexpected err " + failResult.error.description)
    }

    val sigArgs = arrayOf<String>("-c", "printf hi; kill -TERM $$")
    val sigResult = Process.output("/bin/sh", sigArgs, 64)
    when (sigResult) {
        is Ok -> {
            if (sigResult.success.status.code != null) { error("sig: expected null code") }
            val sig = sigResult.success.status.signal ?: -1
            if (sig != 15) { error("sig: expected 15") }
        }
        is Err -> error("sig: unexpected err " + sigResult.error.description)
    }

    // 并发写大输出超过 maxBytes：必须返回 LimitExceeded 且不死锁。
    val overArgs = arrayOf<String>("-c", "yes 0123456789 | head -n 500")
    val overResult = Process.output("/bin/sh", overArgs, 128)
    when (overResult) {
        is Ok -> error("over: expected LimitExceeded")
        is Err -> {
            if (overResult.error.kind != IoErrorKind.LimitExceeded) { error("over: expected LimitExceeded") }
        }
    }

    val negArgs = arrayOf<String>()
    val negResult = Process.output("/usr/bin/true", negArgs, -1)
    when (negResult) {
        is Ok -> error("neg: expected Err")
        is Err -> {
            if (negResult.error.kind != IoErrorKind.InvalidInput) { error("neg: expected InvalidInput") }
        }
    }

    val emptyArgs = arrayOf<String>()
    val emptyResult = Process.output("", emptyArgs, 16)
    when (emptyResult) {
        is Ok -> error("empty: expected Err")
        is Err -> {
            if (emptyResult.error.kind != IoErrorKind.InvalidInput) { error("empty: expected InvalidInput") }
        }
    }

    val nulArgs = arrayOf<String>("a\0b")
    val nulResult = Process.output("/bin/sh", nulArgs, 16)
    when (nulResult) {
        is Ok -> error("nul: expected Err")
        is Err -> {
            if (nulResult.error.kind != IoErrorKind.InvalidInput) { error("nul: expected InvalidInput") }
        }
    }

    val missingArgs = arrayOf<String>()
    val missingResult = Process.output("/nonexistent/koven-no-such-program-xyz", missingArgs, 16)
    when (missingResult) {
        is Ok -> error("missing: expected Err")
        is Err -> {
            if (missingResult.error.kind != IoErrorKind.NotFound) { error("missing: expected NotFound") }
        }
    }

    println("sys_process_output ok")
}
"#;
    assert_both_native_entries(source, b"sys_process_output ok\n");
}

#[test]
fn process_output_primitive_is_private_to_the_standard_library() {
    let directory = TestDirectory::create();
    let source = directory.join("private_proc_output.ko");
    fs::write(
        &source,
        "import koven.system.Process\nfun main(): Unit { val bytes = arrayOf<UByte>(0u); val r = processOutput(1, bytes, 16) }\n",
    )
    .unwrap();
    let checked = run([OsStr::new("check"), source.as_os_str()]);
    let stderr = String::from_utf8_lossy(&checked.stderr);
    assert_eq!(checked.status.code(), Some(1), "{checked:?}");
    assert!(stderr.contains("error[L0164]"), "{stderr}");
}

#[test]
fn process_with_cwd_and_env_runs_and_validates_in_both_entries() {
    let source = r#"
import koven.system.Process
import koven.system.ProcessOutput
import koven.system.ExitStatus
import koven.io.IoError
import koven.io.IoErrorKind

fun main(): Unit {
    val okCwd = "/tmp"
    val env = arrayOf<String>("KOVEN_PROC_TEST=hello", "EMPTY=")
    val shArgs = arrayOf<String>("-c", "printf '%s|%s' \"$(pwd -P)\" \"$KOVEN_PROC_TEST\"")
    val outResult = Process.outputWith("/bin/sh", shArgs, okCwd, env, 256)
    when (outResult) {
        is Ok -> {
            if (!outResult.success.status.isSuccess()) { error("with: expected success") }
            if (outResult.success.stdout.size == 0) { error("with: empty stdout") }
            val n = outResult.success.stdout.size
            // 结尾必须是 |hello
            if (n < 6) { error("with: stdout too short") }
            if (outResult.success.stdout[n - 6].toInt() != 124
                || outResult.success.stdout[n - 5].toInt() != 104
                || outResult.success.stdout[n - 4].toInt() != 101
                || outResult.success.stdout[n - 3].toInt() != 108
                || outResult.success.stdout[n - 2].toInt() != 108
                || outResult.success.stdout[n - 1].toInt() != 111
            ) {
                error("with: bad env suffix")
            }
        }
        is Err -> error("with: unexpected err " + outResult.error.description)
    }

    val statusArgs = arrayOf<String>("-c", "test \"$KOVEN_STATUS_KEY\" = ok")
    val statusEnv = arrayOf<String>("KOVEN_STATUS_KEY=ok")
    val statusResult = Process.statusWith("/bin/sh", statusArgs, "/tmp", statusEnv)
    when (statusResult) {
        is Ok -> {
            if (!statusResult.success.isSuccess()) { error("statusWith: expected success") }
        }
        is Err -> error("statusWith: unexpected err " + statusResult.error.description)
    }

    val missingCwd = Process.statusWith("/usr/bin/true", arrayOf<String>(), "/nonexistent/koven-no-such-dir-xyz", null)
    when (missingCwd) {
        is Ok -> error("missingCwd: expected Err")
        is Err -> {
            if (missingCwd.error.kind != IoErrorKind.NotFound) { error("missingCwd: expected NotFound") }
            if (missingCwd.error.description != "program or working directory not found") { error("missingCwd: bad description") }
        }
    }

    val badEnv = Process.statusWith("/usr/bin/true", arrayOf<String>(), null, arrayOf<String>("NO_EQUALS"))
    when (badEnv) {
        is Ok -> error("badEnv: expected Err")
        is Err -> {
            if (badEnv.error.kind != IoErrorKind.InvalidInput) { error("badEnv: expected InvalidInput") }
        }
    }

    val emptyKeyEnv = Process.outputWith("/usr/bin/true", arrayOf<String>(), null, arrayOf<String>("=val"), 16)
    when (emptyKeyEnv) {
        is Ok -> error("emptyKeyEnv: expected Err")
        is Err -> {
            if (emptyKeyEnv.error.kind != IoErrorKind.InvalidInput) { error("emptyKeyEnv: expected InvalidInput") }
        }
    }

    println("sys_process_with ok")
}
"#;
    assert_both_native_entries(source, b"sys_process_with ok\n");
}

#[test]
fn process_with_primitives_are_private_to_the_standard_library() {
    let directory = TestDirectory::create();
    for (file, body) in [
        (
            "private_status_with.ko",
            "import koven.system.Process\nfun main(): Unit { val bytes = arrayOf<UByte>(0u); val r = processStatusWith(bytes) }\n",
        ),
        (
            "private_output_with.ko",
            "import koven.system.Process\nfun main(): Unit { val bytes = arrayOf<UByte>(0u); val r = processOutputWith(bytes, 16) }\n",
        ),
    ] {
        let source = directory.join(file);
        fs::write(&source, body).unwrap();
        let checked = run([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&checked.stderr);
        assert_eq!(checked.status.code(), Some(1), "{checked:?}");
        assert!(stderr.contains("error[L0164]"), "{stderr}");
    }
}

#[cfg(unix)]
#[test]
fn process_output_captures_when_stdio_fds_are_closed() {
    let directory = TestDirectory::create();
    let out_file = directory.join("closed_stdio_result.txt");
    let out_path = out_file.to_str().unwrap();
    let source = format!(
        r#"
import koven.system.Process
import koven.io.File

fun main(): Unit {{
    val r1 = Process.output("/bin/sh", arrayOf<String>("-c", "printf out1; printf err1 >&2"), 64)
    val o1 = when (r1) {{
        is Ok -> r1.success
        is Err -> error("r1 failed")
    }}
    val r2 = Process.outputWith("/bin/sh", arrayOf<String>("-c", "printf out2; printf err2 >&2"), "/tmp", arrayOf<String>("K=V"), 64)
    val o2 = when (r2) {{
        is Ok -> r2.success
        is Err -> error("r2 failed")
    }}
    val summary = "${{o1.stdout.size}}:${{o1.stderr.size}}:${{o1.status.code ?: -1}}|${{o2.stdout.size}}:${{o2.stderr.size}}:${{o2.status.code ?: -1}}"
    val w = File.writeText("{out_path}", summary)
    when (w) {{
        is Ok -> Unit
        is Err -> error("write failed")
    }}
}}
"#
    );
    let src_file = directory.join("closed_stdio.ko");
    let bin_file = directory.join("closed_stdio_bin");
    fs::write(&src_file, source).unwrap();
    let build = run([
        OsStr::new("build"),
        src_file.as_os_str(),
        OsStr::new("-o"),
        bin_file.as_os_str(),
    ]);
    assert!(build.status.success(), "{build:?}");

    // 关闭 stdin/stdout/stderr (fd 0/1/2) 运行编译产物，复现 pipe() 分配到 0/1/2 的场景。
    let child = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg("\"$1\" <&- >&- 2>&-")
        .arg("--")
        .arg(&bin_file)
        .status()
        .unwrap();
    assert!(child.success(), "closed-stdio child failed: {child:?}");
    let recorded = fs::read_to_string(&out_file).unwrap();
    assert_eq!(recorded, "4:4:0|4:4:0");
}

/// 另一线程捕获输出期间启动的子进程不得继承那次捕获的管道端：管道两端都带 close-on-exec，
/// 否则持有写端的无关子进程会让捕获方等不到 EOF。被捕获的子进程先创建就绪文件再等待主线程的
/// 放行文件，所以列出描述符时那次捕获的管道必然仍然打开；列表经 `/dev/fd` 取得，Linux 与 macOS 同用。
#[cfg(unix)]
#[test]
fn capture_pipes_are_not_inherited_by_a_concurrent_child_in_both_entries() {
    let directory = TestDirectory::create();
    let ready = directory.join("capture-ready");
    let release = directory.join("capture-release");
    let source = format!(
        r#"
import koven.system.Process
import koven.io.File
import koven.concurrent.thread
import koven.time.sleep
import koven.time.milliseconds

fun slowCapture(): Int {{
    val script = "touch '{ready}'; while [ ! -e '{release}' ]; do sleep 0.01; done; printf done"
    val r = Process.output("/bin/sh", arrayOf<String>("-c", script), 64)
    when (r) {{
        is Ok -> return r.success.stdout.size
        is Err -> {{
            println("capture failed: " + r.error.toString())
            return -1
        }}
    }}
}}

fun exists(path: String): Boolean {{
    val found = File.metadata(path)
    when (found) {{
        is Ok -> return true
        is Err -> return false
    }}
}}

fun clear(path: String): Boolean {{
    val removed = File.remove(path)
    when (removed) {{
        is Ok -> return true
        is Err -> return false
    }}
}}

fun main(): Unit {{
    // 两种入口先后运行同一程序：先清掉上一次留下的握手文件。
    val clearedReady = clear("{ready}")
    val clearedRelease = clear("{release}")
    val worker = thread(move {{ slowCapture() }})
    var waited = 0
    while (!exists("{ready}") && waited < 2000) {{
        sleep(5.milliseconds)
        waited = waited + 1
    }}
    println("ready " + exists("{ready}").toString())
    val listing = Process.output(
        "/bin/sh",
        arrayOf<String>("-c", "for f in /dev/fd/*; do n=\${{f##*/}}; if [ \"$n\" -ge 3 ] && [ -p \"$f\" ]; then echo $n; fi; done"),
        4096
    )
    when (listing) {{
        is Ok -> println("inherited[" + listing.success.stdout.size.toString() + "]")
        is Err -> println("listing failed")
    }}
    val released = File.writeText("{release}", "go")
    when (released) {{
        is Ok -> println("released")
        is Err -> println("release failed")
    }}
    println("worker " + worker.join().toString())
}}
"#,
        ready = ready.display(),
        release = release.display(),
    );
    assert_both_native_entries(&source, b"ready true\ninherited[0]\nreleased\nworker 4\n");
}

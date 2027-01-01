//! End-to-end C++17 matrix test covering ALL single-return C ABI shapes combined
//! with `inout String`: `Unit`, `Int`, POD struct, opaque handle, `String`, `String?`,
//! `Int?`, and `POD?`, plus `nm -gU` export whitelist hygiene.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static NEXT_DIR_ID: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn create(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let id = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "koven-c-lib-v07-io-all-cpp17-{prefix}-{}-{nanos}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn run_kovenc(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .args(args)
        .output()
        .expect("spawn kovenc")
}

const SOURCE_KO: &str = r#"
value class Pair(val x: Int, val y: Boolean)
class Boxed(var n: Int)

fun rUnit(inout s: String) {
    s = s + "u"
}

fun rInt(inout s: String): Int {
    s = s + "i"
    return s.length
}

fun rPod(inout s: String): Pair {
    s = s + "p"
    return Pair(s.length, true)
}

fun rHandle(inout s: String): Boxed {
    s = s + "h"
    return Boxed(s.length)
}

fun handleVal(b: Boxed): Int {
    return b.n
}

fun rStr(inout s: String): String {
    s = s + "s"
    return "ret:" + s
}

fun rOptStr(inout s: String, ok: Boolean): String? {
    s = s + "o"
    if (ok) {
        return "opt"
    }
    return null
}

fun rOptInt(inout s: String, ok: Boolean): Int? {
    s = s + "n"
    if (ok) {
        return 9
    }
    return null
}

fun rOptPod(inout s: String, ok: Boolean): Pair? {
    s = s + "d"
    if (ok) {
        return Pair(4, false)
    }
    return null
}
"#;

const CPP17_HOST: &str = r#"
#include "v07_io_all.h"
#include <cassert>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <iostream>
#include <memory>
#include <string>

int main() {
    std::string buf(32, '\0');
    buf[0] = 'a';
    size_t len = 1;

    assert(c_r_unit(reinterpret_cast<uint8_t *>(buf.data()), buf.size(), &len) == 0);
    int32_t ri = 0;
    assert(c_r_int(reinterpret_cast<uint8_t *>(buf.data()), buf.size(), &len, &ri) == 0 && ri == 3);
    Pair rp{};
    assert(c_r_pod(reinterpret_cast<uint8_t *>(buf.data()), buf.size(), &len, &rp) == 0 && rp.x == 4 && rp.y);
    Koven_Boxed *raw_h = nullptr;
    assert(c_r_handle(reinterpret_cast<uint8_t *>(buf.data()), buf.size(), &len, &raw_h) == 0);
    std::unique_ptr<Koven_Boxed, decltype(&Boxed_free)> h(raw_h, &Boxed_free);
    assert(c_handle_val(h.get()) == 5);

    std::string out(32, '\0');
    size_t olen = 0;
    assert(c_r_str(reinterpret_cast<uint8_t *>(buf.data()), buf.size(), &len,
                   reinterpret_cast<uint8_t *>(out.data()), out.size(), &olen) == 0);
    assert(out.substr(0, olen) == "ret:auiphs");

    assert(c_r_opt_str(reinterpret_cast<uint8_t *>(buf.data()), buf.size(), &len, true,
                       reinterpret_cast<uint8_t *>(out.data()), out.size(), &olen) == 0);
    assert(out.substr(0, olen) == "opt");
    size_t keep = 123;
    assert(c_r_opt_str(reinterpret_cast<uint8_t *>(buf.data()), buf.size(), &len, false,
                       nullptr, 0, &keep) == 2 && keep == 123);

    int32_t oi = 0;
    assert(c_r_opt_int(reinterpret_cast<uint8_t *>(buf.data()), buf.size(), &len, true, &oi) == 0 && oi == 9);
    assert(c_r_opt_int(reinterpret_cast<uint8_t *>(buf.data()), buf.size(), &len, false, &oi) == 2 && oi == 9);

    Pair op{};
    assert(c_r_opt_pod(reinterpret_cast<uint8_t *>(buf.data()), buf.size(), &len, true, &op) == 0 && op.x == 4 && !op.y);
    assert(c_r_opt_pod(reinterpret_cast<uint8_t *>(buf.data()), buf.size(), &len, false, &op) == 2 && op.x == 4);

    assert(buf.substr(0, len) == "auiphsoonndd");
    std::cout << "cpp17_v07_io_all ok\n";
    return 0;
}
"#;

#[test]
fn cli_v07_inout_string_all_single_returns_cpp17() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("v07_io_all.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v07_io_all",
        "--out-dir",
        dist_str,
        "--export",
        "rUnit:c_r_unit",
        "--export",
        "rInt:c_r_int",
        "--export",
        "rPod:c_r_pod",
        "--export",
        "rHandle:c_r_handle",
        "--export",
        "handleVal:c_handle_val",
        "--export",
        "rStr:c_r_str",
        "--export",
        "rOptStr:c_r_opt_str",
        "--export",
        "rOptInt:c_r_opt_int",
        "--export",
        "rOptPod:c_r_opt_pod",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    #[cfg(target_os = "macos")]
    {
        let dylib = dist.join("libv07_io_all.dylib");
        let nm = Command::new("nm")
            .args(["-gU"])
            .arg(&dylib)
            .output()
            .expect("run nm");
        assert!(nm.status.success(), "nm failed");
        let mut syms: Vec<&str> = std::str::from_utf8(&nm.stdout)
            .expect("utf8")
            .lines()
            .filter_map(|line| line.split_whitespace().last())
            .map(|s| s.strip_prefix('_').unwrap_or(s))
            .collect();
        syms.sort_unstable();
        assert_eq!(
            syms,
            vec![
                "Boxed_free",
                "c_handle_val",
                "c_r_handle",
                "c_r_int",
                "c_r_opt_int",
                "c_r_opt_pod",
                "c_r_opt_str",
                "c_r_pod",
                "c_r_str",
                "c_r_unit",
            ]
        );
    }

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_HOST).expect("write host.cpp");
    let exe = dir.path().join("host_cpp17");
    let cxx = Command::new("c++")
        .args([
            "-std=c++17",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wpedantic",
            "-I",
            dist_str,
        ])
        .arg(&host_cpp)
        .arg("-L")
        .arg(dist_str)
        .arg("-lv07_io_all")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C++17 host");
    assert!(
        cxx.status.success(),
        "C++17 link failed:\n{}",
        String::from_utf8_lossy(&cxx.stderr)
    );
    let run = Command::new(&exe).output().expect("run C++17 host");
    assert_eq!(
        run.status.code(),
        Some(0),
        "C++17 run failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "cpp17_v07_io_all ok"
    );
}

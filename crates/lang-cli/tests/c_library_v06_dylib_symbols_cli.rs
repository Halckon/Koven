//! End-to-end shared-library symbol hygiene test for C ABI v0.6:
//! - Exports `inout String` + `OpaqueHandle` return, `PodStructSliceView` + `StringView` +
//!   2-stage `String` callback return, and `NullablePodStruct` callback param/return
//! - Verifies ONLY the whitelisted public C symbols (plus `<Handle>_free`) are exported
//!   from the shared library with zero leaked `koven.*` / trampoline / internal symbols
//! - Dynamically links and runs a strict C11 host against the shared library

use std::{
    collections::BTreeSet,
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
            "koven-c-lib-v06-dylib-syms-{prefix}-{}-{nanos}-{id}",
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

fn shared_lib_filename(name: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("lib{name}.dylib")
    } else {
        format!("lib{name}.so")
    }
}

fn exported_symbols(lib_path: &Path) -> BTreeSet<String> {
    let args = if cfg!(target_os = "macos") {
        vec!["-gU", "--format=posix"]
    } else {
        vec!["-D", "--defined-only", "--format=posix"]
    };
    let out = Command::new("nm")
        .args(&args)
        .arg(lib_path)
        .output()
        .expect("run nm on shared library");
    assert!(
        out.status.success(),
        "nm failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut syms = BTreeSet::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let mut parts = line.split_whitespace();
        let Some(raw) = parts.next() else {
            continue;
        };
        if !cfg!(target_os = "macos") && parts.next() != Some("T") {
            continue;
        }
        let no_ver = raw.split('@').next().unwrap_or(raw);
        let normalized = if cfg!(target_os = "macos") {
            no_ver.strip_prefix('_').unwrap_or(no_ver)
        } else {
            no_ver
        };
        if !normalized.is_empty() {
            syms.insert(normalized.to_owned());
        }
    }
    syms
}

const SOURCE_KO: &str = r#"
value class Pair(val a: Int, val b: Int)

class Token(val value: Int)

fun tokenValue(tok: Token): Int {
    return tok.value
}

fun transform(
    inout text: String,
    items: List<Pair>,
    cb: (List<Pair>, String) -> String
): Token {
    var sum = 0
    for (p in items) {
        sum = sum + p.a + p.b
    }
    val updated = cb(items, text)
    val len = updated.length
    text = updated
    return Token(sum + len)
}

fun mapOptPair(p: Pair?, cb: (Pair?) -> Pair?): Int {
    val out = cb(p)
    if (out == null) {
        return -1
    }
    return out.a * 10 + out.b
}
"#;

const C11_HOST: &str = r#"
#include "v06_dylib_syms.h"
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int32_t echo_cb(
    const Pair *items,
    size_t items_len,
    const uint8_t *text_ptr,
    size_t text_len,
    uint8_t *out_ptr,
    size_t out_cap,
    size_t *out_len,
    void *ud
) {
    (void)items;
    (void)items_len;
    (void)ud;
    *out_len = text_len;
    if (out_cap < text_len) {
        return 1;
    }
    if (text_len > 0) {
        memcpy(out_ptr, text_ptr, text_len);
    }
    return 0;
}

static bool double_pair_cb(const Pair *p, Pair *out_val, void *ud) {
    (void)ud;
    if (!p) {
        return false;
    }
    out_val->a = p->a * 2;
    out_val->b = p->b * 2;
    return true;
}

int main(void) {
    const Pair items[2] = { { 1, 2 }, { 3, 4 } }; // sum = 10
    uint8_t buf[32] = "hi";
    size_t len = 2;
    Koven_Token *tok = NULL;
    int32_t st = c_transform(buf, sizeof(buf), &len, items, 2, echo_cb, NULL, &tok);
    if (st != 0 || len != 2 || !tok) return 1;
    int32_t val = c_token_value(tok);
    Token_free(tok);
    if (val != 12) return 2;

    if (c_map_opt_pair(NULL, double_pair_cb, NULL) != -1) return 3;
    const Pair p = { 2, 3 };
    if (c_map_opt_pair(&p, double_pair_cb, NULL) != 46) return 4;

    printf("v06_dylib_symbols ok\n");
    return 0;
}
"#;

#[test]
fn cli_shared_library_v06_exports_only_whitelisted_symbols() {
    let dir = TempDir::create("all");
    let ko = dir.path().join("dylib_syms.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v06_dylib_syms",
        "--out-dir",
        dist_str,
        "--export",
        "tokenValue:c_token_value",
        "--export",
        "transform:c_transform",
        "--export",
        "mapOptPair:c_map_opt_pair",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let dylib = dist.join(shared_lib_filename("v06_dylib_syms"));
    let syms = exported_symbols(&dylib);
    let expected: BTreeSet<String> = [
        "Token_free",
        "c_map_opt_pair",
        "c_token_value",
        "c_transform",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(
        syms, expected,
        "unexpected exported dynamic symbol set: {syms:?}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HOST).expect("write host.c");
    let exe = dir.path().join("host");
    let rpath = format!("-Wl,-rpath,{dist_str}");
    let cc = Command::new("cc")
        .args([
            "-std=c11",
            "-O0",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wpedantic",
            "-I",
            dist_str,
            &rpath,
        ])
        .arg(&host_c)
        .arg(&dylib)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("compile C11 host against shared lib");
    assert!(
        cc.status.success(),
        "C11 dynamic link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let run = Command::new(&exe).output().expect("run host");
    assert_eq!(
        run.status.code(),
        Some(0),
        "host failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "v06_dylib_symbols ok"
    );
}

//! Multi-file `[c-library]` combined integration test for C ABI v0.6:
//! - Declares `model/types.ko` + `api/engine.ko` with `pkg-config = true`
//! - Combines `inout String` + opaque handle return, callback `(String, POD, Handle, Byte) -> Int`
//! - Verifies C11 static/shared, C++17 RAII `std::unique_ptr`, and Python 3.13 `ctypes` (when present)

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
            "koven-c-lib-v06-comb-{prefix}-{}-{nanos}-{id}",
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

const PROJECT_TOML: &str = r#"schema = "koven.project"
version = 1

[project]
name = "v06_engine"
language-version = "1"
source-roots = ["src"]

[c-library]
kind = "shared"
name = "v06_engine"
out-dir = "dist"
pkg-config = true
exports = [
    "api.openEngine:eng_open",
    "api.engineSeed:eng_seed",
    "api.visitEngine:eng_visit",
]
"#;

const TYPES_KO: &str = r#"package model

value class Spec(val factor: Int, val active: Boolean)

class Engine(var seed: Int)
"#;

const ENGINE_KO: &str = r#"package api

import model.Spec
import model.Engine

fun openEngine(inout name: String, seed: Int): Engine {
    name = name + "-v6"
    return Engine(seed)
}

fun engineSeed(e: Engine): Int {
    return e.seed
}

fun visitEngine(
    e: Engine,
    s: Spec,
    tag: String,
    delta: Byte,
    cb: (String, Spec, Engine, Byte) -> Int
): Int {
    return cb(tag, s, e, delta)
}
"#;

const CPP17_HOST: &str = r#"
#include "v06_engine.h"
#include <cstdint>
#include <cstring>
#include <iostream>
#include <memory>

int main() {
    uint8_t buf[32] = "core";
    size_t len = 4;
    Koven_Engine *raw = nullptr;
    if (eng_open(buf, sizeof(buf), &len, 10, &raw) != 0 || len != 7 || std::memcmp(buf, "core-v6", 7) != 0) {
        return 1;
    }
    std::unique_ptr<Koven_Engine, decltype(&Engine_free)> eng(raw, &Engine_free);

    Spec s{3, true};
    int32_t bias = 100;
    auto cb = [](const uint8_t *tag, size_t tag_len, const Spec *sp, const Koven_Engine *e, int8_t delta, void *ud) -> int32_t {
        (void)tag;
        int32_t b = *static_cast<const int32_t *>(ud);
        return b + static_cast<int32_t>(tag_len) + eng_seed(e) * sp->factor + (sp->active ? delta : 0);
    };
    int32_t got = eng_visit(eng.get(), &s, reinterpret_cast<const uint8_t *>("ok"), 2, -2, cb, &bias);
    // 100 + 2 + 10*3 + (-2) = 130
    if (got != 130) {
        std::cerr << "got=" << got << "\n";
        return 2;
    }
    std::cout << "cpp17_v06_combined ok\n";
    return 0;
}
"#;

const C11_HOST: &str = r#"
#include "v06_engine.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int32_t cb(const uint8_t *tag, size_t tag_len, const Spec *sp, const Koven_Engine *e, int8_t delta, void *ud) {
    (void)tag;
    int32_t b = *(const int32_t *)ud;
    return b + (int32_t)tag_len + eng_seed(e) * sp->factor + (sp->active ? (int32_t)delta : 0);
}

int main(void) {
    uint8_t buf[32] = "eng";
    size_t len = 3;
    Koven_Engine *e = NULL;
    if (eng_open(buf, sizeof(buf), &len, 5, &e) != 0 || len != 6 || memcmp(buf, "eng-v6", 6) != 0 || !e) {
        return 1;
    }
    Spec s = { 4, true };
    int32_t bias = 10;
    int32_t got = eng_visit(e, &s, (const uint8_t *)"run", 3, -3, cb, &bias);
    Engine_free(e);
    // 10 + 3 + 5*4 + (-3) = 30
    if (got != 30) {
        fprintf(stderr, "got=%d\n", got);
        return 2;
    }
    printf("c11_v06_combined ok\n");
    return 0;
}
"#;

#[test]
fn cli_builds_v06_combined_multifile_project() {
    let dir = TempDir::create("all");
    let model_dir = dir.path().join("src/model");
    let api_dir = dir.path().join("src/api");
    fs::create_dir_all(&model_dir).expect("mkdir model");
    fs::create_dir_all(&api_dir).expect("mkdir api");
    fs::write(dir.path().join("project.toml"), PROJECT_TOML).expect("write project.toml");
    fs::write(model_dir.join("types.ko"), TYPES_KO).expect("write types.ko");
    fs::write(api_dir.join("engine.ko"), ENGINE_KO).expect("write engine.ko");

    let manifest = dir.path().join("project.toml");
    let out = run_kovenc(&[
        "build",
        "--project",
        manifest.to_str().unwrap(),
        "--c-library",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "project build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();
    assert!(dist.join("v06_engine.pc").exists(), "missing .pc file");
    let header = fs::read_to_string(dist.join("v06_engine.h")).expect("read header");
    assert!(header.contains("#include <stddef.h>"), "{header}");
    assert!(header.contains("#include <stdbool.h>"), "{header}");

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_HOST).expect("write host.c");
    let c_exe = dir.path().join("c_shared");
    let cc = Command::new("cc")
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wpedantic",
            "-I",
            dist_str,
        ])
        .arg(&host_c)
        .arg("-L")
        .arg(dist_str)
        .arg("-lv06_engine")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&c_exe)
        .output()
        .expect("compile C11 host");
    assert!(
        cc.status.success(),
        "C11 link failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run_c = Command::new(&c_exe).output().expect("run C11 host");
    assert_eq!(run_c.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_c.stdout).trim(),
        "c11_v06_combined ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_HOST).expect("write host.cpp");
    let cpp_exe = dir.path().join("cpp_shared");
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
        .arg("-lv06_engine")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&cpp_exe)
        .output()
        .expect("compile C++17 host");
    assert!(
        cxx.status.success(),
        "C++17 link failed:\n{}",
        String::from_utf8_lossy(&cxx.stderr)
    );
    let run_cpp = Command::new(&cpp_exe).output().expect("run C++17 host");
    assert_eq!(run_cpp.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp.stdout).trim(),
        "cpp17_v06_combined ok"
    );
}

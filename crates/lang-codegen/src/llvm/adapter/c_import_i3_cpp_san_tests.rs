//! I3 Round-4 tests:
//! - C++17 `extern "C"` `OwnedByCAllocator` handle lifecycle (`new` / `delete` destructor balance)
//! - Optional host ASan/UBSan probe for C11 owned-buffer & status-buffer boundary safety.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::c_abi::{CScalarType, CTarget};

use super::c_import_i2::{CImportI2Param, CImportI2Return};
use super::c_import_i3::{
    CImportI3FnPlan, CImportI3ParamSpec, CImportI3ReturnOwnership, emit_c_import_i3_object,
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
            "koven-c-import-i3-cpp-san-{prefix}-{}-{nanos}-{id}",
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

#[test]
fn i3_cpp17_owned_handle_new_mutate_and_explicit_delete() {
    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("cpp-handle");
    let import_obj = dir.path().join("i3_cpp_handle.o");

    let plans = vec![
        CImportI3FnPlan {
            symbol_name: "c_i3_cpp_handle_new".to_owned(),
            params: vec![CImportI3ParamSpec::scalar(CScalarType::Int32)],
            ret: CImportI2Return::OpaquePtr,
            ret_ownership: CImportI3ReturnOwnership::OwnedByCAllocator {
                release_symbol: "c_i3_cpp_handle_delete".to_owned(),
            },
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_cpp_handle_add".to_owned(),
            params: vec![
                CImportI3ParamSpec::borrowed_ptr(CImportI2Param::OpaqueMutPtr, true),
                CImportI3ParamSpec::scalar(CScalarType::Int32),
            ],
            ret: CImportI2Return::Scalar(CScalarType::Int32),
            ret_ownership: CImportI3ReturnOwnership::None,
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_cpp_handle_delete".to_owned(),
            params: vec![CImportI3ParamSpec::borrowed_ptr(
                CImportI2Param::OpaqueMutPtr,
                true,
            )],
            ret: CImportI2Return::Void,
            ret_ownership: CImportI3ReturnOwnership::None,
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_cpp_live_handles".to_owned(),
            params: vec![],
            ret: CImportI2Return::Scalar(CScalarType::Int32),
            ret_ownership: CImportI3ReturnOwnership::None,
        },
    ];
    emit_c_import_i3_object(target, &plans, &import_obj).expect("emit I3 cpp handle object");

    let fixture_cpp = dir.path().join("cpp_handle_fixture.cpp");
    fs::write(
        &fixture_cpp,
        r#"
#include <cstdint>
#include <new>

namespace {
int32_t g_live_handles = 0;

struct CounterBox {
    int32_t value;
    explicit CounterBox(int32_t init) : value(init) { ++g_live_handles; }
    ~CounterBox() { --g_live_handles; }
};
} // namespace

extern "C" void *c_i3_cpp_handle_new(int32_t init) {
    return new (std::nothrow) CounterBox(init);
}

extern "C" int32_t c_i3_cpp_handle_add(void *raw, int32_t delta) {
    if (!raw) return -1;
    auto *box = static_cast<CounterBox *>(raw);
    box->value += delta;
    return box->value;
}

extern "C" void c_i3_cpp_handle_delete(void *raw) {
    delete static_cast<CounterBox *>(raw);
}

extern "C" int32_t c_i3_cpp_live_handles(void) {
    return g_live_handles;
}
"#,
    )
    .expect("write cpp_handle_fixture.cpp");

    let fixture_obj = dir.path().join("cpp_handle_fixture.o");
    let cxx_fix = Command::new("c++")
        .args([
            "-std=c++17",
            "-O1",
            "-fno-exceptions",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-c",
        ])
        .arg(&fixture_cpp)
        .arg("-o")
        .arg(&fixture_obj)
        .output()
        .expect("compile cpp17 handle fixture");
    assert!(
        cxx_fix.status.success(),
        "cpp17 handle fixture compile failed:\n{}",
        String::from_utf8_lossy(&cxx_fix.stderr)
    );

    let driver_c = dir.path().join("cpp_handle_driver.c");
    fs::write(
        &driver_c,
        r#"
#include <stdint.h>
#include <stdio.h>

extern void *koven_i3_call_c_i3_cpp_handle_new(int32_t init);
extern int32_t koven_i3_call_c_i3_cpp_handle_add(void *raw, int32_t delta);
extern void koven_i3_call_c_i3_cpp_handle_delete(void *raw);
extern int32_t koven_i3_call_c_i3_cpp_live_handles(void);

int main(void) {
    if (koven_i3_call_c_i3_cpp_live_handles() != 0) return 1;
    void *h1 = koven_i3_call_c_i3_cpp_handle_new(10);
    void *h2 = koven_i3_call_c_i3_cpp_handle_new(-5);
    if (!h1 || !h2) return 2;
    if (koven_i3_call_c_i3_cpp_live_handles() != 2) return 3;
    if (koven_i3_call_c_i3_cpp_handle_add(h1, 32) != 42) return 4;
    if (koven_i3_call_c_i3_cpp_handle_add(NULL, 1) != -1) return 5;
    koven_i3_call_c_i3_cpp_handle_delete(NULL);
    if (koven_i3_call_c_i3_cpp_live_handles() != 2) return 6;
    koven_i3_call_c_i3_cpp_handle_delete(h1);
    koven_i3_call_c_i3_cpp_handle_delete(h2);
    if (koven_i3_call_c_i3_cpp_live_handles() != 0) return 7;
    printf("i3_cpp_handle ok\n");
    return 0;
}
"#,
    )
    .expect("write cpp_handle_driver.c");

    let driver_obj = dir.path().join("cpp_handle_driver.o");
    let cc_drv = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror", "-c"])
        .arg(&driver_c)
        .arg("-o")
        .arg(&driver_obj)
        .output()
        .expect("compile cpp handle driver");
    assert!(
        cc_drv.status.success(),
        "cpp handle driver compile failed:\n{}",
        String::from_utf8_lossy(&cc_drv.stderr)
    );

    let exe = dir.path().join("cpp_handle_driver");
    let link = Command::new("c++")
        .arg(&driver_obj)
        .arg(&import_obj)
        .arg(&fixture_obj)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("link cpp handle driver");
    assert!(
        link.status.success(),
        "cpp handle link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe).output().expect("run cpp handle driver");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "i3_cpp_handle ok"
    );
}

#[test]
fn i3_owned_buffer_asan_ubsan_host_probe() {
    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("asan");
    let import_obj = dir.path().join("i3_asan.o");

    let plans = vec![
        CImportI3FnPlan {
            symbol_name: "c_i3_san_alloc".to_owned(),
            params: vec![CImportI3ParamSpec::scalar(CScalarType::Uint64)],
            ret: CImportI2Return::OpaquePtr,
            ret_ownership: CImportI3ReturnOwnership::OwnedByCAllocator {
                release_symbol: "c_i3_san_free".to_owned(),
            },
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_san_fill".to_owned(),
            params: vec![
                CImportI3ParamSpec::borrowed_ptr(CImportI2Param::OpaqueMutPtr, false),
                CImportI3ParamSpec::scalar(CScalarType::Uint64),
                CImportI3ParamSpec::scalar(CScalarType::Uint8),
            ],
            ret: CImportI2Return::Scalar(CScalarType::Bool),
            ret_ownership: CImportI3ReturnOwnership::None,
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_san_free".to_owned(),
            params: vec![CImportI3ParamSpec::borrowed_ptr(
                CImportI2Param::OpaqueMutPtr,
                true,
            )],
            ret: CImportI2Return::Void,
            ret_ownership: CImportI3ReturnOwnership::None,
        },
    ];
    emit_c_import_i3_object(target, &plans, &import_obj).expect("emit I3 asan object");

    let fixture_c = dir.path().join("san_fixture.c");
    fs::write(
        &fixture_c,
        r#"
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

void *c_i3_san_alloc(uint64_t n) {
    if (n == 0u) return NULL;
    return malloc((size_t)n);
}

bool c_i3_san_fill(void *buf, uint64_t n, uint8_t byte) {
    if (!buf || n == 0u) return false;
    memset(buf, byte, (size_t)n);
    return true;
}

void c_i3_san_free(void *ptr) {
    free(ptr);
}
"#,
    )
    .expect("write san_fixture.c");

    let driver_c = dir.path().join("san_driver.c");
    fs::write(
        &driver_c,
        r#"
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

extern void *koven_i3_call_c_i3_san_alloc(uint64_t n);
extern bool koven_i3_call_c_i3_san_fill(void *buf, uint64_t n, uint8_t byte);
extern void koven_i3_call_c_i3_san_free(void *ptr);

int main(void) {
    uint8_t *buf = (uint8_t *)koven_i3_call_c_i3_san_alloc(24u);
    if (!buf) return 1;
    if (!koven_i3_call_c_i3_san_fill(buf, 24u, 0xA5u)) return 2;
    for (int i = 0; i < 24; ++i) {
        if (buf[i] != 0xA5u) return 3;
    }
    koven_i3_call_c_i3_san_free(buf);
    koven_i3_call_c_i3_san_free(NULL);
    printf("i3_asan_ubsan_host ok\n");
    return 0;
}
"#,
    )
    .expect("write san_driver.c");

    // Probe whether the host toolchain supports ASan/UBSan independently of the I3 fixture
    // so genuine fixture compile/link failures are never masked by stderr substring checks.
    let probe_c = dir.path().join("san_probe.c");
    let probe_exe = dir.path().join("san_probe");
    fs::write(&probe_c, "int main(void) { return 0; }\n").expect("write san_probe.c");
    let probe = Command::new("cc")
        .args(["-std=c11", "-fsanitize=address,undefined"])
        .arg(&probe_c)
        .arg("-o")
        .arg(&probe_exe)
        .output()
        .expect("probe ASan/UBSan toolchain support");
    if !probe.status.success() {
        eprintln!(
            "skipping i3_owned_buffer_asan_ubsan_host_probe: host cc does not support -fsanitize=address,undefined:\n{}",
            String::from_utf8_lossy(&probe.stderr)
        );
        return;
    }

    let exe = dir.path().join("san_driver");
    let link = Command::new("cc")
        .args([
            "-std=c11",
            "-O1",
            "-g",
            "-fno-omit-frame-pointer",
            "-fsanitize=address,undefined",
            "-Wall",
            "-Wextra",
            "-Werror",
        ])
        .arg(&driver_c)
        .arg(&fixture_c)
        .arg(&import_obj)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("build ASan/UBSan I3 host probe");
    assert!(
        link.status.success(),
        "I3 ASan/UBSan host probe link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe)
        .env("ASAN_OPTIONS", "detect_leaks=0:halt_on_error=1")
        .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
        .output()
        .expect("run ASan/UBSan I3 host probe");
    assert_eq!(
        run.status.code(),
        Some(0),
        "I3 ASan/UBSan host probe failed:\nstderr={}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "i3_asan_ubsan_host ok"
    );
}

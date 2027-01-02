//! End-to-end tests for the I2 private backend C-import prototype:
//! - Borrowed `const T *` read and `T *` in-place write-back
//! - Explicit C string (`const char *`) input and opaque pointer return
//! - Opaque `void *` / `const void *` buffer copy (`c_i2_copy_opaque`)
//! - Captureless callback paired with explicit `void *user_data` (J22 Rule #3)
//! - Cross-target LLVM IR signature verification.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::c_abi::{CScalarType, CTarget};

use super::c_import_i2::{
    CImportI2Error, CImportI2Fn, CImportI2Param, CImportI2Return, emit_c_import_i2_ir,
    emit_c_import_i2_object, validate_i2_imports,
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
            "koven-c-import-i2-{prefix}-{}-{nanos}-{id}",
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

fn sample_i2_fns() -> Vec<CImportI2Fn> {
    vec![
        CImportI2Fn {
            symbol_name: "c_i2_read_i32".to_owned(),
            params: vec![CImportI2Param::ConstScalarPtr(CScalarType::Int32)],
            ret: CImportI2Return::Scalar(CScalarType::Int32),
        },
        CImportI2Fn {
            symbol_name: "c_i2_inc_inplace".to_owned(),
            params: vec![
                CImportI2Param::MutScalarPtr(CScalarType::Int32),
                CImportI2Param::Scalar(CScalarType::Int8),
            ],
            ret: CImportI2Return::Void,
        },
        CImportI2Fn {
            symbol_name: "c_i2_cstr_len".to_owned(),
            params: vec![CImportI2Param::ConstCString],
            ret: CImportI2Return::Scalar(CScalarType::Uint64),
        },
        CImportI2Fn {
            symbol_name: "c_i2_static_greeting".to_owned(),
            params: vec![],
            ret: CImportI2Return::OpaquePtr,
        },
        CImportI2Fn {
            symbol_name: "c_i2_copy_opaque".to_owned(),
            params: vec![
                CImportI2Param::OpaqueMutPtr,
                CImportI2Param::OpaqueConstPtr,
                CImportI2Param::Scalar(CScalarType::Uint64),
            ],
            ret: CImportI2Return::OpaquePtr,
        },
        CImportI2Fn {
            symbol_name: "c_i2_apply_cb".to_owned(),
            params: vec![
                CImportI2Param::Scalar(CScalarType::Int32),
                CImportI2Param::CallbackWithUserData,
            ],
            ret: CImportI2Return::Scalar(CScalarType::Int32),
        },
        CImportI2Fn {
            symbol_name: "c_i2_check_flag".to_owned(),
            params: vec![
                CImportI2Param::ConstScalarPtr(CScalarType::Int32),
                CImportI2Param::Scalar(CScalarType::Uint8),
            ],
            ret: CImportI2Return::Scalar(CScalarType::Bool),
        },
    ]
}

#[test]
fn i2_validator_and_cross_target_ir_enforce_callback_pair_and_scalar_attrs() {
    assert_eq!(validate_i2_imports(&[]), Err(CImportI2Error::EmptyImports));
    let dup = CImportI2Fn {
        symbol_name: "c_dup".to_owned(),
        params: vec![],
        ret: CImportI2Return::Void,
    };
    assert_eq!(
        validate_i2_imports(&[dup.clone(), dup]),
        Err(CImportI2Error::DuplicateSymbol("c_dup".to_owned()))
    );
    assert!(matches!(
        validate_i2_imports(&[CImportI2Fn {
            symbol_name: "malloc".to_owned(),
            params: vec![],
            ret: CImportI2Return::Void,
        }]),
        Err(CImportI2Error::InvalidSymbol { .. })
    ));

    let fns = sample_i2_fns();
    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        let ir = emit_c_import_i2_ir(target, &fns).expect("emit I2 IR");
        assert!(
            ir.contains(&format!("target triple = \"{}\"", target.triple())),
            "missing triple for {target:?}:\n{ir}"
        );
        for expected in [
            "declare i32 @c_i2_read_i32(ptr)",
            "call i32 @c_i2_read_i32(ptr",
            "declare void @c_i2_inc_inplace(ptr, i8 signext)",
            "call void @c_i2_inc_inplace(ptr",
            "i8 signext %1)",
            "declare i64 @c_i2_cstr_len(ptr)",
            "declare ptr @c_i2_static_greeting()",
            "declare ptr @c_i2_copy_opaque(ptr, ptr, i64)",
            "declare i32 @c_i2_apply_cb(i32, ptr, ptr)",
            "declare zeroext i1 @c_i2_check_flag(ptr, i8 zeroext)",
            "call zeroext i1 @c_i2_check_flag(ptr",
            "i8 zeroext %1)",
        ] {
            assert!(
                ir.contains(expected),
                "target {target:?} IR missing `{expected}`:\n{ir}"
            );
        }
    }
}

#[test]
fn i2_end_to_end_borrowed_ptrs_cstring_and_callback_with_user_data() {
    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("e2e");
    let import_obj = dir.path().join("i2.o");
    emit_c_import_i2_object(target, &sample_i2_fns(), &import_obj).expect("emit I2 object");

    let fixture_c = dir.path().join("fixture.c");
    fs::write(
        &fixture_c,
        r#"
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

int32_t c_i2_read_i32(const int32_t *p) { return p ? *p : -999; }
void c_i2_inc_inplace(int32_t *p, int8_t delta) { if (p) *p += (int32_t)delta; }
uint64_t c_i2_cstr_len(const char *s) { return s ? (uint64_t)strlen(s) : 0u; }
const void *c_i2_static_greeting(void) { return "koven-i2"; }
void *c_i2_copy_opaque(void *dst, const void *src, uint64_t n) {
    return (dst && src) ? memcpy(dst, src, (size_t)n) : NULL;
}

typedef int32_t (*cb_fn)(int32_t, void *);
int32_t c_i2_apply_cb(int32_t x, cb_fn fn, void *user_data) {
    return fn(x, user_data);
}
bool c_i2_check_flag(const int32_t *p, uint8_t mask) {
    return p != NULL && (((uint32_t)*p & (uint32_t)mask) == (uint32_t)mask);
}
"#,
    )
    .expect("write fixture.c");

    let fixture_obj = dir.path().join("fixture.o");
    let cc_fix = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror", "-c"])
        .arg(&fixture_c)
        .arg("-o")
        .arg(&fixture_obj)
        .output()
        .expect("compile fixture.c");
    assert!(
        cc_fix.status.success(),
        "fixture compile failed:\n{}",
        String::from_utf8_lossy(&cc_fix.stderr)
    );

    let driver_c = dir.path().join("driver.c");
    fs::write(
        &driver_c,
        r#"
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

extern int32_t koven_i2_call_c_i2_read_i32(const int32_t *p);
extern void koven_i2_call_c_i2_inc_inplace(int32_t *p, int8_t delta);
extern uint64_t koven_i2_call_c_i2_cstr_len(const char *s);
extern const void *koven_i2_call_c_i2_static_greeting(void);
extern void *koven_i2_call_c_i2_copy_opaque(void *dst, const void *src, uint64_t n);
extern int32_t koven_i2_call_c_i2_apply_cb(int32_t x, int32_t (*fn)(int32_t, void *), void *ud);
extern bool koven_i2_call_c_i2_check_flag(const int32_t *p, uint8_t mask);

static int32_t add_bias(int32_t x, void *ud) {
    return x + *(const int32_t *)ud;
}

int main(void) {
    int32_t val = 100;
    if (koven_i2_call_c_i2_read_i32(&val) != 100) return 1;
    koven_i2_call_c_i2_inc_inplace(&val, -8);
    if (val != 92) return 2;
    if (koven_i2_call_c_i2_cstr_len("hello") != 5u) return 3;
    if (koven_i2_call_c_i2_cstr_len(NULL) != 0u) return 4;
    const char *g = (const char *)koven_i2_call_c_i2_static_greeting();
    if (strcmp(g, "koven-i2") != 0) return 5;
    char buf[16] = {0};
    void *copied = koven_i2_call_c_i2_copy_opaque(buf, g, 9u);
    if (copied != buf || strcmp(buf, "koven-i2") != 0) return 6;
    int32_t bias = 12;
    if (koven_i2_call_c_i2_apply_cb(30, add_bias, &bias) != 42) return 7;
    int32_t flags = 0xD0;
    if (!koven_i2_call_c_i2_check_flag(&flags, 0xC0u)) return 8;
    if (koven_i2_call_c_i2_check_flag(&flags, 0x20u)) return 9;
    if (koven_i2_call_c_i2_check_flag(NULL, 0x00u)) return 10;
    printf("i2_c_import ok\n");
    return 0;
}
"#,
    )
    .expect("write driver.c");

    let exe = dir.path().join("driver");
    let link = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror"])
        .arg(&driver_c)
        .arg(&import_obj)
        .arg(&fixture_obj)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("link I2 driver");
    assert!(
        link.status.success(),
        "I2 link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe).output().expect("run I2 driver");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "i2_c_import ok"
    );
}

//! Tests for the I3 unified C-import backend prototype:
//! - Pre-emit plan validation (explicit pointer return ownership, release symbol, J22 #2 retention)
//! - Cross-target call-site `signext`/`zeroext` verification on actual LLVM `call` instructions
//! - End-to-end C11 owned buffer allocation/release & NUL-terminated status string output buffer.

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
    CImportI3Error, CImportI3FnPlan, CImportI3ParamSpec, CImportI3ReturnOwnership,
    emit_c_import_i3_ir, emit_c_import_i3_object, validate_i3_plan,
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
            "koven-c-import-i3-{prefix}-{}-{nanos}-{id}",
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

fn sample_i3_plans() -> Vec<CImportI3FnPlan> {
    vec![
        CImportI3FnPlan {
            symbol_name: "c_i3_alloc_greeting".to_owned(),
            params: vec![CImportI3ParamSpec::scalar(CScalarType::Uint8)],
            ret: CImportI2Return::OpaquePtr,
            ret_ownership: CImportI3ReturnOwnership::OwnedByCAllocator {
                release_symbol: "c_i3_release_buf".to_owned(),
            },
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_release_buf".to_owned(),
            params: vec![CImportI3ParamSpec::borrowed_ptr(
                CImportI2Param::OpaqueMutPtr,
                true,
            )],
            ret: CImportI2Return::Void,
            ret_ownership: CImportI3ReturnOwnership::None,
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_static_label".to_owned(),
            params: vec![],
            ret: CImportI2Return::OpaquePtr,
            ret_ownership: CImportI3ReturnOwnership::Borrowed,
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_format_status".to_owned(),
            params: vec![
                CImportI3ParamSpec::scalar(CScalarType::Int32),
                CImportI3ParamSpec::borrowed_ptr(CImportI2Param::OpaqueMutPtr, false),
                CImportI3ParamSpec::scalar(CScalarType::Uint64),
                CImportI3ParamSpec::borrowed_ptr(
                    CImportI2Param::MutScalarPtr(CScalarType::Uint64),
                    false,
                ),
            ],
            ret: CImportI2Return::Scalar(CScalarType::Bool),
            ret_ownership: CImportI3ReturnOwnership::None,
        },
    ]
}

#[test]
fn i3_plan_gate_rejects_invalid_ownership_retention_and_nullability_before_emit() {
    let target = CTarget::host().expect("supported host");

    assert_eq!(validate_i3_plan(&[]), Err(CImportI3Error::EmptyImports));

    let dup = CImportI3FnPlan {
        symbol_name: "c_i3_dup".to_owned(),
        params: vec![],
        ret: CImportI2Return::Void,
        ret_ownership: CImportI3ReturnOwnership::None,
    };
    assert_eq!(
        validate_i3_plan(&[dup.clone(), dup]),
        Err(CImportI3Error::DuplicateSymbol("c_i3_dup".to_owned()))
    );

    // Nullability flag on scalar parameter is rejected.
    let bad_null = vec![CImportI3FnPlan {
        symbol_name: "c_i3_bad_null".to_owned(),
        params: vec![CImportI3ParamSpec {
            kind: CImportI2Param::Scalar(CScalarType::Int32),
            nullable: true,
            retained_after_call: false,
            explicit_raw_ptr: false,
        }],
        ret: CImportI2Return::Void,
        ret_ownership: CImportI3ReturnOwnership::None,
    }];
    assert_eq!(
        validate_i3_plan(&bad_null),
        Err(CImportI3Error::NullabilityOnScalar {
            symbol: "c_i3_bad_null".to_owned(),
            index: 0
        })
    );
    assert!(emit_c_import_i3_ir(target, &bad_null).is_err());

    // J22 Rule #2: retained borrowed pointer without explicit RawPtr is rejected before emit.
    let bad_retain = vec![CImportI3FnPlan {
        symbol_name: "c_i3_bad_retain".to_owned(),
        params: vec![CImportI3ParamSpec {
            kind: CImportI2Param::OpaqueConstPtr,
            nullable: false,
            retained_after_call: true,
            explicit_raw_ptr: false,
        }],
        ret: CImportI2Return::Void,
        ret_ownership: CImportI3ReturnOwnership::None,
    }];
    assert_eq!(
        validate_i3_plan(&bad_retain),
        Err(CImportI3Error::RetainedWithoutRawPtr {
            symbol: "c_i3_bad_retain".to_owned(),
            index: 0
        })
    );
    assert!(emit_c_import_i3_ir(target, &bad_retain).is_err());

    // Pointer return with `None` ownership is rejected.
    let bad_own = vec![CImportI3FnPlan {
        symbol_name: "c_i3_bad_own".to_owned(),
        params: vec![],
        ret: CImportI2Return::OpaquePtr,
        ret_ownership: CImportI3ReturnOwnership::None,
    }];
    assert_eq!(
        validate_i3_plan(&bad_own),
        Err(CImportI3Error::OwnershipMismatch {
            symbol: "c_i3_bad_own".to_owned()
        })
    );

    // Owned return missing release symbol in plan is rejected.
    let missing_rel = vec![CImportI3FnPlan {
        symbol_name: "c_i3_missing_rel".to_owned(),
        params: vec![],
        ret: CImportI2Return::OpaquePtr,
        ret_ownership: CImportI3ReturnOwnership::OwnedByCAllocator {
            release_symbol: "c_i3_nonexistent_free".to_owned(),
        },
    }];
    assert_eq!(
        validate_i3_plan(&missing_rel),
        Err(CImportI3Error::MissingReleaseSymbol {
            symbol: "c_i3_missing_rel".to_owned(),
            release_symbol: "c_i3_nonexistent_free".to_owned(),
        })
    );
    assert!(emit_c_import_i3_ir(target, &missing_rel).is_err());

    // Release symbol with wrong signature is rejected.
    let bad_rel_sig = vec![
        CImportI3FnPlan {
            symbol_name: "c_i3_alloc".to_owned(),
            params: vec![],
            ret: CImportI2Return::OpaquePtr,
            ret_ownership: CImportI3ReturnOwnership::OwnedByCAllocator {
                release_symbol: "c_i3_bad_free".to_owned(),
            },
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_bad_free".to_owned(),
            params: vec![CImportI3ParamSpec::scalar(CScalarType::Int32)],
            ret: CImportI2Return::Void,
            ret_ownership: CImportI3ReturnOwnership::None,
        },
    ];
    assert_eq!(
        validate_i3_plan(&bad_rel_sig),
        Err(CImportI3Error::InvalidReleaseSignature {
            symbol: "c_i3_alloc".to_owned(),
            release_symbol: "c_i3_bad_free".to_owned(),
        })
    );

    // Explicit `raw_ptr` flag on scalar parameter is rejected.
    let bad_raw_scalar = vec![CImportI3FnPlan {
        symbol_name: "c_i3_bad_raw_scalar".to_owned(),
        params: vec![CImportI3ParamSpec {
            kind: CImportI2Param::Scalar(CScalarType::Int32),
            nullable: false,
            retained_after_call: false,
            explicit_raw_ptr: true,
        }],
        ret: CImportI2Return::Void,
        ret_ownership: CImportI3ReturnOwnership::None,
    }];
    assert_eq!(
        validate_i3_plan(&bad_raw_scalar),
        Err(CImportI3Error::RawPtrOnScalar {
            symbol: "c_i3_bad_raw_scalar".to_owned(),
            index: 0,
        })
    );
    assert!(emit_c_import_i3_ir(target, &bad_raw_scalar).is_err());

    // Symbols colliding with the reserved shim prefix `koven_i3_call_` are rejected.
    let shim_collision = vec![CImportI3FnPlan {
        symbol_name: "koven_i3_call_foo".to_owned(),
        params: vec![],
        ret: CImportI2Return::Void,
        ret_ownership: CImportI3ReturnOwnership::None,
    }];
    assert!(matches!(
        validate_i3_plan(&shim_collision),
        Err(CImportI3Error::InvalidSymbol { ref symbol, .. }) if symbol == "koven_i3_call_foo"
    ));
    assert!(emit_c_import_i3_ir(target, &shim_collision).is_err());

    // Object emission must reject a non-host target to avoid ABI mismatch.
    let other_target = match target {
        CTarget::X86_64LinuxGnu => CTarget::Aarch64AppleDarwin,
        CTarget::Aarch64AppleDarwin => CTarget::X86_64LinuxGnu,
    };
    let dir = TempDir::create("wrong-target");
    assert!(
        emit_c_import_i3_object(other_target, &sample_i3_plans(), &dir.path().join("bad.o"))
            .is_err()
    );
}

#[test]
fn i3_cross_target_ir_verifies_call_site_attrs_and_release_symbol() {
    let mut plans = sample_i3_plans();
    plans.push(CImportI3FnPlan {
        symbol_name: "c_i3_narrow_signext".to_owned(),
        params: vec![CImportI3ParamSpec::scalar(CScalarType::Int8)],
        ret: CImportI2Return::Scalar(CScalarType::Int16),
        ret_ownership: CImportI3ReturnOwnership::None,
    });
    // Positive coverage for J22 Rule #2: non-releaser retained pointer with explicit RawPtr.
    plans.push(CImportI3FnPlan {
        symbol_name: "c_i3_register_retained".to_owned(),
        params: vec![CImportI3ParamSpec {
            kind: CImportI2Param::OpaqueConstPtr,
            nullable: false,
            retained_after_call: true,
            explicit_raw_ptr: true,
        }],
        ret: CImportI2Return::Void,
        ret_ownership: CImportI3ReturnOwnership::None,
    });
    assert_eq!(validate_i3_plan(&plans), Ok(()));
    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        let ir = emit_c_import_i3_ir(target, &plans).expect("emit I3 IR");
        assert!(
            ir.contains(&format!("target triple = \"{}\"", target.triple())),
            "missing triple for {target:?}:\n{ir}"
        );
        for expected in [
            "declare ptr @c_i3_alloc_greeting(i8 zeroext)",
            "call ptr @c_i3_alloc_greeting(i8 zeroext %0)",
            "declare void @c_i3_release_buf(ptr)",
            "call void @c_i3_release_buf(ptr %0)",
            "declare ptr @c_i3_static_label()",
            "call ptr @c_i3_static_label()",
            "declare zeroext i1 @c_i3_format_status(i32, ptr, i64, ptr)",
            "call zeroext i1 @c_i3_format_status(i32 %0, ptr %1, i64 %2, ptr %3)",
            "declare signext i16 @c_i3_narrow_signext(i8 signext)",
            "call signext i16 @c_i3_narrow_signext(i8 signext %0)",
            "declare void @c_i3_register_retained(ptr)",
            "call void @c_i3_register_retained(ptr %0)",
        ] {
            assert!(
                ir.contains(expected),
                "target {target:?} IR missing `{expected}`:\n{ir}"
            );
        }
    }
}

#[test]
fn i3_end_to_end_owned_c_buffer_create_and_explicit_release() {
    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("owned-buf");
    let import_obj = dir.path().join("i3.o");
    emit_c_import_i3_object(target, &sample_i3_plans(), &import_obj).expect("emit I3 object");

    let fixture_c = dir.path().join("i3_fixture.c");
    fs::write(
        &fixture_c,
        r#"
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

void *c_i3_alloc_greeting(uint8_t upper) {
    const char *src = upper ? "KOVEN-I3" : "koven-i3";
    size_t n = strlen(src) + 1u;
    char *buf = (char *)malloc(n);
    if (!buf) return NULL;
    memcpy(buf, src, n);
    return buf;
}

void c_i3_release_buf(void *ptr) {
    free(ptr);
}

const void *c_i3_static_label(void) {
    return "i3-borrowed";
}

bool c_i3_format_status(int32_t code, void *out_raw, uint64_t cap, uint64_t *out_len) {
    if (!out_raw || !out_len || cap == 0u) return false;
    char *out = (char *)out_raw;
    int written = snprintf(out, (size_t)cap, "status=%d", code);
    if (written < 0) return false;
    if ((uint64_t)written >= cap) {
        *out_len = cap - 1u;
        return false;
    }
    *out_len = (uint64_t)written;
    return true;
}
"#,
    )
    .expect("write i3_fixture.c");

    let fixture_obj = dir.path().join("i3_fixture.o");
    let cc_fix = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror", "-c"])
        .arg(&fixture_c)
        .arg("-o")
        .arg(&fixture_obj)
        .output()
        .expect("compile i3 fixture");
    assert!(
        cc_fix.status.success(),
        "i3 fixture compile failed:\n{}",
        String::from_utf8_lossy(&cc_fix.stderr)
    );

    let driver_c = dir.path().join("i3_driver.c");
    fs::write(
        &driver_c,
        r#"
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

extern void *koven_i3_call_c_i3_alloc_greeting(uint8_t upper);
extern void koven_i3_call_c_i3_release_buf(void *ptr);
extern const void *koven_i3_call_c_i3_static_label(void);
extern bool koven_i3_call_c_i3_format_status(int32_t code, void *out_raw, uint64_t cap, uint64_t *out_len);

int main(void) {
    const char *label = (const char *)koven_i3_call_c_i3_static_label();
    if (!label || strcmp(label, "i3-borrowed") != 0) return 7;

    char *hi = (char *)koven_i3_call_c_i3_alloc_greeting(1u);
    if (!hi || strcmp(hi, "KOVEN-I3") != 0) return 1;
    koven_i3_call_c_i3_release_buf(hi);

    char *lo = (char *)koven_i3_call_c_i3_alloc_greeting(0u);
    if (!lo || strcmp(lo, "koven-i3") != 0) return 2;
    koven_i3_call_c_i3_release_buf(lo);
    koven_i3_call_c_i3_release_buf(NULL);

    char out[16] = {0};
    uint64_t out_len = 0;
    if (!koven_i3_call_c_i3_format_status(200, out, sizeof(out), &out_len)) return 3;
    if (out_len != 10u || strcmp(out, "status=200") != 0) return 4;

    char tiny[6] = {'X', 'X', 'X', 'X', 'X', 'X'};
    if (koven_i3_call_c_i3_format_status(200, tiny, sizeof(tiny), &out_len)) return 5;
    if (out_len != 5u || tiny[5] != '\0' || strcmp(tiny, "statu") != 0) return 6;

    printf("i3_c_import ok\n");
    return 0;
}
"#,
    )
    .expect("write i3_driver.c");

    let exe = dir.path().join("i3_driver");
    let link = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror"])
        .arg(&driver_c)
        .arg(&import_obj)
        .arg(&fixture_obj)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("link i3 driver");
    assert!(
        link.status.success(),
        "i3 link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe).output().expect("run i3 driver");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "i3_c_import ok"
    );
}

//! I3 Round-5 tests:
//! - Shared-library (`.dylib`/`.so` + `-Wl,-rpath`) `OwnedByCAllocator` handle round-trip from independent cwd
//! - Pre-emit plan rejection for reserved release symbols, non-void release returns, and owned scalar returns.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::c_abi::{CLinkInput, CScalarType, CTarget, render_c_import_linker_args};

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
            "koven-c-import-i3-shared-{prefix}-{}-{nanos}-{id}",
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
fn i3_plan_gate_rejects_invalid_release_symbol_and_scalar_owned_return() {
    let target = CTarget::host().expect("supported host");

    // OwnedByCAllocator on a scalar return must be rejected before IR emission.
    let owned_scalar = vec![CImportI3FnPlan {
        symbol_name: "c_i3_bad_scalar_own".to_owned(),
        params: vec![],
        ret: CImportI2Return::Scalar(CScalarType::Int64),
        ret_ownership: CImportI3ReturnOwnership::OwnedByCAllocator {
            release_symbol: "c_i3_free_unused".to_owned(),
        },
    }];
    assert_eq!(
        validate_i3_plan(&owned_scalar),
        Err(CImportI3Error::OwnershipMismatch {
            symbol: "c_i3_bad_scalar_own".to_owned(),
        })
    );
    assert!(emit_c_import_i3_ir(target, &owned_scalar).is_err());

    // Reserved libc symbol (`free`) as explicit release symbol must be rejected.
    let reserved_rel = vec![CImportI3FnPlan {
        symbol_name: "c_i3_alloc_reserved".to_owned(),
        params: vec![],
        ret: CImportI2Return::OpaquePtr,
        ret_ownership: CImportI3ReturnOwnership::OwnedByCAllocator {
            release_symbol: "free".to_owned(),
        },
    }];
    assert!(matches!(
        validate_i3_plan(&reserved_rel),
        Err(CImportI3Error::InvalidSymbol { ref symbol, .. }) if symbol == "free"
    ));
    assert!(emit_c_import_i3_ir(target, &reserved_rel).is_err());

    // Release symbol returning non-void must be rejected.
    let non_void_rel = vec![
        CImportI3FnPlan {
            symbol_name: "c_i3_alloc_nv".to_owned(),
            params: vec![],
            ret: CImportI2Return::OpaquePtr,
            ret_ownership: CImportI3ReturnOwnership::OwnedByCAllocator {
                release_symbol: "c_i3_free_nv".to_owned(),
            },
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_free_nv".to_owned(),
            params: vec![CImportI3ParamSpec::borrowed_ptr(
                CImportI2Param::OpaqueMutPtr,
                true,
            )],
            ret: CImportI2Return::Scalar(CScalarType::Int32),
            ret_ownership: CImportI3ReturnOwnership::None,
        },
    ];
    assert_eq!(
        validate_i3_plan(&non_void_rel),
        Err(CImportI3Error::InvalidReleaseSignature {
            symbol: "c_i3_alloc_nv".to_owned(),
            release_symbol: "c_i3_free_nv".to_owned(),
        })
    );
    assert!(emit_c_import_i3_ir(target, &non_void_rel).is_err());
}

#[test]
fn i3_shared_library_owned_handle_and_explicit_release() {
    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("dyn-owned");
    let lib_dir = dir.path().join("lib");
    let run_dir = dir.path().join("run");
    fs::create_dir_all(&lib_dir).expect("create lib_dir");
    fs::create_dir_all(&run_dir).expect("create run_dir");

    let plans = vec![
        CImportI3FnPlan {
            symbol_name: "c_i3_dyn_handle_new".to_owned(),
            params: vec![CImportI3ParamSpec::scalar(CScalarType::Int32)],
            ret: CImportI2Return::OpaquePtr,
            ret_ownership: CImportI3ReturnOwnership::OwnedByCAllocator {
                release_symbol: "c_i3_dyn_handle_free".to_owned(),
            },
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_dyn_handle_bump".to_owned(),
            params: vec![
                CImportI3ParamSpec::borrowed_ptr(CImportI2Param::OpaqueMutPtr, true),
                CImportI3ParamSpec::scalar(CScalarType::Int32),
            ],
            ret: CImportI2Return::Scalar(CScalarType::Int32),
            ret_ownership: CImportI3ReturnOwnership::None,
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_dyn_handle_free".to_owned(),
            params: vec![CImportI3ParamSpec::borrowed_ptr(
                CImportI2Param::OpaqueMutPtr,
                true,
            )],
            ret: CImportI2Return::Void,
            ret_ownership: CImportI3ReturnOwnership::None,
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_dyn_handle_live".to_owned(),
            params: vec![],
            ret: CImportI2Return::Scalar(CScalarType::Int32),
            ret_ownership: CImportI3ReturnOwnership::None,
        },
    ];
    let import_obj = dir.path().join("i3_dyn_owned.o");
    emit_c_import_i3_object(target, &plans, &import_obj).expect("emit I3 dyn owned object");

    let shared_ext = match target {
        CTarget::X86_64LinuxGnu => "so",
        CTarget::Aarch64AppleDarwin => "dylib",
    };
    let shared_lib = lib_dir.join(format!("libkoven_i3_owned.{shared_ext}"));
    let fixture_c = dir.path().join("dyn_owned_fixture.c");
    fs::write(
        &fixture_c,
        r#"
#include <stdint.h>
#include <stdlib.h>

typedef struct {
    int32_t value;
} DynHandle;

static int32_t g_dyn_live = 0;

void *c_i3_dyn_handle_new(int32_t init) {
    DynHandle *h = (DynHandle *)malloc(sizeof(DynHandle));
    if (!h) return NULL;
    h->value = init;
    g_dyn_live += 1;
    return h;
}

int32_t c_i3_dyn_handle_bump(void *raw, int32_t delta) {
    if (!raw) return -1;
    DynHandle *h = (DynHandle *)raw;
    h->value += delta;
    return h->value;
}

void c_i3_dyn_handle_free(void *raw) {
    if (!raw) return;
    free(raw);
    g_dyn_live -= 1;
}

int32_t c_i3_dyn_handle_live(void) {
    return g_dyn_live;
}
"#,
    )
    .expect("write dyn_owned_fixture.c");

    let cc_dyn = Command::new("cc")
        .args([
            "-std=c11", "-O1", "-fPIC", "-shared", "-Wall", "-Wextra", "-Werror",
        ])
        .arg(&fixture_c)
        .arg("-o")
        .arg(&shared_lib)
        .output()
        .expect("build I3 shared library");
    assert!(
        cc_dyn.status.success(),
        "I3 shared library build failed:\n{}",
        String::from_utf8_lossy(&cc_dyn.stderr)
    );

    let link_args = render_c_import_linker_args(
        target,
        &[CLinkInput::shared_library(Some(target), &shared_lib)],
    )
    .expect("render shared library linker args");

    let driver_c = dir.path().join("dyn_owned_driver.c");
    fs::write(
        &driver_c,
        r#"
#include <stdint.h>
#include <stdio.h>

extern void *koven_i3_call_c_i3_dyn_handle_new(int32_t init);
extern int32_t koven_i3_call_c_i3_dyn_handle_bump(void *raw, int32_t delta);
extern void koven_i3_call_c_i3_dyn_handle_free(void *raw);
extern int32_t koven_i3_call_c_i3_dyn_handle_live(void);

int main(void) {
    if (koven_i3_call_c_i3_dyn_handle_live() != 0) return 1;
    void *h = koven_i3_call_c_i3_dyn_handle_new(100);
    if (!h) return 2;
    if (koven_i3_call_c_i3_dyn_handle_live() != 1) return 3;
    if (koven_i3_call_c_i3_dyn_handle_bump(h, -58) != 42) return 4;
    if (koven_i3_call_c_i3_dyn_handle_bump(NULL, 1) != -1) return 5;
    koven_i3_call_c_i3_dyn_handle_free(NULL);
    koven_i3_call_c_i3_dyn_handle_free(h);
    if (koven_i3_call_c_i3_dyn_handle_live() != 0) return 6;
    printf("i3_dyn_owned ok\n");
    return 0;
}
"#,
    )
    .expect("write dyn_owned_driver.c");

    let exe = run_dir.join("dyn_owned_driver");
    let link = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror"])
        .arg(&driver_c)
        .arg(&import_obj)
        .args(&link_args)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("link I3 dyn owned driver");
    assert!(
        link.status.success(),
        "I3 dyn owned link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe)
        .current_dir(&run_dir)
        .output()
        .expect("run I3 dyn owned driver");
    assert_eq!(
        run.status.code(),
        Some(0),
        "I3 dyn owned driver failed:\nstderr={}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "i3_dyn_owned ok"
    );
}

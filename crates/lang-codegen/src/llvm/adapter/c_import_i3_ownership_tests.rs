//! I3 Round-6 tests:
//! - Multi-allocator disjoint `OwnedByCAllocator` release pairs inside a single I3 module
//! - Pre-emit gate rejections for `OpaqueConstPtr` releasers, multi-param releasers, and self-releasing plans.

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
            "koven-c-import-i3-own-{prefix}-{}-{nanos}-{id}",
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
fn i3_plan_gate_rejects_const_and_multi_param_releasers() {
    let target = CTarget::host().expect("supported host");

    // Releaser accepting `const void *` instead of mutable `void *` must be rejected.
    let const_rel = vec![
        CImportI3FnPlan {
            symbol_name: "c_i3_alloc_const_rel".to_owned(),
            params: vec![],
            ret: CImportI2Return::OpaquePtr,
            ret_ownership: CImportI3ReturnOwnership::OwnedByCAllocator {
                release_symbol: "c_i3_free_const".to_owned(),
            },
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_free_const".to_owned(),
            params: vec![CImportI3ParamSpec::borrowed_ptr(
                CImportI2Param::OpaqueConstPtr,
                true,
            )],
            ret: CImportI2Return::Void,
            ret_ownership: CImportI3ReturnOwnership::None,
        },
    ];
    assert_eq!(
        validate_i3_plan(&const_rel),
        Err(CImportI3Error::InvalidReleaseSignature {
            symbol: "c_i3_alloc_const_rel".to_owned(),
            release_symbol: "c_i3_free_const".to_owned(),
        })
    );
    assert!(emit_c_import_i3_ir(target, &const_rel).is_err());

    // Releaser taking extra parameters must be rejected.
    let multi_param_rel = vec![
        CImportI3FnPlan {
            symbol_name: "c_i3_alloc_mp_rel".to_owned(),
            params: vec![],
            ret: CImportI2Return::OpaquePtr,
            ret_ownership: CImportI3ReturnOwnership::OwnedByCAllocator {
                release_symbol: "c_i3_free_mp".to_owned(),
            },
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_free_mp".to_owned(),
            params: vec![
                CImportI3ParamSpec::borrowed_ptr(CImportI2Param::OpaqueMutPtr, true),
                CImportI3ParamSpec::scalar(CScalarType::Int32),
            ],
            ret: CImportI2Return::Void,
            ret_ownership: CImportI3ReturnOwnership::None,
        },
    ];
    assert_eq!(
        validate_i3_plan(&multi_param_rel),
        Err(CImportI3Error::InvalidReleaseSignature {
            symbol: "c_i3_alloc_mp_rel".to_owned(),
            release_symbol: "c_i3_free_mp".to_owned(),
        })
    );
    assert!(emit_c_import_i3_ir(target, &multi_param_rel).is_err());

    // Allocator naming itself as its own release symbol must be rejected (non-void return).
    let self_rel = vec![CImportI3FnPlan {
        symbol_name: "c_i3_self_rel".to_owned(),
        params: vec![],
        ret: CImportI2Return::OpaquePtr,
        ret_ownership: CImportI3ReturnOwnership::OwnedByCAllocator {
            release_symbol: "c_i3_self_rel".to_owned(),
        },
    }];
    assert_eq!(
        validate_i3_plan(&self_rel),
        Err(CImportI3Error::InvalidReleaseSignature {
            symbol: "c_i3_self_rel".to_owned(),
            release_symbol: "c_i3_self_rel".to_owned(),
        })
    );
    assert!(emit_c_import_i3_ir(target, &self_rel).is_err());

    // Releaser claiming to retain its freed pointer after call must be rejected (UAF contract).
    let retaining_rel = vec![
        CImportI3FnPlan {
            symbol_name: "c_i3_alloc_ret_rel".to_owned(),
            params: vec![],
            ret: CImportI2Return::OpaquePtr,
            ret_ownership: CImportI3ReturnOwnership::OwnedByCAllocator {
                release_symbol: "c_i3_free_retains".to_owned(),
            },
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_free_retains".to_owned(),
            params: vec![CImportI3ParamSpec {
                kind: CImportI2Param::OpaqueMutPtr,
                nullable: true,
                retained_after_call: true,
                explicit_raw_ptr: true,
            }],
            ret: CImportI2Return::Void,
            ret_ownership: CImportI3ReturnOwnership::None,
        },
    ];
    assert_eq!(
        validate_i3_plan(&retaining_rel),
        Err(CImportI3Error::InvalidReleaseSignature {
            symbol: "c_i3_alloc_ret_rel".to_owned(),
            release_symbol: "c_i3_free_retains".to_owned(),
        })
    );
    assert!(emit_c_import_i3_ir(target, &retaining_rel).is_err());
}

#[test]
fn i3_multi_allocator_distinct_release_symbols_end_to_end() {
    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("multi-pool");
    let import_obj = dir.path().join("i3_multi_pool.o");

    let plans = vec![
        CImportI3FnPlan {
            symbol_name: "c_i3_pool_a_new".to_owned(),
            params: vec![CImportI3ParamSpec::scalar(CScalarType::Int32)],
            ret: CImportI2Return::OpaquePtr,
            ret_ownership: CImportI3ReturnOwnership::OwnedByCAllocator {
                release_symbol: "c_i3_pool_a_free".to_owned(),
            },
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_pool_a_free".to_owned(),
            params: vec![CImportI3ParamSpec::borrowed_ptr(
                CImportI2Param::OpaqueMutPtr,
                true,
            )],
            ret: CImportI2Return::Void,
            ret_ownership: CImportI3ReturnOwnership::None,
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_pool_b_new".to_owned(),
            params: vec![CImportI3ParamSpec::scalar(CScalarType::Int32)],
            ret: CImportI2Return::OpaquePtr,
            ret_ownership: CImportI3ReturnOwnership::OwnedByCAllocator {
                release_symbol: "c_i3_pool_b_free".to_owned(),
            },
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_pool_b_free".to_owned(),
            params: vec![CImportI3ParamSpec::borrowed_ptr(
                CImportI2Param::OpaqueMutPtr,
                true,
            )],
            ret: CImportI2Return::Void,
            ret_ownership: CImportI3ReturnOwnership::None,
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_pool_live_a".to_owned(),
            params: vec![],
            ret: CImportI2Return::Scalar(CScalarType::Int32),
            ret_ownership: CImportI3ReturnOwnership::None,
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_pool_live_b".to_owned(),
            params: vec![],
            ret: CImportI2Return::Scalar(CScalarType::Int32),
            ret_ownership: CImportI3ReturnOwnership::None,
        },
    ];
    emit_c_import_i3_object(target, &plans, &import_obj).expect("emit I3 multi-pool object");

    let fixture_c = dir.path().join("multi_pool_fixture.c");
    fs::write(
        &fixture_c,
        r#"
#include <stdint.h>
#include <stdlib.h>

typedef struct {
    uint8_t tag;
    int32_t value;
} PoolNode;

static int32_t g_live_a = 0;
static int32_t g_live_b = 0;

void *c_i3_pool_a_new(int32_t value) {
    PoolNode *n = (PoolNode *)malloc(sizeof(PoolNode));
    if (!n) return NULL;
    n->tag = 0xA1u;
    n->value = value;
    g_live_a += 1;
    return n;
}

void c_i3_pool_a_free(void *raw) {
    if (!raw) return;
    PoolNode *n = (PoolNode *)raw;
    if (n->tag != 0xA1u) abort();
    free(n);
    g_live_a -= 1;
}

void *c_i3_pool_b_new(int32_t value) {
    PoolNode *n = (PoolNode *)malloc(sizeof(PoolNode));
    if (!n) return NULL;
    n->tag = 0xB2u;
    n->value = value;
    g_live_b += 1;
    return n;
}

void c_i3_pool_b_free(void *raw) {
    if (!raw) return;
    PoolNode *n = (PoolNode *)raw;
    if (n->tag != 0xB2u) abort();
    free(n);
    g_live_b -= 1;
}

int32_t c_i3_pool_live_a(void) { return g_live_a; }
int32_t c_i3_pool_live_b(void) { return g_live_b; }
"#,
    )
    .expect("write multi_pool_fixture.c");

    let fixture_obj = dir.path().join("multi_pool_fixture.o");
    let cc_fix = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror", "-c"])
        .arg(&fixture_c)
        .arg("-o")
        .arg(&fixture_obj)
        .output()
        .expect("compile multi-pool fixture");
    assert!(
        cc_fix.status.success(),
        "multi-pool fixture compile failed:\n{}",
        String::from_utf8_lossy(&cc_fix.stderr)
    );

    let driver_c = dir.path().join("multi_pool_driver.c");
    fs::write(
        &driver_c,
        r#"
#include <stdint.h>
#include <stdio.h>

extern void *koven_i3_call_c_i3_pool_a_new(int32_t value);
extern void koven_i3_call_c_i3_pool_a_free(void *raw);
extern void *koven_i3_call_c_i3_pool_b_new(int32_t value);
extern void koven_i3_call_c_i3_pool_b_free(void *raw);
extern int32_t koven_i3_call_c_i3_pool_live_a(void);
extern int32_t koven_i3_call_c_i3_pool_live_b(void);

int main(void) {
    void *a = koven_i3_call_c_i3_pool_a_new(10);
    void *b1 = koven_i3_call_c_i3_pool_b_new(20);
    void *b2 = koven_i3_call_c_i3_pool_b_new(30);
    if (!a || !b1 || !b2) return 1;
    if (koven_i3_call_c_i3_pool_live_a() != 1) return 2;
    if (koven_i3_call_c_i3_pool_live_b() != 2) return 3;
    koven_i3_call_c_i3_pool_a_free(a);
    koven_i3_call_c_i3_pool_b_free(b1);
    koven_i3_call_c_i3_pool_b_free(b2);
    koven_i3_call_c_i3_pool_a_free(NULL);
    koven_i3_call_c_i3_pool_b_free(NULL);
    if (koven_i3_call_c_i3_pool_live_a() != 0) return 4;
    if (koven_i3_call_c_i3_pool_live_b() != 0) return 5;
    printf("i3_multi_pool ok\n");
    return 0;
}
"#,
    )
    .expect("write multi_pool_driver.c");

    let exe = dir.path().join("multi_pool_driver");
    let link = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror"])
        .arg(&driver_c)
        .arg(&import_obj)
        .arg(&fixture_obj)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("link multi-pool driver");
    assert!(
        link.status.success(),
        "multi-pool link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe).output().expect("run multi-pool driver");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "i3_multi_pool ok"
    );
}

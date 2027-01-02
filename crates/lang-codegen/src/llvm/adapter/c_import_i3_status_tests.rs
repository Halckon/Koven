//! I3 Round-2 tests:
//! - Callback status-code error propagation (stops on first non-zero error without unwinding)
//! - Owned C buffer create/error/release lifecycle with live-allocation counter proving zero leaks.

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
            "koven-c-import-i3-status-{prefix}-{}-{nanos}-{id}",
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
fn i3_callback_status_code_error_propagation_without_unwinding() {
    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("cb-status");
    let import_obj = dir.path().join("i3_cb_status.o");

    let plans = vec![CImportI3FnPlan {
        symbol_name: "c_i3_for_each_checked".to_owned(),
        params: vec![
            CImportI3ParamSpec::borrowed_ptr(
                CImportI2Param::ConstScalarPtr(CScalarType::Int32),
                false,
            ),
            CImportI3ParamSpec::scalar(CScalarType::Uint64),
            CImportI3ParamSpec::borrowed_ptr(CImportI2Param::CallbackWithUserData, false),
        ],
        ret: CImportI2Return::Scalar(CScalarType::Int32),
        ret_ownership: CImportI3ReturnOwnership::None,
    }];
    emit_c_import_i3_object(target, &plans, &import_obj).expect("emit I3 cb-status object");

    let fixture_c = dir.path().join("cb_status_fixture.c");
    fs::write(
        &fixture_c,
        r#"
#include <stdint.h>

typedef int32_t (*item_cb)(int32_t value, void *user_data);

int32_t c_i3_for_each_checked(const int32_t *items, uint64_t len, item_cb cb, void *user_data) {
    if (!items || !cb) return -1;
    for (uint64_t i = 0; i < len; ++i) {
        int32_t status = cb(items[i], user_data);
        if (status != 0) {
            return status;
        }
    }
    return 0;
}
"#,
    )
    .expect("write cb_status_fixture.c");

    let fixture_obj = dir.path().join("cb_status_fixture.o");
    let cc_fix = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror", "-c"])
        .arg(&fixture_c)
        .arg("-o")
        .arg(&fixture_obj)
        .output()
        .expect("compile cb_status fixture");
    assert!(
        cc_fix.status.success(),
        "cb_status fixture compile failed:\n{}",
        String::from_utf8_lossy(&cc_fix.stderr)
    );

    let driver_c = dir.path().join("cb_status_driver.c");
    fs::write(
        &driver_c,
        r#"
#include <stdint.h>
#include <stdio.h>

typedef int32_t (*item_cb)(int32_t value, void *user_data);
extern int32_t koven_i3_call_c_i3_for_each_checked(
    const int32_t *items,
    uint64_t len,
    item_cb cb,
    void *user_data
);

typedef struct {
    int32_t sum;
    int32_t visited;
} Acc;

static int32_t accumulate_non_negative(int32_t value, void *user_data) {
    Acc *acc = (Acc *)user_data;
    if (value < 0) return -22;
    acc->sum += value;
    acc->visited += 1;
    return 0;
}

int main(void) {
    const int32_t ok_items[] = {3, 4, 5};
    Acc ok_acc = {0, 0};
    if (koven_i3_call_c_i3_for_each_checked(ok_items, 3u, accumulate_non_negative, &ok_acc) != 0) {
        return 1;
    }
    if (ok_acc.sum != 12 || ok_acc.visited != 3) return 2;

    const int32_t bad_items[] = {10, 20, -1, 99};
    Acc bad_acc = {0, 0};
    int32_t rc = koven_i3_call_c_i3_for_each_checked(bad_items, 4u, accumulate_non_negative, &bad_acc);
    if (rc != -22) return 3;
    if (bad_acc.sum != 30 || bad_acc.visited != 2) return 4;

    printf("i3_cb_status ok\n");
    return 0;
}
"#,
    )
    .expect("write cb_status_driver.c");

    let exe = dir.path().join("cb_status_driver");
    let link = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror"])
        .arg(&driver_c)
        .arg(&import_obj)
        .arg(&fixture_obj)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("link cb_status driver");
    assert!(
        link.status.success(),
        "cb_status link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe).output().expect("run cb_status driver");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "i3_cb_status ok"
    );
}

#[test]
fn i3_owned_buffer_null_and_error_code_lifecycle() {
    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("owned-lifecycle");
    let import_obj = dir.path().join("i3_lifecycle.o");

    let plans = vec![
        CImportI3FnPlan {
            symbol_name: "c_i3_alloc_checked".to_owned(),
            params: vec![CImportI3ParamSpec::scalar(CScalarType::Int32)],
            ret: CImportI2Return::OpaquePtr,
            ret_ownership: CImportI3ReturnOwnership::OwnedByCAllocator {
                release_symbol: "c_i3_free_checked".to_owned(),
            },
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_free_checked".to_owned(),
            params: vec![CImportI3ParamSpec::borrowed_ptr(
                CImportI2Param::OpaqueMutPtr,
                true,
            )],
            ret: CImportI2Return::Void,
            ret_ownership: CImportI3ReturnOwnership::None,
        },
        CImportI3FnPlan {
            symbol_name: "c_i3_live_count".to_owned(),
            params: vec![],
            ret: CImportI2Return::Scalar(CScalarType::Int32),
            ret_ownership: CImportI3ReturnOwnership::None,
        },
    ];
    emit_c_import_i3_object(target, &plans, &import_obj).expect("emit I3 lifecycle object");

    let fixture_c = dir.path().join("lifecycle_fixture.c");
    fs::write(
        &fixture_c,
        r#"
#include <stdint.h>
#include <stdlib.h>

static int32_t g_live = 0;

void *c_i3_alloc_checked(int32_t len) {
    if (len <= 0) return NULL;
    void *ptr = malloc((size_t)len);
    if (ptr) g_live += 1;
    return ptr;
}

void c_i3_free_checked(void *ptr) {
    if (!ptr) return;
    free(ptr);
    g_live -= 1;
}

int32_t c_i3_live_count(void) {
    return g_live;
}
"#,
    )
    .expect("write lifecycle_fixture.c");

    let fixture_obj = dir.path().join("lifecycle_fixture.o");
    let cc_fix = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror", "-c"])
        .arg(&fixture_c)
        .arg("-o")
        .arg(&fixture_obj)
        .output()
        .expect("compile lifecycle fixture");
    assert!(
        cc_fix.status.success(),
        "lifecycle fixture compile failed:\n{}",
        String::from_utf8_lossy(&cc_fix.stderr)
    );

    let driver_c = dir.path().join("lifecycle_driver.c");
    fs::write(
        &driver_c,
        r#"
#include <stdint.h>
#include <stdio.h>

extern void *koven_i3_call_c_i3_alloc_checked(int32_t len);
extern void koven_i3_call_c_i3_free_checked(void *ptr);
extern int32_t koven_i3_call_c_i3_live_count(void);

int main(void) {
    if (koven_i3_call_c_i3_live_count() != 0) return 1;

    // Invalid lengths return NULL without changing live count.
    if (koven_i3_call_c_i3_alloc_checked(0) != NULL) return 2;
    if (koven_i3_call_c_i3_alloc_checked(-16) != NULL) return 3;
    if (koven_i3_call_c_i3_live_count() != 0) return 4;

    void *a = koven_i3_call_c_i3_alloc_checked(32);
    void *b = koven_i3_call_c_i3_alloc_checked(64);
    if (!a || !b) return 5;
    if (koven_i3_call_c_i3_live_count() != 2) return 6;

    // Freeing NULL is a no-op; releasing both drops live count back to 0.
    koven_i3_call_c_i3_free_checked(NULL);
    if (koven_i3_call_c_i3_live_count() != 2) return 7;
    koven_i3_call_c_i3_free_checked(a);
    koven_i3_call_c_i3_free_checked(b);
    if (koven_i3_call_c_i3_live_count() != 0) return 8;

    printf("i3_lifecycle ok\n");
    return 0;
}
"#,
    )
    .expect("write lifecycle_driver.c");

    let exe = dir.path().join("lifecycle_driver");
    let link = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror"])
        .arg(&driver_c)
        .arg(&import_obj)
        .arg(&fixture_obj)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("link lifecycle driver");
    assert!(
        link.status.success(),
        "lifecycle link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe).output().expect("run lifecycle driver");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "i3_lifecycle ok"
    );
}

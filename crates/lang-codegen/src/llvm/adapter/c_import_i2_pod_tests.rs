//! I2 Round-3 tests:
//! - Borrowed POD struct pointer (`const S *` / `S *`) read & in-place mutation with C11 layout asserts
//! - Borrowed read-only slice view (`const T *ptr, uint64_t len`) including safe `(NULL, 0)`.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::c_abi::{CScalarType, CTarget};

use super::c_import_i2::{CImportI2Fn, CImportI2Param, CImportI2Return, emit_c_import_i2_object};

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
            "koven-c-import-i2-pod-{prefix}-{}-{nanos}-{id}",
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
fn i2_pod_struct_pointer_read_write_and_c11_layout_check() {
    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("pod");
    let import_obj = dir.path().join("i2_pod.o");

    let fns = vec![
        CImportI2Fn {
            symbol_name: "c_i2_pod_score".to_owned(),
            params: vec![CImportI2Param::OpaqueConstPtr],
            ret: CImportI2Return::Scalar(CScalarType::Float64),
        },
        CImportI2Fn {
            symbol_name: "c_i2_pod_update".to_owned(),
            params: vec![
                CImportI2Param::OpaqueMutPtr,
                CImportI2Param::Scalar(CScalarType::Int32),
                CImportI2Param::Scalar(CScalarType::Uint8),
            ],
            ret: CImportI2Return::Void,
        },
    ];
    emit_c_import_i2_object(target, &fns, &import_obj).expect("emit I2 pod object");

    let fixture_c = dir.path().join("pod_fixture.c");
    fs::write(
        &fixture_c,
        r#"
#include <stddef.h>
#include <stdint.h>

typedef struct {
    int32_t x;
    double y;
    uint8_t tag;
} I2Record;

_Static_assert(offsetof(I2Record, x) == 0, "x offset");
_Static_assert(offsetof(I2Record, y) == 8, "y offset");
_Static_assert(offsetof(I2Record, tag) == 16, "tag offset");
_Static_assert(sizeof(I2Record) == 24, "I2Record size");

double c_i2_pod_score(const void *raw) {
    if (!raw) return -1.0;
    const I2Record *r = (const I2Record *)raw;
    return (double)r->x + r->y + (double)r->tag;
}

void c_i2_pod_update(void *raw, int32_t dx, uint8_t new_tag) {
    if (!raw) return;
    I2Record *r = (I2Record *)raw;
    r->x += dx;
    r->tag = new_tag;
}
"#,
    )
    .expect("write pod_fixture.c");

    let fixture_obj = dir.path().join("pod_fixture.o");
    let cc_fix = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror", "-c"])
        .arg(&fixture_c)
        .arg("-o")
        .arg(&fixture_obj)
        .output()
        .expect("compile pod fixture");
    assert!(
        cc_fix.status.success(),
        "pod fixture compile failed:\n{}",
        String::from_utf8_lossy(&cc_fix.stderr)
    );

    let driver_c = dir.path().join("pod_driver.c");
    fs::write(
        &driver_c,
        r#"
#include <math.h>
#include <stdint.h>
#include <stdio.h>

typedef struct {
    int32_t x;
    double y;
    uint8_t tag;
} I2Record;

extern double koven_i2_call_c_i2_pod_score(const void *raw);
extern void koven_i2_call_c_i2_pod_update(void *raw, int32_t dx, uint8_t new_tag);

int main(void) {
    I2Record rec = {10, 2.5, 3u};
    double s0 = koven_i2_call_c_i2_pod_score(&rec);
    if (!isfinite(s0) || s0 != 15.5) return 1;
    double s_null = koven_i2_call_c_i2_pod_score(NULL);
    if (!isfinite(s_null) || s_null != -1.0) return 2;
    koven_i2_call_c_i2_pod_update(&rec, 20, 200u);
    if (rec.x != 30 || rec.tag != 200u) return 3;
    double s1 = koven_i2_call_c_i2_pod_score(&rec);
    if (!isfinite(s1) || s1 != 232.5) return 4;
    printf("i2_pod ok\n");
    return 0;
}
"#,
    )
    .expect("write pod_driver.c");

    let exe = dir.path().join("pod_driver");
    let link = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror"])
        .arg(&driver_c)
        .arg(&import_obj)
        .arg(&fixture_obj)
        .arg("-lm")
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("link pod driver");
    assert!(
        link.status.success(),
        "pod link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe).output().expect("run pod driver");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "i2_pod ok");
}

#[test]
fn i2_borrowed_slice_ptr_len_read_and_zero_len_null_check() {
    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("slice");
    let import_obj = dir.path().join("i2_slice.o");

    let fns = vec![CImportI2Fn {
        symbol_name: "c_i2_sum_slice".to_owned(),
        params: vec![
            CImportI2Param::ConstScalarPtr(CScalarType::Int32),
            CImportI2Param::Scalar(CScalarType::Uint64),
        ],
        ret: CImportI2Return::Scalar(CScalarType::Int64),
    }];
    emit_c_import_i2_object(target, &fns, &import_obj).expect("emit I2 slice object");

    let fixture_c = dir.path().join("slice_fixture.c");
    fs::write(
        &fixture_c,
        r#"
#include <stdint.h>

int64_t c_i2_sum_slice(const int32_t *ptr, uint64_t len) {
    if (len == 0u || !ptr) return 0;
    int64_t total = 0;
    for (uint64_t i = 0; i < len; ++i) {
        total += (int64_t)ptr[i];
    }
    return total;
}
"#,
    )
    .expect("write slice_fixture.c");

    let fixture_obj = dir.path().join("slice_fixture.o");
    let cc_fix = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror", "-c"])
        .arg(&fixture_c)
        .arg("-o")
        .arg(&fixture_obj)
        .output()
        .expect("compile slice fixture");
    assert!(
        cc_fix.status.success(),
        "slice fixture compile failed:\n{}",
        String::from_utf8_lossy(&cc_fix.stderr)
    );

    let driver_c = dir.path().join("slice_driver.c");
    fs::write(
        &driver_c,
        r#"
#include <stdint.h>
#include <stdio.h>

extern int64_t koven_i2_call_c_i2_sum_slice(const int32_t *ptr, uint64_t len);

int main(void) {
    const int32_t data[] = {-5, 10, 20, -3, 20};
    if (koven_i2_call_c_i2_sum_slice(data, 5u) != 42) return 1;
    if (koven_i2_call_c_i2_sum_slice(NULL, 0u) != 0) return 2;
    if (koven_i2_call_c_i2_sum_slice(data, 0u) != 0) return 3;
    printf("i2_slice ok\n");
    return 0;
}
"#,
    )
    .expect("write slice_driver.c");

    let exe = dir.path().join("slice_driver");
    let link = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror"])
        .arg(&driver_c)
        .arg(&import_obj)
        .arg(&fixture_obj)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("link slice driver");
    assert!(
        link.status.success(),
        "slice link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe).output().expect("run slice driver");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "i2_slice ok");
}

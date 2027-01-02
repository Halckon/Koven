//! I2 Round-4 tests:
//! - C++17 `extern "C"` POD struct + captureless callback `(fn_ptr, void *user_data)` interop
//! - Pure backend borrowed-pointer aliasing, null-safety, and retention contract validator (J22 #2).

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
            "koven-c-import-i2-interop-{prefix}-{}-{nanos}-{id}",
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BorrowedPtrArg {
    slot: &'static str,
    addr: usize,
    len_bytes: usize,
    mutable: bool,
    allow_null_when_empty: bool,
    retained_after_call: bool,
    explicit_raw_ptr: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PtrContractError {
    NullForNonNullable {
        slot: &'static str,
    },
    AddressOverflow {
        slot: &'static str,
    },
    RetainedWithoutRawPtr {
        slot: &'static str,
    },
    AliasingConflict {
        mut_slot: &'static str,
        other_slot: &'static str,
    },
}

fn ranges_overlap(a: &BorrowedPtrArg, b: &BorrowedPtrArg) -> bool {
    if a.addr == 0 || b.addr == 0 || a.len_bytes == 0 || b.len_bytes == 0 {
        return false;
    }
    let a_end = a.addr.checked_add(a.len_bytes).expect("validated range");
    let b_end = b.addr.checked_add(b.len_bytes).expect("validated range");
    a.addr < b_end && b.addr < a_end
}

fn validate_borrowed_ptr_call(args: &[BorrowedPtrArg]) -> Result<(), PtrContractError> {
    for arg in args {
        if arg.addr == 0 && !(arg.allow_null_when_empty && arg.len_bytes == 0) {
            return Err(PtrContractError::NullForNonNullable { slot: arg.slot });
        }
        if arg.addr != 0 && arg.addr.checked_add(arg.len_bytes).is_none() {
            return Err(PtrContractError::AddressOverflow { slot: arg.slot });
        }
        if arg.retained_after_call && !arg.explicit_raw_ptr {
            return Err(PtrContractError::RetainedWithoutRawPtr { slot: arg.slot });
        }
    }

    for (i, lhs) in args.iter().enumerate() {
        for rhs in &args[i + 1..] {
            if (lhs.mutable || rhs.mutable) && ranges_overlap(lhs, rhs) {
                let (mut_slot, other_slot) = if lhs.mutable {
                    (lhs.slot, rhs.slot)
                } else {
                    (rhs.slot, lhs.slot)
                };
                return Err(PtrContractError::AliasingConflict {
                    mut_slot,
                    other_slot,
                });
            }
        }
    }

    Ok(())
}

#[test]
fn i2_raw_ptr_aliasing_and_null_safety_contract_check() {
    let base = 0x1000_0000usize;

    // Disjoint mutable + shared read-only ranges are accepted.
    assert_eq!(
        validate_borrowed_ptr_call(&[
            BorrowedPtrArg {
                slot: "dst",
                addr: base,
                len_bytes: 16,
                mutable: true,
                allow_null_when_empty: false,
                retained_after_call: false,
                explicit_raw_ptr: false,
            },
            BorrowedPtrArg {
                slot: "src",
                addr: base + 16,
                len_bytes: 16,
                mutable: false,
                allow_null_when_empty: false,
                retained_after_call: false,
                explicit_raw_ptr: false,
            },
        ]),
        Ok(())
    );

    // Multiple overlapping shared read-only borrows are accepted.
    assert_eq!(
        validate_borrowed_ptr_call(&[
            BorrowedPtrArg {
                slot: "a",
                addr: base,
                len_bytes: 32,
                mutable: false,
                allow_null_when_empty: false,
                retained_after_call: false,
                explicit_raw_ptr: false,
            },
            BorrowedPtrArg {
                slot: "b",
                addr: base + 8,
                len_bytes: 8,
                mutable: false,
                allow_null_when_empty: false,
                retained_after_call: false,
                explicit_raw_ptr: false,
            },
        ]),
        Ok(())
    );

    // Explicit empty slice `(NULL, 0)` is accepted.
    assert_eq!(
        validate_borrowed_ptr_call(&[BorrowedPtrArg {
            slot: "empty_slice",
            addr: 0,
            len_bytes: 0,
            mutable: false,
            allow_null_when_empty: true,
            retained_after_call: false,
            explicit_raw_ptr: false,
        }]),
        Ok(())
    );

    // NULL for non-nullable or non-empty slice is rejected.
    assert_eq!(
        validate_borrowed_ptr_call(&[BorrowedPtrArg {
            slot: "non_null_ptr",
            addr: 0,
            len_bytes: 4,
            mutable: false,
            allow_null_when_empty: true,
            retained_after_call: false,
            explicit_raw_ptr: false,
        }]),
        Err(PtrContractError::NullForNonNullable {
            slot: "non_null_ptr"
        })
    );

    // Overlapping mutable + read-only borrows are rejected.
    assert_eq!(
        validate_borrowed_ptr_call(&[
            BorrowedPtrArg {
                slot: "ro",
                addr: base,
                len_bytes: 16,
                mutable: false,
                allow_null_when_empty: false,
                retained_after_call: false,
                explicit_raw_ptr: false,
            },
            BorrowedPtrArg {
                slot: "rw",
                addr: base + 8,
                len_bytes: 16,
                mutable: true,
                allow_null_when_empty: false,
                retained_after_call: false,
                explicit_raw_ptr: false,
            },
        ]),
        Err(PtrContractError::AliasingConflict {
            mut_slot: "rw",
            other_slot: "ro"
        })
    );

    // J22 Rule #2: retained borrowed pointer without explicit RawPtr is rejected.
    assert_eq!(
        validate_borrowed_ptr_call(&[BorrowedPtrArg {
            slot: "saved",
            addr: base,
            len_bytes: 8,
            mutable: false,
            allow_null_when_empty: false,
            retained_after_call: true,
            explicit_raw_ptr: false,
        }]),
        Err(PtrContractError::RetainedWithoutRawPtr { slot: "saved" })
    );

    // Address-space wraparound is rejected instead of silently clamped.
    assert_eq!(
        validate_borrowed_ptr_call(&[BorrowedPtrArg {
            slot: "overflow",
            addr: usize::MAX - 4,
            len_bytes: 16,
            mutable: false,
            allow_null_when_empty: false,
            retained_after_call: false,
            explicit_raw_ptr: false,
        }]),
        Err(PtrContractError::AddressOverflow { slot: "overflow" })
    );

    // Retained pointer explicitly typed as RawPtr is allowed by the contract gate.
    assert_eq!(
        validate_borrowed_ptr_call(&[BorrowedPtrArg {
            slot: "saved_raw",
            addr: base,
            len_bytes: 8,
            mutable: false,
            allow_null_when_empty: false,
            retained_after_call: true,
            explicit_raw_ptr: true,
        }]),
        Ok(())
    );
}

#[test]
fn i2_cpp17_extern_c_pod_struct_and_callback_interop() {
    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("cpp17");
    let import_obj = dir.path().join("i2_cpp17_import.o");

    let fns = vec![CImportI2Fn {
        symbol_name: "c_i2_cpp_apply_pair".to_owned(),
        params: vec![
            CImportI2Param::OpaqueMutPtr,
            CImportI2Param::CallbackWithUserData,
        ],
        ret: CImportI2Return::Scalar(CScalarType::Int64),
    }];
    emit_c_import_i2_object(target, &fns, &import_obj).expect("emit I2 cpp17 object");

    let fixture_cpp = dir.path().join("cpp_fixture.cpp");
    fs::write(
        &fixture_cpp,
        r#"
#include <cstddef>
#include <cstdint>

struct I2CppPair {
    int32_t a;
    int64_t b;
};

static_assert(offsetof(I2CppPair, a) == 0, "a offset");
static_assert(offsetof(I2CppPair, b) == 8, "b offset");
static_assert(sizeof(I2CppPair) == 16, "I2CppPair size");

using I2PairCb = int64_t (*)(int32_t, int64_t, void *);

extern "C" int64_t c_i2_cpp_apply_pair(void *raw_pair, I2PairCb cb, void *user_data) {
    if (!raw_pair || !cb) {
        return -1;
    }
    auto *pair = static_cast<I2CppPair *>(raw_pair);
    int64_t delta = cb(pair->a, pair->b, user_data);
    pair->a += static_cast<int32_t>(delta);
    pair->b += delta * 2;
    return static_cast<int64_t>(pair->a) + pair->b;
}
"#,
    )
    .expect("write cpp_fixture.cpp");

    let fixture_obj = dir.path().join("cpp_fixture.o");
    let cxx_fix = Command::new("c++")
        .args(["-std=c++17", "-O1", "-Wall", "-Wextra", "-Werror", "-c"])
        .arg(&fixture_cpp)
        .arg("-o")
        .arg(&fixture_obj)
        .output()
        .expect("compile cpp17 fixture");
    assert!(
        cxx_fix.status.success(),
        "cpp17 fixture compile failed:\n{}",
        String::from_utf8_lossy(&cxx_fix.stderr)
    );

    let driver_c = dir.path().join("cpp_driver.c");
    fs::write(
        &driver_c,
        r#"
#include <stdint.h>
#include <stdio.h>

typedef struct {
    int32_t a;
    int64_t b;
} I2CppPair;

typedef int64_t (*I2PairCb)(int32_t, int64_t, void *);

extern int64_t koven_i2_call_c_i2_cpp_apply_pair(void *raw_pair, I2PairCb cb, void *user_data);

static int64_t pair_delta_cb(int32_t a, int64_t b, void *user_data) {
    int64_t *calls = (int64_t *)user_data;
    *calls += 1;
    return (int64_t)a + b;
}

int main(void) {
    I2CppPair p = {4, 6};
    int64_t calls = 0;
    int64_t out = koven_i2_call_c_i2_cpp_apply_pair(&p, pair_delta_cb, &calls);
    if (calls != 1) return 1;
    if (p.a != 14 || p.b != 26) return 2;
    if (out != 40) return 3;
    if (koven_i2_call_c_i2_cpp_apply_pair(NULL, pair_delta_cb, &calls) != -1) return 4;
    if (calls != 1) return 5;
    printf("i2_cpp17 ok\n");
    return 0;
}
"#,
    )
    .expect("write cpp_driver.c");

    let driver_obj = dir.path().join("cpp_driver.o");
    let cc_driver = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror", "-c"])
        .arg(&driver_c)
        .arg("-o")
        .arg(&driver_obj)
        .output()
        .expect("compile cpp17 driver");
    assert!(
        cc_driver.status.success(),
        "cpp17 driver compile failed:\n{}",
        String::from_utf8_lossy(&cc_driver.stderr)
    );

    let exe = dir.path().join("cpp_driver");
    let link = Command::new("c++")
        .arg(&driver_obj)
        .arg(&import_obj)
        .arg(&fixture_obj)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("link cpp17 driver");
    assert!(
        link.status.success(),
        "cpp17 link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe).output().expect("run cpp17 driver");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "i2_cpp17 ok");
}

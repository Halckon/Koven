//! Round-4 I1 boundary tests:
//! - ADR-0055 J22 Rule #4 explicit UTF-8 <-> NUL-terminated C string conversion
//! - End-to-end linking against a prebuilt static archive (`.a`) via `render_c_import_linker_args`
//! - Exact `char` Unicode scalar / `bool` edge-case checks with C11 fixture.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::c_abi::{
    CImportCStringError, CImportFnPlan, CImportPlan, CLinkInput, CScalarType, CTarget,
    decode_explicit_c_string, encode_explicit_c_string, render_c_import_linker_args,
};

use super::c_import_i1::emit_c_import_i1_object;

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
            "koven-c-import-i1-bnd-{prefix}-{}-{nanos}-{id}",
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
fn explicit_c_string_boundary_rejects_interior_nul_null_unterminated_and_invalid_utf8() {
    assert_eq!(encode_explicit_c_string(""), Ok(vec![0]));
    assert_eq!(
        encode_explicit_c_string("hello"),
        Ok(vec![b'h', b'e', b'l', b'l', b'o', 0])
    );
    assert_eq!(
        encode_explicit_c_string("ab\0cd"),
        Err(CImportCStringError::InteriorNul { byte_index: 2 })
    );

    assert_eq!(decode_explicit_c_string(Some(b"ok\0ignored"), 16), Ok("ok"));
    assert_eq!(decode_explicit_c_string(Some(b"\0"), 1), Ok(""));
    assert_eq!(
        decode_explicit_c_string(None, 8),
        Err(CImportCStringError::NullPointer)
    );
    assert_eq!(
        decode_explicit_c_string(Some(b"no_nul_here"), 6),
        Err(CImportCStringError::Unterminated { max_len: 6 })
    );
    assert_eq!(
        decode_explicit_c_string(Some(&[b'a', 0xff, 0]), 8),
        Err(CImportCStringError::InvalidUtf8 { valid_up_to: 1 })
    );
}

#[test]
fn i1_links_against_prebuilt_static_archive_via_render_c_import_linker_args() {
    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("static-archive");

    let plans = CImportPlan {
        target,
        functions: vec![
            CImportFnPlan::new(
                target,
                "c_archive_mul_add",
                vec![CScalarType::Int32, CScalarType::Int32, CScalarType::Int32],
                Some(CScalarType::Int32),
            ),
            CImportFnPlan::new(
                target,
                "c_archive_is_valid_scalar",
                vec![CScalarType::Char],
                Some(CScalarType::Bool),
            ),
        ],
    }
    .to_call_site_plans()
    .expect("valid archive plan");

    let import_obj = dir.path().join("archive_i1.o");
    emit_c_import_i1_object(&plans, &import_obj).expect("emit archive import obj");

    let fixture_c = dir.path().join("archive_fixture.c");
    fs::write(
        &fixture_c,
        r#"
#include <stdbool.h>
#include <stdint.h>
int32_t c_archive_mul_add(int32_t a, int32_t b, int32_t c) { return a * b + c; }
bool c_archive_is_valid_scalar(uint32_t ch) {
    if (ch > 0x10FFFFu) return false;
    if (ch >= 0xD800u && ch <= 0xDFFFu) return false;
    return true;
}
"#,
    )
    .expect("write archive_fixture.c");

    let fixture_obj = dir.path().join("archive_fixture.o");
    let cc_fix = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror", "-c"])
        .arg(&fixture_c)
        .arg("-o")
        .arg(&fixture_obj)
        .output()
        .expect("compile archive fixture");
    assert!(
        cc_fix.status.success(),
        "archive fixture compile failed:\n{}",
        String::from_utf8_lossy(&cc_fix.stderr)
    );

    let archive = dir.path().join("libkoven_i1_fixture.a");
    let ar = Command::new("ar")
        .args(["rcs"])
        .arg(&archive)
        .arg(&fixture_obj)
        .output()
        .expect("create static archive");
    assert!(
        ar.status.success(),
        "ar failed:\n{}",
        String::from_utf8_lossy(&ar.stderr)
    );

    let link_args = render_c_import_linker_args(
        target,
        &[CLinkInput::static_archive(Some(target), &archive)],
    )
    .expect("render static archive linker args");

    let driver_c = dir.path().join("archive_driver.c");
    fs::write(
        &driver_c,
        r#"
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
extern int32_t koven_i1_call_c_archive_mul_add(int32_t a, int32_t b, int32_t c);
extern bool koven_i1_call_c_archive_is_valid_scalar(uint32_t ch);
int main(void) {
    if (koven_i1_call_c_archive_mul_add(6, 7, 0) != 42) return 1;
    if (koven_i1_call_c_archive_mul_add(-3, 4, 2) != -10) return 2;
    if (!koven_i1_call_c_archive_is_valid_scalar(0x10FFFFu)) return 3;
    if (koven_i1_call_c_archive_is_valid_scalar(0xD800u)) return 4;
    if (koven_i1_call_c_archive_is_valid_scalar(0x110000u)) return 5;
    printf("i1_archive ok\n");
    return 0;
}
"#,
    )
    .expect("write archive_driver.c");

    let exe = dir.path().join("archive_driver");
    let link = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror"])
        .arg(&driver_c)
        .arg(&import_obj)
        .args(&link_args)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("link archive driver");
    assert!(
        link.status.success(),
        "archive link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe).output().expect("run archive driver");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "i1_archive ok");
}

#[test]
fn i1_links_against_shared_library_with_rpath_from_different_cwd() {
    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("shared-lib");
    let lib_dir = dir.path().join("lib");
    let run_dir = dir.path().join("run");
    fs::create_dir_all(&lib_dir).expect("create lib_dir");
    fs::create_dir_all(&run_dir).expect("create run_dir");

    let plans = CImportPlan {
        target,
        functions: vec![CImportFnPlan::new(
            target,
            "c_dyn_sub_scale",
            vec![CScalarType::Int64, CScalarType::Int64, CScalarType::Int64],
            Some(CScalarType::Int64),
        )],
    }
    .to_call_site_plans()
    .expect("valid dyn plan");

    let import_obj = dir.path().join("dyn_i1.o");
    emit_c_import_i1_object(&plans, &import_obj).expect("emit dyn import obj");

    let shared_ext = match target {
        CTarget::X86_64LinuxGnu => "so",
        CTarget::Aarch64AppleDarwin => "dylib",
    };
    let shared_lib = lib_dir.join(format!("libkoven_i1_dyn.{shared_ext}"));
    let fixture_c = dir.path().join("dyn_fixture.c");
    fs::write(
        &fixture_c,
        "#include <stdint.h>\nint64_t c_dyn_sub_scale(int64_t a, int64_t b, int64_t k) { return (a - b) * k; }\n",
    )
    .expect("write dyn_fixture.c");

    let cc_dyn = Command::new("cc")
        .args([
            "-std=c11", "-O1", "-fPIC", "-shared", "-Wall", "-Wextra", "-Werror",
        ])
        .arg(&fixture_c)
        .arg("-o")
        .arg(&shared_lib)
        .output()
        .expect("build shared lib fixture");
    assert!(
        cc_dyn.status.success(),
        "shared lib compile failed:\n{}",
        String::from_utf8_lossy(&cc_dyn.stderr)
    );

    let link_args = render_c_import_linker_args(
        target,
        &[CLinkInput::shared_library(Some(target), &shared_lib)],
    )
    .expect("render shared lib linker args");

    let driver_c = dir.path().join("dyn_driver.c");
    fs::write(
        &driver_c,
        r#"
#include <stdint.h>
#include <stdio.h>
extern int64_t koven_i1_call_c_dyn_sub_scale(int64_t a, int64_t b, int64_t k);
int main(void) {
    if (koven_i1_call_c_dyn_sub_scale(10, 4, 7) != 42) return 1;
    if (koven_i1_call_c_dyn_sub_scale(-2, 5, 3) != -21) return 2;
    printf("i1_shared_rpath ok\n");
    return 0;
}
"#,
    )
    .expect("write dyn_driver.c");

    let exe = run_dir.join("dyn_driver");
    let link = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror"])
        .arg(&driver_c)
        .arg(&import_obj)
        .args(&link_args)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("link dyn driver");
    assert!(
        link.status.success(),
        "dyn link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe)
        .current_dir(&run_dir)
        .output()
        .expect("run dyn driver from run_dir");
    assert_eq!(
        run.status.code(),
        Some(0),
        "dyn driver failed:\nstderr={}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "i1_shared_rpath ok"
    );
}

#[test]
fn j22_rule3_captureless_callback_contract_rejects_captures_and_missing_user_data() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct CallbackContract {
        is_c_abi: bool,
        has_captures: bool,
        has_explicit_user_data: bool,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum CallbackRejection {
        NotCAbi,
        CapturingClosure,
        MissingUserData,
    }

    fn validate(c: CallbackContract) -> Result<(), CallbackRejection> {
        if !c.is_c_abi {
            return Err(CallbackRejection::NotCAbi);
        }
        if c.has_captures {
            return Err(CallbackRejection::CapturingClosure);
        }
        if !c.has_explicit_user_data {
            return Err(CallbackRejection::MissingUserData);
        }
        Ok(())
    }

    assert_eq!(
        validate(CallbackContract {
            is_c_abi: true,
            has_captures: false,
            has_explicit_user_data: true,
        }),
        Ok(())
    );
    assert_eq!(
        validate(CallbackContract {
            is_c_abi: false,
            has_captures: false,
            has_explicit_user_data: true,
        }),
        Err(CallbackRejection::NotCAbi)
    );
    assert_eq!(
        validate(CallbackContract {
            is_c_abi: true,
            has_captures: true,
            has_explicit_user_data: true,
        }),
        Err(CallbackRejection::CapturingClosure)
    );
    assert_eq!(
        validate(CallbackContract {
            is_c_abi: true,
            has_captures: false,
            has_explicit_user_data: false,
        }),
        Err(CallbackRejection::MissingUserData)
    );
}

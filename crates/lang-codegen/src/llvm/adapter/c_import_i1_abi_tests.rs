//! Round-3 I1 ABI & external-link tests:
//! - Pure backend `CLinkInput` / `render_c_import_linker_args` validation & target filtering
//! - 10-argument mixed scalar register-to-stack spill boundary against C11 fixture
//! - C++17 `extern "C"` fixture interoperability with LLVM-emitted I1 import object.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::c_abi::{
    CImportFnPlan, CImportPlan, CLinkInput, CLinkInputError, CScalarType, CTarget,
    render_c_import_linker_args,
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
            "koven-c-import-i1-abi-{prefix}-{}-{nanos}-{id}",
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
fn c_import_link_inputs_filter_target_dedup_and_reject_flag_injection() {
    let linux = CTarget::X86_64LinuxGnu;
    let darwin = CTarget::Aarch64AppleDarwin;

    let inputs = vec![
        CLinkInput::static_archive(None, "/opt/vendor/liba.a"),
        CLinkInput::static_archive(None, "/opt/vendor/liba.a"),
        CLinkInput::shared_library(Some(linux), "/opt/vendor/libelf.so"),
        CLinkInput::shared_library(Some(darwin), "/opt/vendor/libmac.dylib"),
        CLinkInput::system("m"),
        CLinkInput::system("m"),
        CLinkInput::system("pthread"),
    ];

    assert_eq!(
        render_c_import_linker_args(linux, &inputs).expect("linux linker args"),
        vec![
            "/opt/vendor/liba.a",
            "/opt/vendor/libelf.so",
            "-Wl,-rpath,/opt/vendor",
            "-lm",
            "-lpthread",
        ]
    );
    assert_eq!(
        render_c_import_linker_args(darwin, &inputs).expect("darwin linker args"),
        vec![
            "/opt/vendor/liba.a",
            "/opt/vendor/libmac.dylib",
            "-Wl,-rpath,/opt/vendor",
            "-lm",
            "-lpthread",
        ]
    );

    assert_eq!(
        render_c_import_linker_args(linux, &[CLinkInput::system("-Wl,--as-needed")]),
        Err(CLinkInputError::InvalidSystemLibraryName(
            "-Wl,--as-needed".to_owned()
        ))
    );
    assert_eq!(
        render_c_import_linker_args(linux, &[CLinkInput::system("foo bar")]),
        Err(CLinkInputError::InvalidSystemLibraryName(
            "foo bar".to_owned()
        ))
    );
    assert_eq!(
        render_c_import_linker_args(
            linux,
            &[CLinkInput::static_archive(None, "-Wl,--whole-archive")]
        ),
        Err(CLinkInputError::InvalidLibraryPath(
            "-Wl,--whole-archive".to_owned()
        ))
    );
    assert_eq!(
        render_c_import_linker_args(
            linux,
            &[CLinkInput::shared_library(None, "/tmp/libwrong.dylib")]
        ),
        Err(CLinkInputError::UnexpectedLibraryExtension {
            path: "/tmp/libwrong.dylib".to_owned(),
            expected: "so",
        })
    );
}

#[test]
fn i1_register_stack_spill_and_cpp17_extern_c_fixture_round_trip() {
    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("spill-cpp");

    let plans = CImportPlan {
        target,
        functions: vec![
            CImportFnPlan::new(
                target,
                "c_spill10",
                vec![
                    CScalarType::Int8,
                    CScalarType::Uint8,
                    CScalarType::Int16,
                    CScalarType::Uint16,
                    CScalarType::Int32,
                    CScalarType::Uint32,
                    CScalarType::Int64,
                    CScalarType::Uint64,
                    CScalarType::Float32,
                    CScalarType::Float64,
                ],
                Some(CScalarType::Float64),
            ),
            CImportFnPlan::new(
                target,
                "cpp_extern_c_add",
                vec![CScalarType::Int64, CScalarType::Int64],
                Some(CScalarType::Int64),
            ),
        ],
    }
    .to_call_site_plans()
    .expect("valid spill+cpp plan");

    let import_obj = dir.path().join("spill_cpp_i1.o");
    emit_c_import_i1_object(&plans, &import_obj).expect("emit spill+cpp object");

    let fixture_cpp = dir.path().join("fixture.cpp");
    fs::write(
        &fixture_cpp,
        r#"
#include <cstdint>
extern "C" double c_spill10(
    int8_t a, uint8_t b, int16_t c, uint16_t d,
    int32_t e, uint32_t f, int64_t g, uint64_t h,
    float i, double j
) {
    return static_cast<double>(a) + static_cast<double>(b)
         + static_cast<double>(c) + static_cast<double>(d)
         + static_cast<double>(e) + static_cast<double>(f)
         + static_cast<double>(g) + static_cast<double>(h)
         + static_cast<double>(i) + j;
}

extern "C" int64_t cpp_extern_c_add(int64_t x, int64_t y) {
    return x + y;
}
"#,
    )
    .expect("write fixture.cpp");

    let fixture_obj = dir.path().join("fixture.o");
    let cxx_fix = Command::new("c++")
        .args(["-std=c++17", "-O1", "-Wall", "-Wextra", "-Werror", "-c"])
        .arg(&fixture_cpp)
        .arg("-o")
        .arg(&fixture_obj)
        .output()
        .expect("compile fixture.cpp");
    assert!(
        cxx_fix.status.success(),
        "C++17 fixture compile failed:\n{}",
        String::from_utf8_lossy(&cxx_fix.stderr)
    );

    let driver_c = dir.path().join("driver.c");
    fs::write(
        &driver_c,
        r#"
#include <math.h>
#include <stdint.h>
#include <stdio.h>

extern double koven_i1_call_c_spill10(
    int8_t a, uint8_t b, int16_t c, uint16_t d,
    int32_t e, uint32_t f, int64_t g, uint64_t h,
    float i, double j
);
extern int64_t koven_i1_call_cpp_extern_c_add(int64_t x, int64_t y);

int main(void) {
    double got = koven_i1_call_c_spill10(-12, 240u, -1024, 50000u, -2000, 3000u, -75, 125u, 1.25f, 2.5);
    double expected = -12.0 + 240.0 - 1024.0 + 50000.0 - 2000.0 + 3000.0 - 75.0 + 125.0 + 1.25 + 2.5;
    if (fabs(got - expected) > 1e-9) return 1;
    if (koven_i1_call_cpp_extern_c_add(-40, 82) != 42) return 2;
    printf("i1_spill_cpp ok\n");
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
        .arg("-lm")
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("link spill+cpp driver");
    assert!(
        link.status.success(),
        "spill+cpp link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe).output().expect("run spill+cpp driver");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "i1_spill_cpp ok"
    );
}

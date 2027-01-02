//! I2 Round-2 edge-case tests:
//! - J22 Rule #5: `abort()` across a C stack frame terminates with SIGABRT without unwinding
//! - Shared-library (`.dylib`/`.so` + `-Wl,-rpath`) callback re-entrancy calling back into I2.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::c_abi::{CLinkInput, CScalarType, CTarget, render_c_import_linker_args};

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
            "koven-c-import-i2-edge-{prefix}-{}-{nanos}-{id}",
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
fn i2_j22_rule5_abort_across_c_frame_terminates_without_unwinding() {
    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("abort");
    let import_obj = dir.path().join("i2_abort.o");

    let fns = vec![CImportI2Fn {
        symbol_name: "c_i2_invoke_aborting_cb".to_owned(),
        params: vec![CImportI2Param::CallbackWithUserData],
        ret: CImportI2Return::Scalar(CScalarType::Int32),
    }];
    emit_c_import_i2_object(target, &fns, &import_obj).expect("emit I2 abort object");

    let fixture_c = dir.path().join("abort_fixture.c");
    fs::write(
        &fixture_c,
        r#"
#include <stdint.h>
#include <stdio.h>

typedef int32_t (*abort_cb_fn)(void *);
int32_t c_i2_invoke_aborting_cb(abort_cb_fn fn, void *user_data) {
    int32_t r = fn(user_data);
    printf("post_cb_should_not_run\n");
    fflush(stdout);
    return r;
}
"#,
    )
    .expect("write abort_fixture.c");

    let fixture_obj = dir.path().join("abort_fixture.o");
    let cc_fix = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror", "-c"])
        .arg(&fixture_c)
        .arg("-o")
        .arg(&fixture_obj)
        .output()
        .expect("compile abort fixture");
    assert!(
        cc_fix.status.success(),
        "abort fixture compile failed:\n{}",
        String::from_utf8_lossy(&cc_fix.stderr)
    );

    let driver_c = dir.path().join("abort_driver.c");
    fs::write(
        &driver_c,
        r#"
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

extern int32_t koven_i2_call_c_i2_invoke_aborting_cb(int32_t (*fn)(void *), void *ud);

static int32_t do_abort(void *ud) {
    const char *msg = (const char *)ud;
    fprintf(stderr, "%s\n", msg);
    fflush(stderr);
    abort();
    return 0;
}

int main(void) {
    (void)koven_i2_call_c_i2_invoke_aborting_cb(do_abort, (void *)"j22_abort_sentinel");
    printf("post_call_should_not_run\n");
    fflush(stdout);
    return 0;
}
"#,
    )
    .expect("write abort_driver.c");

    let exe = dir.path().join("abort_driver");
    let link = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror"])
        .arg(&driver_c)
        .arg(&import_obj)
        .arg(&fixture_obj)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("link abort driver");
    assert!(
        link.status.success(),
        "abort link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe).output().expect("run abort driver");
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            run.status.signal(),
            Some(6),
            "expected SIGABRT, got status={:?}, stderr={}",
            run.status,
            String::from_utf8_lossy(&run.stderr)
        );
    }
    #[cfg(not(unix))]
    {
        assert!(!run.status.success(), "expected abnormal termination");
    }
    let stdout = String::from_utf8_lossy(&run.stdout);
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        !stdout.contains("post_cb_should_not_run") && !stdout.contains("post_call_should_not_run"),
        "expected no unwinding past abort, got stdout:\n{stdout}"
    );
    assert!(
        stderr.contains("j22_abort_sentinel"),
        "expected abort sentinel in stderr, got:\n{stderr}"
    );
}

#[test]
fn i2_shared_library_callback_reentrancy_and_user_data_mutation() {
    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("dyn-reentrant");
    let lib_dir = dir.path().join("lib");
    let run_dir = dir.path().join("run");
    fs::create_dir_all(&lib_dir).expect("create lib_dir");
    fs::create_dir_all(&run_dir).expect("create run_dir");

    let fns = vec![
        CImportI2Fn {
            symbol_name: "c_i2_dyn_inc".to_owned(),
            params: vec![
                CImportI2Param::MutScalarPtr(CScalarType::Int32),
                CImportI2Param::Scalar(CScalarType::Int32),
            ],
            ret: CImportI2Return::Void,
        },
        CImportI2Fn {
            symbol_name: "c_i2_dyn_repeat_cb".to_owned(),
            params: vec![
                CImportI2Param::Scalar(CScalarType::Int32),
                CImportI2Param::CallbackWithUserData,
            ],
            ret: CImportI2Return::Scalar(CScalarType::Int32),
        },
    ];
    let import_obj = dir.path().join("i2_dyn.o");
    emit_c_import_i2_object(target, &fns, &import_obj).expect("emit I2 dyn object");

    let shared_ext = match target {
        CTarget::X86_64LinuxGnu => "so",
        CTarget::Aarch64AppleDarwin => "dylib",
    };
    let shared_lib = lib_dir.join(format!("libkoven_i2_reentrant.{shared_ext}"));
    let fixture_c = dir.path().join("dyn_fixture.c");
    fs::write(
        &fixture_c,
        r#"
#include <stdint.h>

void c_i2_dyn_inc(int32_t *p, int32_t delta) {
    if (p) *p += delta;
}

typedef int32_t (*step_cb)(int32_t, void *);
int32_t c_i2_dyn_repeat_cb(int32_t count, step_cb fn, void *user_data) {
    int32_t acc = 0;
    for (int32_t i = 0; i < count; ++i) {
        acc += fn(i + 1, user_data);
    }
    return acc;
}
"#,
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
        .expect("build I2 shared library");
    assert!(
        cc_dyn.status.success(),
        "I2 shared library build failed:\n{}",
        String::from_utf8_lossy(&cc_dyn.stderr)
    );

    let link_args = render_c_import_linker_args(
        target,
        &[CLinkInput::shared_library(Some(target), &shared_lib)],
    )
    .expect("render shared library linker args");

    let driver_c = dir.path().join("dyn_driver.c");
    fs::write(
        &driver_c,
        r#"
#include <stdint.h>
#include <stdio.h>

extern void koven_i2_call_c_i2_dyn_inc(int32_t *p, int32_t delta);
extern int32_t koven_i2_call_c_i2_dyn_repeat_cb(
    int32_t count,
    int32_t (*fn)(int32_t, void *),
    void *ud
);

static int32_t reentrant_step(int32_t step, void *ud) {
    int32_t *total = (int32_t *)ud;
    koven_i2_call_c_i2_dyn_inc(total, step);
    return *total;
}

int main(void) {
    int32_t total = 10;
    // Steps: 1 -> 11, 2 -> 13, 3 -> 16; sum = 40, final total = 16
    int32_t sum = koven_i2_call_c_i2_dyn_repeat_cb(3, reentrant_step, &total);
    if (total != 16) return 1;
    if (sum != 40) return 2;
    printf("i2_dyn_reentrant ok\n");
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
        .expect("link I2 dyn driver");
    assert!(
        link.status.success(),
        "I2 dyn link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe)
        .current_dir(&run_dir)
        .output()
        .expect("run I2 dyn driver");
    assert_eq!(
        run.status.code(),
        Some(0),
        "I2 dyn driver failed:\nstderr={}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "i2_dyn_reentrant ok"
    );
}

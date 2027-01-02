//! Tests for the I1 private backend scalar/Unit C-import prototype.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::c_abi::{
    AbiFamily, CArgExtension, CCallDirection, CCallSitePlan, CPhysicalSlot, CResultPlan,
    CScalarType, CSlotKind, CTarget,
};

use super::c_import_i1::{CImportI1Error, emit_c_import_i1_object, validate_i1_import_plans};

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
            "koven-c-import-i1-{prefix}-{}-{nanos}-{id}",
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

fn scalar_plan(
    target: CTarget,
    symbol: &str,
    params: &[CScalarType],
    ret: Option<CScalarType>,
) -> CCallSitePlan {
    let physical_arguments = params
        .iter()
        .enumerate()
        .map(|(i, &ty)| CPhysicalSlot {
            logical_index: i,
            physical_index: i,
            kind: CSlotKind::Scalar(ty),
            extension: CArgExtension::for_scalar(target, ty),
        })
        .collect();
    let result = match ret {
        None => CResultPlan::Void,
        Some(ty) => CResultPlan::Direct {
            ty,
            extension: CArgExtension::for_scalar(target, ty),
        },
    };
    CCallSitePlan {
        family: AbiFamily::C,
        target,
        direction: CCallDirection::ReverseImport,
        symbol_name: symbol.to_owned(),
        physical_arguments,
        result,
    }
}

#[test]
fn i1_validator_rejects_non_c_wrong_direction_non_scalar_and_invalid_symbols() {
    let target = CTarget::host().expect("supported host");
    let mut bad_family = scalar_plan(target, "c_ok", &[], None);
    bad_family.family = AbiFamily::KovenNative;
    assert_eq!(
        validate_i1_import_plans(&[bad_family]),
        Err(CImportI1Error::NonCFamily)
    );

    let mut bad_dir = scalar_plan(target, "c_ok", &[], None);
    bad_dir.direction = CCallDirection::ExportWrapper;
    assert_eq!(
        validate_i1_import_plans(&[bad_dir]),
        Err(CImportI1Error::WrongDirection)
    );

    assert_eq!(
        validate_i1_import_plans(&[]),
        Err(CImportI1Error::EmptyImports)
    );

    let dup_a = scalar_plan(target, "c_dup", &[], None);
    let dup_b = scalar_plan(target, "c_dup", &[], None);
    assert_eq!(
        validate_i1_import_plans(&[dup_a, dup_b]),
        Err(CImportI1Error::DuplicateSymbol("c_dup".to_owned()))
    );

    let bad_sym = scalar_plan(target, "main", &[], None);
    assert!(matches!(
        validate_i1_import_plans(&[bad_sym]),
        Err(CImportI1Error::InvalidSymbol { .. })
    ));

    let mut bad_param = scalar_plan(target, "c_ptr_arg", &[], None);
    bad_param.physical_arguments.push(CPhysicalSlot {
        logical_index: 0,
        physical_index: 0,
        kind: CSlotKind::MutableScalarPtr(CScalarType::Int32),
        extension: CArgExtension::None,
    });
    assert_eq!(
        validate_i1_import_plans(&[bad_param]),
        Err(CImportI1Error::UnsupportedParameter {
            symbol: "c_ptr_arg".to_owned(),
            index: 0
        })
    );

    let mut bad_ret = scalar_plan(target, "c_str_ret", &[], None);
    bad_ret.result = CResultPlan::StringBuffer;
    assert_eq!(
        validate_i1_import_plans(&[bad_ret]),
        Err(CImportI1Error::UnsupportedReturn {
            symbol: "c_str_ret".to_owned()
        })
    );
}

#[test]
fn i1_end_to_end_links_and_calls_c11_scalar_fixture_and_reports_missing_symbol() {
    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("e2e");

    let plans = vec![
        scalar_plan(target, "c_noop", &[], None),
        scalar_plan(
            target,
            "c_mix_widths",
            &[
                CScalarType::Int8,
                CScalarType::Uint8,
                CScalarType::Int16,
                CScalarType::Uint16,
                CScalarType::Int32,
                CScalarType::Uint32,
                CScalarType::Int64,
                CScalarType::Uint64,
            ],
            Some(CScalarType::Int64),
        ),
        scalar_plan(
            target,
            "c_flip_bool",
            &[CScalarType::Bool],
            Some(CScalarType::Bool),
        ),
        scalar_plan(
            target,
            "c_next_char",
            &[CScalarType::Char],
            Some(CScalarType::Char),
        ),
        scalar_plan(
            target,
            "c_mix_floats",
            &[CScalarType::Float32, CScalarType::Float64],
            Some(CScalarType::Float64),
        ),
    ];

    let import_obj = dir.path().join("koven_i1.o");
    emit_c_import_i1_object(&plans, &import_obj).expect("emit I1 import object");

    let fixture_c = dir.path().join("fixture.c");
    fs::write(
        &fixture_c,
        r#"
#include <stdbool.h>
#include <stdint.h>

static int g_noop_hits = 0;

void c_noop(void) { g_noop_hits += 1; }
int get_noop_hits(void) { return g_noop_hits; }

int64_t c_mix_widths(
    int8_t a, uint8_t b, int16_t c, uint16_t d,
    int32_t e, uint32_t f, int64_t g, uint64_t h
) {
    return (int64_t)a + (int64_t)b + (int64_t)c + (int64_t)d
        + (int64_t)e + (int64_t)f + g + (int64_t)h;
}

bool c_flip_bool(bool x) { return !x; }
uint32_t c_next_char(uint32_t ch) { return ch + 1u; }
double c_mix_floats(float a, double b) { return (double)a * 2.0 + b; }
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
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

extern void koven_i1_call_c_noop(void);
extern int get_noop_hits(void);
extern int64_t koven_i1_call_c_mix_widths(
    int8_t a, uint8_t b, int16_t c, uint16_t d,
    int32_t e, uint32_t f, int64_t g, uint64_t h
);
extern bool koven_i1_call_c_flip_bool(bool x);
extern uint32_t koven_i1_call_c_next_char(uint32_t ch);
extern double koven_i1_call_c_mix_floats(float a, double b);

int main(void) {
    koven_i1_call_c_noop();
    if (get_noop_hits() != 1) return 1;

    // Negative signed narrow integers + high-bit unsigned narrow integers verify signext/zeroext.
    int64_t sum = koven_i1_call_c_mix_widths(-5, 250u, -300, 60000u, -1000, 2000u, -50, 75u);
    int64_t expected = (-5LL) + 250LL + (-300LL) + 60000LL + (-1000LL) + 2000LL + (-50LL) + 75LL;
    if (sum != expected) return 2;

    if (koven_i1_call_c_flip_bool(false) != true) return 3;
    if (koven_i1_call_c_flip_bool(true) != false) return 4;
    if (koven_i1_call_c_next_char('A') != 'B') return 5;
    if (fabs(koven_i1_call_c_mix_floats(1.5f, 0.25) - 3.25) > 1e-9) return 6;

    printf("i1_c_import ok\n");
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
        .expect("link driver");
    assert!(
        link.status.success(),
        "link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe).output().expect("run driver");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "i1_c_import ok"
    );

    // Missing-symbol link failure check.
    let missing_obj = dir.path().join("missing.o");
    emit_c_import_i1_object(
        &[scalar_plan(
            target,
            "c_definitely_missing_i1_sym",
            &[],
            None,
        )],
        &missing_obj,
    )
    .expect("emit missing import object");
    let missing_driver = dir.path().join("missing_driver.c");
    fs::write(
        &missing_driver,
        "extern void koven_i1_call_c_definitely_missing_i1_sym(void); int main(void){ koven_i1_call_c_definitely_missing_i1_sym(); return 0; }\n",
    )
    .expect("write missing_driver.c");
    let missing_link = Command::new("cc")
        .arg(&missing_driver)
        .arg(&missing_obj)
        .arg(&fixture_obj)
        .arg("-o")
        .arg(dir.path().join("missing_exe"))
        .output()
        .expect("link missing");
    assert!(
        !missing_link.status.success(),
        "expected link failure for missing symbol"
    );
    let link_stderr = String::from_utf8_lossy(&missing_link.stderr);
    assert!(
        link_stderr.contains("c_definitely_missing_i1_sym"),
        "expected missing symbol name in linker stderr, got:\n{link_stderr}"
    );
}

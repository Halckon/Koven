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
    let parsed = crate::c_abi::CImportLinkError::from_linker_stderr(
        target,
        &["c_definitely_missing_i1_sym", "c_noop"],
        &link_stderr,
    )
    .expect("structured missing-symbol diagnostic");
    assert_eq!(
        parsed.missing_symbols,
        vec!["c_definitely_missing_i1_sym".to_owned()]
    );
}

#[test]
fn c_import_plan_validates_target_duplicates_reserved_symbols_and_linker_stderr() {
    use crate::c_abi::{CImportFnPlan, CImportLinkError, CImportPlan, CImportPlanError};

    let darwin = CTarget::Aarch64AppleDarwin;
    let linux = CTarget::X86_64LinuxGnu;

    assert_eq!(
        CImportPlan {
            target: darwin,
            functions: vec![],
        }
        .to_call_site_plans(),
        Err(CImportPlanError::EmptyImports)
    );

    assert_eq!(
        CImportPlan {
            target: darwin,
            functions: vec![CImportFnPlan::new(linux, "c_foo", vec![], None)],
        }
        .to_call_site_plans(),
        Err(CImportPlanError::TargetMismatch {
            symbol: "c_foo".to_owned(),
            expected: darwin,
            actual: linux,
        })
    );

    assert_eq!(
        CImportPlan {
            target: linux,
            functions: vec![
                CImportFnPlan::new(linux, "c_dup", vec![], None),
                CImportFnPlan::new(linux, "c_dup", vec![CScalarType::Int32], None),
            ],
        }
        .to_call_site_plans(),
        Err(CImportPlanError::DuplicateSymbol("c_dup".to_owned()))
    );

    for reserved in [
        "main",
        "malloc",
        "free",
        "koven_init",
        "__reserved",
        "_Private",
    ] {
        assert!(
            matches!(
                CImportPlan {
                    target: linux,
                    functions: vec![CImportFnPlan::new(linux, reserved, vec![], None)],
                }
                .to_call_site_plans(),
                Err(CImportPlanError::InvalidSymbol { .. })
            ),
            "expected reserved symbol `{reserved}` to be rejected"
        );
    }

    let ld64_err = "Undefined symbols for architecture arm64:\n  \"_c_missing_a\", referenced from:\n      _main in driver.o\n";
    let parsed_darwin =
        CImportLinkError::from_linker_stderr(darwin, &["c_missing_a", "c_present"], ld64_err)
            .expect("parse ld64 undefined symbol");
    assert_eq!(
        parsed_darwin.missing_symbols,
        vec!["c_missing_a".to_owned()]
    );

    let gnu_ld_err =
        "/usr/bin/ld: driver.o: in function `main':\nundefined reference to `c_missing_b'\n";
    let parsed_linux =
        CImportLinkError::from_linker_stderr(linux, &["c_missing_b", "c_present"], gnu_ld_err)
            .expect("parse gnu ld undefined reference");
    assert_eq!(parsed_linux.missing_symbols, vec!["c_missing_b".to_owned()]);

    assert_eq!(
        CImportLinkError::from_linker_stderr(linux, &["c_present"], "warning: unused variable\n"),
        None
    );
}

#[test]
fn i1_cross_target_ir_emits_exact_signext_and_zeroext_attributes() {
    use crate::c_abi::{CImportFnPlan, CImportPlan};

    use super::c_import_i1::emit_c_import_i1_ir;

    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        let plans = CImportPlan {
            target,
            functions: vec![
                CImportFnPlan::new(
                    target,
                    "c_id_i8",
                    vec![CScalarType::Int8],
                    Some(CScalarType::Int8),
                ),
                CImportFnPlan::new(
                    target,
                    "c_id_u8",
                    vec![CScalarType::Uint8],
                    Some(CScalarType::Uint8),
                ),
                CImportFnPlan::new(
                    target,
                    "c_id_i16",
                    vec![CScalarType::Int16],
                    Some(CScalarType::Int16),
                ),
                CImportFnPlan::new(
                    target,
                    "c_id_u16",
                    vec![CScalarType::Uint16],
                    Some(CScalarType::Uint16),
                ),
                CImportFnPlan::new(
                    target,
                    "c_id_bool",
                    vec![CScalarType::Bool],
                    Some(CScalarType::Bool),
                ),
                CImportFnPlan::new(
                    target,
                    "c_id_i64",
                    vec![CScalarType::Int64],
                    Some(CScalarType::Int64),
                ),
            ],
        }
        .to_call_site_plans()
        .expect("valid import plan");

        let ir = emit_c_import_i1_ir(target, &plans).expect("emit target IR");
        assert!(
            ir.contains(&format!("target triple = \"{}\"", target.triple())),
            "missing target triple in IR:\n{ir}"
        );
        for expected in [
            "declare signext i8 @c_id_i8(i8 signext)",
            "call signext i8 @c_id_i8(i8 signext",
            "declare zeroext i8 @c_id_u8(i8 zeroext)",
            "call zeroext i8 @c_id_u8(i8 zeroext",
            "declare signext i16 @c_id_i16(i16 signext)",
            "call signext i16 @c_id_i16(i16 signext",
            "declare zeroext i16 @c_id_u16(i16 zeroext)",
            "call zeroext i16 @c_id_u16(i16 zeroext",
            "declare zeroext i1 @c_id_bool(i1 zeroext)",
            "call zeroext i1 @c_id_bool(i1 zeroext",
            "declare i64 @c_id_i64(i64)",
            "call i64 @c_id_i64(i64",
        ] {
            assert!(
                ir.contains(expected),
                "target {target:?} IR missing `{expected}`:\n{ir}"
            );
        }
    }
}

#[test]
fn i1_all_twelve_scalars_extreme_value_round_trip() {
    use crate::c_abi::{CImportFnPlan, CImportPlan};

    let target = CTarget::host().expect("supported host");
    let dir = TempDir::create("extremes");

    let plans = CImportPlan {
        target,
        functions: vec![
            CImportFnPlan::new(
                target,
                "rt_bool",
                vec![CScalarType::Bool],
                Some(CScalarType::Bool),
            ),
            CImportFnPlan::new(
                target,
                "rt_i8",
                vec![CScalarType::Int8],
                Some(CScalarType::Int8),
            ),
            CImportFnPlan::new(
                target,
                "rt_u8",
                vec![CScalarType::Uint8],
                Some(CScalarType::Uint8),
            ),
            CImportFnPlan::new(
                target,
                "rt_i16",
                vec![CScalarType::Int16],
                Some(CScalarType::Int16),
            ),
            CImportFnPlan::new(
                target,
                "rt_u16",
                vec![CScalarType::Uint16],
                Some(CScalarType::Uint16),
            ),
            CImportFnPlan::new(
                target,
                "rt_i32",
                vec![CScalarType::Int32],
                Some(CScalarType::Int32),
            ),
            CImportFnPlan::new(
                target,
                "rt_u32",
                vec![CScalarType::Uint32],
                Some(CScalarType::Uint32),
            ),
            CImportFnPlan::new(
                target,
                "rt_i64",
                vec![CScalarType::Int64],
                Some(CScalarType::Int64),
            ),
            CImportFnPlan::new(
                target,
                "rt_u64",
                vec![CScalarType::Uint64],
                Some(CScalarType::Uint64),
            ),
            CImportFnPlan::new(
                target,
                "rt_f32",
                vec![CScalarType::Float32],
                Some(CScalarType::Float32),
            ),
            CImportFnPlan::new(
                target,
                "rt_f64",
                vec![CScalarType::Float64],
                Some(CScalarType::Float64),
            ),
            CImportFnPlan::new(
                target,
                "rt_char",
                vec![CScalarType::Char],
                Some(CScalarType::Char),
            ),
        ],
    }
    .to_call_site_plans()
    .expect("valid 12-scalar import plan");

    let import_obj = dir.path().join("extremes_i1.o");
    emit_c_import_i1_object(&plans, &import_obj).expect("emit extremes object");

    let fixture_c = dir.path().join("extremes_fixture.c");
    fs::write(
        &fixture_c,
        r#"
#include <stdbool.h>
#include <stdint.h>
bool rt_bool(bool x) { return x; }
int8_t rt_i8(int8_t x) { return x; }
uint8_t rt_u8(uint8_t x) { return x; }
int16_t rt_i16(int16_t x) { return x; }
uint16_t rt_u16(uint16_t x) { return x; }
int32_t rt_i32(int32_t x) { return x; }
uint32_t rt_u32(uint32_t x) { return x; }
int64_t rt_i64(int64_t x) { return x; }
uint64_t rt_u64(uint64_t x) { return x; }
float rt_f32(float x) { return x; }
double rt_f64(double x) { return x; }
uint32_t rt_char(uint32_t x) { return x; }
"#,
    )
    .expect("write extremes_fixture.c");

    let fixture_obj = dir.path().join("extremes_fixture.o");
    let cc_fix = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror", "-c"])
        .arg(&fixture_c)
        .arg("-o")
        .arg(&fixture_obj)
        .output()
        .expect("compile extremes fixture");
    assert!(
        cc_fix.status.success(),
        "extremes fixture compile failed:\n{}",
        String::from_utf8_lossy(&cc_fix.stderr)
    );

    let driver_c = dir.path().join("extremes_driver.c");
    fs::write(
        &driver_c,
        r#"
#include <float.h>
#include <limits.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

extern bool koven_i1_call_rt_bool(bool x);
extern int8_t koven_i1_call_rt_i8(int8_t x);
extern uint8_t koven_i1_call_rt_u8(uint8_t x);
extern int16_t koven_i1_call_rt_i16(int16_t x);
extern uint16_t koven_i1_call_rt_u16(uint16_t x);
extern int32_t koven_i1_call_rt_i32(int32_t x);
extern uint32_t koven_i1_call_rt_u32(uint32_t x);
extern int64_t koven_i1_call_rt_i64(int64_t x);
extern uint64_t koven_i1_call_rt_u64(uint64_t x);
extern float koven_i1_call_rt_f32(float x);
extern double koven_i1_call_rt_f64(double x);
extern uint32_t koven_i1_call_rt_char(uint32_t x);

int main(void) {
    if (koven_i1_call_rt_bool(false) != false) return 1;
    if (koven_i1_call_rt_bool(true) != true) return 2;
    if (koven_i1_call_rt_i8(INT8_MIN) != INT8_MIN) return 3;
    if (koven_i1_call_rt_i8(INT8_MAX) != INT8_MAX) return 4;
    if (koven_i1_call_rt_u8(UINT8_MAX) != UINT8_MAX) return 5;
    if (koven_i1_call_rt_i16(INT16_MIN) != INT16_MIN) return 6;
    if (koven_i1_call_rt_i16(INT16_MAX) != INT16_MAX) return 7;
    if (koven_i1_call_rt_u16(UINT16_MAX) != UINT16_MAX) return 8;
    if (koven_i1_call_rt_i32(INT32_MIN) != INT32_MIN) return 9;
    if (koven_i1_call_rt_i32(INT32_MAX) != INT32_MAX) return 10;
    if (koven_i1_call_rt_u32(UINT32_MAX) != UINT32_MAX) return 11;
    if (koven_i1_call_rt_i64(INT64_MIN) != INT64_MIN) return 12;
    if (koven_i1_call_rt_i64(INT64_MAX) != INT64_MAX) return 13;
    if (koven_i1_call_rt_u64(UINT64_MAX) != UINT64_MAX) return 14;
    if (koven_i1_call_rt_f32(FLT_MIN) != FLT_MIN) return 15;
    if (koven_i1_call_rt_f64(DBL_MAX) != DBL_MAX) return 16;
    if (koven_i1_call_rt_char(0x10FFFFu) != 0x10FFFFu) return 17;
    printf("i1_extremes ok\n");
    return 0;
}
"#,
    )
    .expect("write extremes_driver.c");

    let exe = dir.path().join("extremes_driver");
    let link = Command::new("cc")
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror"])
        .arg(&driver_c)
        .arg(&import_obj)
        .arg(&fixture_obj)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("link extremes driver");
    assert!(
        link.status.success(),
        "extremes link failed:\n{}",
        String::from_utf8_lossy(&link.stderr)
    );

    let run = Command::new(&exe).output().expect("run extremes driver");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "i1_extremes ok"
    );
}

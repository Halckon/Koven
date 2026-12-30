//! End-to-end C ABI v0.1 export wrapper, library debug info, and bidirectional
//! static/shared C host verification.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::c_abi::{CExportSpec, CLibraryExportPlan, CTarget, plan_c_library_exports};
use crate::ssa::model::{EntityType, Operation, Origin, Program, SsaTypeKind, TerminatorKind};
use lang_frontend::source::SourceMap;

use super::*;

static NEXT_TMP_DIR: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn create(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "koven-c-abi-{prefix}-{}-{}",
            std::process::id(),
            NEXT_TMP_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn build_demo_c_abi_program() -> (Program, SourceMap, CLibraryExportPlan) {
    let mut sources = SourceMap::default();
    let source_id = sources
        .add_source(
            "demo_koven_lib.ko",
            "fun demo_first(a: Int, b: Int): Int = a\n",
        )
        .expect("add source");
    let origin = Origin::Source(sources.span(source_id, 0, 14).expect("span"));

    let mut program = Program::default();
    let module_id = program.add_module("demo_koven_lib");
    let module = program.module_mut(module_id).expect("module");

    let i8_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 8,
        signed: true,
    });
    let u8_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 8,
        signed: false,
    });
    let i16_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 16,
        signed: true,
    });
    let u16_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 16,
        signed: false,
    });
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let u32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: false,
    });
    let i64_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 64,
        signed: true,
    });
    let u64_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 64,
        signed: false,
    });
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);

    // 0. Unexported internal helper: must NEVER leak into dynamic library exports.
    let helper_id = module
        .add_function("koven_internal_select_left", vec![i32_ty], origin.clone())
        .expect("helper");
    {
        let f = module.function_mut(helper_id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Value(i32_ty), EntityType::Value(i32_ty)],
                origin.clone(),
            )
            .expect("entry");
        let left = value(f.block(entry).expect("b").parameters[0]);
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![left] },
            origin.clone(),
        )
        .expect("ret");
    }

    // 1. demo_first(left: i32, right: i32) -> i32 (delegates to internal helper)
    let first_id = module
        .add_function("first", vec![i32_ty], origin.clone())
        .expect("first");
    {
        let f = module.function_mut(first_id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Value(i32_ty), EntityType::Value(i32_ty)],
                origin.clone(),
            )
            .expect("entry");
        let params = f.block(entry).expect("b").parameters.clone();
        let res = append(
            f,
            entry,
            Operation::DirectCall {
                callee: helper_id,
                receiver: None,
                arguments: params,
            },
            vec![EntityType::Value(i32_ty)],
            &origin,
        );
        f.set_terminator(
            entry,
            TerminatorKind::Return {
                values: vec![value(res[0])],
            },
            origin.clone(),
        )
        .expect("ret");
    }

    // 2-5. Narrow integer sign/zero extension checks: i8/u8/i16/u16 -> i32/u32
    for (name, in_ty, out_ty) in [
        ("ext_i8", i8_ty, i32_ty),
        ("ext_u8", u8_ty, u32_ty),
        ("ext_i16", i16_ty, i32_ty),
        ("ext_u16", u16_ty, u32_ty),
    ] {
        let id = module
            .add_function(name, vec![out_ty], origin.clone())
            .expect(name);
        let f = module.function_mut(id).expect("f");
        let entry = f
            .add_block(vec![EntityType::Value(in_ty)], origin.clone())
            .expect("entry");
        let arg = value(f.block(entry).expect("b").parameters[0]);
        let converted = append(
            f,
            entry,
            Operation::CheckedIntegerConvert { operand: arg },
            vec![EntityType::Value(out_ty), EntityType::Value(bool_ty)],
            &origin,
        );
        f.set_terminator(
            entry,
            TerminatorKind::Return {
                values: vec![value(converted[0])],
            },
            origin.clone(),
        )
        .expect("ret");
    }

    // 6-7. 64-bit fixed-width integers
    for (name, ty) in [("first_i64", i64_ty), ("first_u64", u64_ty)] {
        let id = module
            .add_function(name, vec![ty], origin.clone())
            .expect(name);
        let f = module.function_mut(id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Value(ty), EntityType::Value(ty)],
                origin.clone(),
            )
            .expect("entry");
        let left = value(f.block(entry).expect("b").parameters[0]);
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![left] },
            origin.clone(),
        )
        .expect("ret");
    }

    // 8. Unit return (mapped to C void)
    let unit_id = module
        .add_function("unit_noop", vec![], origin.clone())
        .expect("unit_noop");
    {
        let f = module.function_mut(unit_id).expect("f");
        let entry = f.add_block(vec![], origin.clone()).expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            origin.clone(),
        )
        .expect("ret");
    }

    // 9. Multi-parameter boundary check (8 args: crosses SysV AMD64 6-reg limit & exercises AAPCS64 x0-x7)
    let pick8_id = module
        .add_function("pick_8th", vec![i32_ty], origin.clone())
        .expect("pick_8th");
    {
        let f = module.function_mut(pick8_id).expect("f");
        let entry = f
            .add_block(vec![EntityType::Value(i32_ty); 8], origin.clone())
            .expect("entry");
        let a7 = value(f.block(entry).expect("b").parameters[7]);
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![a7] },
            origin.clone(),
        )
        .expect("ret");
    }

    let specs = vec![
        CExportSpec::renamed("first", "demo_first"),
        CExportSpec::renamed("ext_i8", "demo_ext_i8"),
        CExportSpec::renamed("ext_u8", "demo_ext_u8"),
        CExportSpec::renamed("ext_i16", "demo_ext_i16"),
        CExportSpec::renamed("ext_u16", "demo_ext_u16"),
        CExportSpec::renamed("first_i64", "demo_first_i64"),
        CExportSpec::renamed("first_u64", "demo_first_u64"),
        CExportSpec::renamed("unit_noop", "demo_unit_noop"),
        CExportSpec::renamed("pick_8th", "demo_pick_8th"),
    ];
    let target = CTarget::host().expect("supported host target");
    let export_plan = plan_c_library_exports(target, module, &specs).expect("export plan");
    (program, sources, export_plan)
}

#[test]
fn c_export_wrappers_emit_expected_ir_extensions_and_library_debug_without_main() {
    let (program, sources, export_plan) = build_demo_c_abi_program();
    let ir = render_verified_library_program_with_debug(&program, &sources, &export_plan)
        .expect("verified library IR with debug");

    for needle in [
        "define internal i32 @f0.koven_internal_select_left(i32 %v0, i32 %v1)",
        "define i32 @demo_first(i32 %arg0, i32 %arg1)",
        "define i32 @demo_ext_i8(i8 signext %arg0)",
        "define i32 @demo_ext_u8(i8 zeroext %arg0)",
        "define i32 @demo_ext_i16(i16 signext %arg0)",
        "define i32 @demo_ext_u16(i16 zeroext %arg0)",
        "define i64 @demo_first_i64(i64 %arg0, i64 %arg1)",
        "define i64 @demo_first_u64(i64 %arg0, i64 %arg1)",
        "define void @demo_unit_noop()",
        "define i32 @demo_pick_8th(",
        "!DICompileUnit(",
    ] {
        assert_diagnostic!(ir.contains(needle), "missing `{needle}` in IR:\n{ir}");
    }
    assert_diagnostic!(
        !ir.contains("define i32 @main(") && !ir.contains("define void @main("),
        "library IR must not synthesize a fake main:\n{ir}"
    );
}

#[test]
fn end_to_end_static_shared_bidirectional_c_abi_and_two_lib_colink() {
    let (program, sources, export_plan) = build_demo_c_abi_program();
    let dir = TempDir::create("e2e");
    let obj_path = dir.join("demo_koven.o");
    let static_lib = dir.join("libdemo_koven.a");
    let shared_lib = if cfg!(target_os = "macos") {
        dir.join("libdemo_koven.dylib")
    } else {
        dir.join("libdemo_koven.so")
    };
    let header_path = dir.join("demo_koven_abi.h");

    // 1. Emit real PIC object with DWARF debug info (no main).
    emit_verified_library_object(&program, &sources, &export_plan, &obj_path)
        .expect("emit library object");
    fs::write(
        &header_path,
        export_plan.render_c_header("KOVEN_DEMO_C_ABI_H"),
    )
    .expect("write header");

    // 2. Archive static library (.a).
    let ar_out = Command::new("ar")
        .args(["rcs"])
        .arg(&static_lib)
        .arg(&obj_path)
        .output()
        .expect("ar rcs");
    assert!(
        ar_out.status.success(),
        "ar failed: {}",
        String::from_utf8_lossy(&ar_out.stderr)
    );

    // 3. Link shared library (.dylib / .so) with strict symbol whitelist.
    let cc = if cfg!(target_os = "macos") {
        "clang"
    } else {
        "cc"
    };
    let mut shared_cmd = Command::new(cc);
    shared_cmd.arg("-shared");
    if cfg!(target_os = "macos") {
        let sym_list = dir.join("exports.lst");
        fs::write(&sym_list, export_plan.render_macho_exported_symbols_list())
            .expect("write exports.lst");
        shared_cmd
            .arg(format!("-Wl,-exported_symbols_list,{}", sym_list.display()))
            .arg("-Wl,-install_name,@rpath/libdemo_koven.dylib");
    } else {
        let map_path = dir.join("exports.map");
        fs::write(
            &map_path,
            export_plan.render_elf_version_script("KOVEN_ABI_0_1"),
        )
        .expect("write exports.map");
        shared_cmd.arg(format!("-Wl,--version-script={}", map_path.display()));
    }
    let shared_out = shared_cmd
        .arg(&obj_path)
        .arg("-o")
        .arg(&shared_lib)
        .output()
        .expect("link shared lib");
    assert!(
        shared_out.status.success(),
        "shared link failed: {}",
        String::from_utf8_lossy(&shared_out.stderr)
    );

    // 4. Verify dynamic export whitelist (no internal helper, no main).
    let nm_out = if cfg!(target_os = "macos") {
        Command::new("nm")
            .args(["-gU"])
            .arg(&shared_lib)
            .output()
            .expect("nm -gU")
    } else {
        Command::new("nm")
            .args(["-D", "--defined-only"])
            .arg(&shared_lib)
            .output()
            .expect("nm -D")
    };
    assert!(nm_out.status.success());
    let nm_stdout = String::from_utf8_lossy(&nm_out.stdout);
    assert!(
        !nm_stdout.contains("koven_internal_select_left"),
        "internal helper leaked:\n{nm_stdout}"
    );
    assert!(
        !nm_stdout
            .lines()
            .any(|l| l.ends_with(" _main") || l.ends_with(" main")),
        "main leaked:\n{nm_stdout}"
    );
    for export in &export_plan.exports {
        assert!(
            nm_stdout.contains(&export.export_name),
            "missing exported symbol `{}` in:\n{nm_stdout}",
            export.export_name
        );
    }

    // 5. Compile independently compiled C half + C host client with -O0 -fno-lto.
    let c_impl_src = dir.join("c_impl_half.c");
    let c_impl_obj = dir.join("c_impl_half.o");
    fs::write(
        &c_impl_src,
        r#"#include <stdint.h>
int32_t c_impl_first(int32_t left, int32_t right) { (void)right; return left; }
int32_t c_impl_ext_i8(int8_t value) { return (int32_t)value; }
uint32_t c_impl_ext_u8(uint8_t value) { return (uint32_t)value; }
int32_t c_impl_pick_8th(int32_t a0, int32_t a1, int32_t a2, int32_t a3,
                        int32_t a4, int32_t a5, int32_t a6, int32_t a7) {
    (void)a0; (void)a1; (void)a2; (void)a3; (void)a4; (void)a5; (void)a6;
    return a7;
}
"#,
    )
    .expect("write c_impl_half.c");

    let host_src = dir.join("host_c_client.c");
    let host_obj = dir.join("host_c_client.o");
    fs::write(
        &host_src,
        r#"#include "demo_koven_abi.h"
#include <stdio.h>
#include <stdlib.h>

extern int32_t c_impl_first(int32_t left, int32_t right);
extern int32_t c_impl_ext_i8(int8_t value);
extern uint32_t c_impl_ext_u8(uint8_t value);
extern int32_t c_impl_pick_8th(int32_t a0, int32_t a1, int32_t a2, int32_t a3,
                               int32_t a4, int32_t a5, int32_t a6, int32_t a7);

#define ASSERT_EQ(expr, expected, label) \
    do { if ((expr) != (expected)) { fprintf(stderr, "FAIL: %s\n", (label)); exit(1); } } while (0)

int main(void) {
    ASSERT_EQ(demo_first(7, 11), 7, "demo_first(7, 11)");
    if (demo_first(11, 7) == 7) { fprintf(stderr, "FAIL: swapped args\n"); return 1; }

    ASSERT_EQ(demo_ext_i8(-5), -5, "demo_ext_i8(-5)");
    ASSERT_EQ(demo_ext_u8(250), 250u, "demo_ext_u8(250)");
    ASSERT_EQ(demo_ext_i16(-30000), -30000, "demo_ext_i16(-30000)");
    ASSERT_EQ(demo_ext_u16(60000), 60000u, "demo_ext_u16(60000)");

    ASSERT_EQ(demo_first_i64(-9000000000000LL, 42LL), -9000000000000LL, "demo_first_i64");
    ASSERT_EQ(demo_first_u64(18000000000000000000ULL, 1ULL), 18000000000000000000ULL, "demo_first_u64");

    demo_unit_noop();

    ASSERT_EQ(demo_pick_8th(1, 2, 3, 4, 5, 6, 7, 99), 99, "demo_pick_8th");
    if (demo_pick_8th(1, 2, 3, 4, 5, 6, 99, 7) == 99) { fprintf(stderr, "FAIL: swapped 7/8\n"); return 1; }

    ASSERT_EQ(c_impl_first(7, 11), 7, "c_impl_first");
    ASSERT_EQ(c_impl_ext_i8(-5), -5, "c_impl_ext_i8");
    ASSERT_EQ(c_impl_ext_u8(250), 250u, "c_impl_ext_u8");
    ASSERT_EQ(c_impl_pick_8th(10, 20, 30, 40, 50, 60, 70, 88), 88, "c_impl_pick_8th");
    return 0;
}
"#,
    )
    .expect("write host_c_client.c");

    for (src, obj) in [(&c_impl_src, &c_impl_obj), (&host_src, &host_obj)] {
        let out = Command::new(cc)
            .args([
                "-std=c11", "-O0", "-fno-lto", "-Wall", "-Wextra", "-Werror", "-I",
            ])
            .arg(&dir.0)
            .args(["-c"])
            .arg(src)
            .args(["-o"])
            .arg(obj)
            .output()
            .expect("compile C");
        assert!(
            out.status.success(),
            "compile {} failed: {}",
            src.display(),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // 6. Link and execute static host binary.
    let static_bin = dir.join("test_static");
    let out = Command::new(cc)
        .args(["-O0", "-fno-lto"])
        .arg(&host_obj)
        .arg(&c_impl_obj)
        .arg(&static_lib)
        .args(["-o"])
        .arg(&static_bin)
        .output()
        .expect("link static");
    assert!(
        out.status.success(),
        "static link failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run_static = Command::new(&static_bin).output().expect("run static");
    assert!(
        run_static.status.success(),
        "static host failed: {}",
        String::from_utf8_lossy(&run_static.stderr)
    );

    // 7. Link and execute shared host binary.
    let shared_bin = dir.join("test_shared");
    let out = Command::new(cc)
        .args(["-O0", "-fno-lto"])
        .arg(&host_obj)
        .arg(&c_impl_obj)
        .arg(format!("-L{}", dir.0.display()))
        .arg(format!("-Wl,-rpath,{}", dir.0.display()))
        .arg("-ldemo_koven")
        .args(["-o"])
        .arg(&shared_bin)
        .output()
        .expect("link shared");
    assert!(
        out.status.success(),
        "shared link failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run_shared = Command::new(&shared_bin).output().expect("run shared");
    assert!(
        run_shared.status.success(),
        "shared host failed: {}",
        String::from_utf8_lossy(&run_shared.stderr)
    );

    // 8. Two-Koven-static-library co-linking check: second library has the EXACT SAME
    // internal helper name `koven_internal_select_left` (internal linkage) + distinct export `demo_b_second`.
    let mut sources_b = SourceMap::default();
    let src_b = sources_b
        .add_source(
            "demo_koven_lib_b.ko",
            "fun second(a: Int, b: Int): Int = b\n",
        )
        .expect("source b");
    let origin_b = Origin::Source(sources_b.span(src_b, 0, 10).expect("span b"));
    let mut program_b = Program::default();
    let mod_b_id = program_b.add_module("demo_koven_lib_b");
    let mod_b = program_b.module_mut(mod_b_id).expect("mod_b");
    let i32_b = mod_b.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let helper_b = mod_b
        .add_function("koven_internal_select_left", vec![i32_b], origin_b.clone())
        .expect("helper_b");
    {
        let f = mod_b.function_mut(helper_b).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Value(i32_b), EntityType::Value(i32_b)],
                origin_b.clone(),
            )
            .expect("entry");
        let right = value(f.block(entry).expect("b").parameters[1]);
        f.set_terminator(
            entry,
            TerminatorKind::Return {
                values: vec![right],
            },
            origin_b.clone(),
        )
        .expect("ret");
    }
    let export_b = plan_c_library_exports(
        CTarget::host().expect("host"),
        mod_b,
        &[CExportSpec::renamed(
            "koven_internal_select_left",
            "demo_b_second",
        )],
    )
    .expect("plan b");
    let obj_b = dir.join("demo_koven_b.o");
    let static_lib_b = dir.join("libdemo_koven_b.a");
    emit_verified_library_object(&program_b, &sources_b, &export_b, &obj_b)
        .expect("emit lib b obj");
    let ar_b = Command::new("ar")
        .args(["rcs"])
        .arg(&static_lib_b)
        .arg(&obj_b)
        .output()
        .expect("ar b");
    assert!(ar_b.status.success());

    let colink_src = dir.join("colink_host.c");
    let colink_bin = dir.join("test_colink");
    fs::write(
        &colink_src,
        r#"#include "demo_koven_abi.h"
extern int32_t demo_b_second(int32_t left, int32_t right);
int main(void) {
    return (demo_first(7, 11) == 7 && demo_b_second(7, 11) == 11) ? 0 : 1;
}
"#,
    )
    .expect("write colink_host.c");
    let colink_out = Command::new(cc)
        .args(["-std=c11", "-O0", "-fno-lto", "-I"])
        .arg(&dir.0)
        .arg(&colink_src)
        .arg(&static_lib)
        .arg(&static_lib_b)
        .args(["-o"])
        .arg(&colink_bin)
        .output()
        .expect("colink");
    assert!(
        colink_out.status.success(),
        "two-library static colink failed: {}",
        String::from_utf8_lossy(&colink_out.stderr)
    );
    let run_colink = Command::new(&colink_bin).output().expect("run colink");
    assert!(
        run_colink.status.success(),
        "two-library colink runtime failed"
    );
}

#[test]
fn c_export_wrappers_emit_narrow_return_extensions_shared_loan_alloca_and_multi_alias_ir() {
    use crate::ssa::model::{EntityId, LoanKind, PlaceAccess};

    let mut sources = SourceMap::default();
    let source_id = sources
        .add_source("narrow_shared.ko", "fun ret_i8(x: Byte): Byte = x\n")
        .expect("add source");
    let origin = Origin::Source(sources.span(source_id, 0, 12).expect("span"));

    let mut program = Program::default();
    let module_id = program.add_module("narrow_shared_lib");
    let module = program.module_mut(module_id).expect("module");

    let i8_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 8,
        signed: true,
    });
    let u8_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 8,
        signed: false,
    });
    let i16_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 16,
        signed: true,
    });
    let u16_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 16,
        signed: false,
    });
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });

    for (name, ty) in [
        ("ret_i8", i8_ty),
        ("ret_u8", u8_ty),
        ("ret_i16", i16_ty),
        ("ret_u16", u16_ty),
    ] {
        let id = module
            .add_function(name, vec![ty], origin.clone())
            .expect(name);
        let f = module.function_mut(id).expect("f");
        let entry = f
            .add_block(vec![EntityType::Value(ty)], origin.clone())
            .expect("entry");
        let arg = value(f.block(entry).expect("b").parameters[0]);
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![arg] },
            origin.clone(),
        )
        .expect("ret");
    }

    // Shared-loan scalar parameter: wrapper must bridge by-value C int32_t via entry alloca + store.
    let shared_id = module
        .add_function("read_shared", vec![i32_ty], origin.clone())
        .expect("read_shared");
    {
        let f = module.function_mut(shared_id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: i32_ty,
                }],
                origin.clone(),
            )
            .expect("entry");
        let loan_id = match f.block(entry).expect("b").parameters[0] {
            EntityId::Loan(loan) => loan,
            other => panic!("expected loan parameter, got {other:?}"),
        };
        let loaded = append(
            f,
            entry,
            Operation::Read {
                source: PlaceAccess::Loan(loan_id),
            },
            vec![EntityType::Value(i32_ty)],
            &origin,
        );
        f.set_terminator(
            entry,
            TerminatorKind::Return {
                values: vec![value(loaded[0])],
            },
            origin.clone(),
        )
        .expect("ret");
    }

    let specs = vec![
        CExportSpec::renamed("ret_i8", "c_ret_i8"),
        CExportSpec::renamed("ret_u8", "c_ret_u8"),
        CExportSpec::renamed("ret_i16", "c_ret_i16"),
        CExportSpec::renamed("ret_u16", "c_ret_u16"),
        CExportSpec::renamed("read_shared", "c_shared_v1"),
        CExportSpec::renamed("read_shared", "c_shared_v2"),
    ];
    let target = CTarget::host().expect("supported host target");
    let export_plan = plan_c_library_exports(target, module, &specs).expect("export plan");
    let ir = render_verified_library_program_with_debug(&program, &sources, &export_plan)
        .expect("verified library IR with debug");

    for needle in [
        "define signext i8 @c_ret_i8(i8 signext %arg0)",
        "define zeroext i8 @c_ret_u8(i8 zeroext %arg0)",
        "define signext i16 @c_ret_i16(i16 signext %arg0)",
        "define zeroext i16 @c_ret_u16(i16 zeroext %arg0)",
        "define i32 @c_shared_v1(i32 %arg0)",
        "define i32 @c_shared_v2(i32 %arg0)",
        "define internal i32 @f4.read_shared(ptr ",
        "alloca i32",
        "store i32 %arg0, ptr",
        "!DICompileUnit(",
    ] {
        assert_diagnostic!(ir.contains(needle), "missing `{needle}` in IR:\n{ir}");
    }
    assert_diagnostic!(
        !ir.contains("define i32 @main(") && !ir.contains("define void @main("),
        "library IR must not synthesize main:\n{ir}"
    );
}

#[test]
fn c_export_wrappers_emit_v02_bool_float_double_and_shared_loan_alloca_ir() {
    use crate::ssa::model::{EntityId, LoanKind, PlaceAccess};

    let mut sources = SourceMap::default();
    let source_id = sources
        .add_source("v02_scalars.ko", "fun id_b(x: Boolean): Boolean = x\n")
        .expect("add source");
    let origin = Origin::Source(sources.span(source_id, 0, 12).expect("span"));

    let mut program = Program::default();
    let module_id = program.add_module("v02_scalars_lib");
    let module = program.module_mut(module_id).expect("module");

    let bool_ty = module.intern_type(SsaTypeKind::Boolean);
    let f32_ty = module.intern_type(SsaTypeKind::Float32);
    let f64_ty = module.intern_type(SsaTypeKind::Float64);

    for (name, ty) in [("id_bool", bool_ty), ("id_f32", f32_ty), ("id_f64", f64_ty)] {
        let id = module
            .add_function(name, vec![ty], origin.clone())
            .expect(name);
        let f = module.function_mut(id).expect("f");
        let entry = f
            .add_block(vec![EntityType::Value(ty)], origin.clone())
            .expect("entry");
        let arg = value(f.block(entry).expect("b").parameters[0]);
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![arg] },
            origin.clone(),
        )
        .expect("ret");
    }

    for (name, ty) in [
        ("shared_bool", bool_ty),
        ("shared_f32", f32_ty),
        ("shared_f64", f64_ty),
    ] {
        let id = module
            .add_function(name, vec![ty], origin.clone())
            .expect(name);
        let f = module.function_mut(id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: ty,
                }],
                origin.clone(),
            )
            .expect("entry");
        let loan_id = match f.block(entry).expect("b").parameters[0] {
            EntityId::Loan(loan) => loan,
            other => panic!("expected loan parameter, got {other:?}"),
        };
        let loaded = append(
            f,
            entry,
            Operation::Read {
                source: PlaceAccess::Loan(loan_id),
            },
            vec![EntityType::Value(ty)],
            &origin,
        );
        f.set_terminator(
            entry,
            TerminatorKind::Return {
                values: vec![value(loaded[0])],
            },
            origin.clone(),
        )
        .expect("ret");
    }

    let specs = vec![
        CExportSpec::renamed("id_bool", "c_id_bool"),
        CExportSpec::renamed("id_f32", "c_id_f32"),
        CExportSpec::renamed("id_f64", "c_id_f64"),
        CExportSpec::renamed("shared_bool", "c_shared_bool"),
        CExportSpec::renamed("shared_f32", "c_shared_f32"),
        CExportSpec::renamed("shared_f64", "c_shared_f64"),
    ];
    let target = CTarget::host().expect("supported host target");
    let export_plan = plan_c_library_exports(target, module, &specs).expect("export plan");
    let ir = render_verified_library_program_with_debug(&program, &sources, &export_plan)
        .expect("verified library IR with debug");

    for needle in [
        "define zeroext i1 @c_id_bool(i1 zeroext %arg0)",
        "define float @c_id_f32(float %arg0)",
        "define double @c_id_f64(double %arg0)",
        "define zeroext i1 @c_shared_bool(i1 zeroext %arg0)",
        "define float @c_shared_f32(float %arg0)",
        "define double @c_shared_f64(double %arg0)",
        "alloca i1",
        "store i1 %arg0, ptr",
        "alloca float",
        "store float %arg0, ptr",
        "alloca double",
        "store double %arg0, ptr",
    ] {
        assert_diagnostic!(ir.contains(needle), "missing `{needle}` in IR:\n{ir}");
    }
}

#[test]
fn c_export_wrappers_emit_v02_inout_pointer_null_check_and_entry_alloca_ir() {
    use crate::ssa::model::{EntityId, LoanKind, PlaceAccess};

    let mut sources = SourceMap::default();
    let source_id = sources
        .add_source(
            "v02_inout.ko",
            "fun set_i8(inout x: Byte, v: Byte): Unit { x = v }\n",
        )
        .expect("add source");
    let origin = Origin::Source(sources.span(source_id, 0, 12).expect("span"));

    let mut program = Program::default();
    let module_id = program.add_module("v02_inout_lib");
    let module = program.module_mut(module_id).expect("module");

    let i8_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 8,
        signed: true,
    });
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);

    // Module has ZERO internal aborts; wrapper must still synthesize abort helpers
    // and keep shared-loan alloca strictly in the entry block even after an inout param.
    let id = module
        .add_function("set_i8_from_shared", vec![bool_ty], origin.clone())
        .expect("set_i8_from_shared");
    {
        let f = module.function_mut(id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        target: i8_ty,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: i8_ty,
                    },
                    EntityType::Value(bool_ty),
                ],
                origin.clone(),
            )
            .expect("entry");
        let params = f.block(entry).expect("b").parameters.clone();
        let EntityId::Loan(dst_loan) = params[0] else {
            panic!("expected exclusive loan")
        };
        let EntityId::Loan(src_loan) = params[1] else {
            panic!("expected shared loan")
        };
        let loaded = append(
            f,
            entry,
            Operation::Read {
                source: PlaceAccess::Loan(src_loan),
            },
            vec![EntityType::Value(i8_ty)],
            &origin,
        );
        append(
            f,
            entry,
            Operation::LoanMutate {
                loan: dst_loan,
                value: value(loaded[0]),
            },
            vec![],
            &origin,
        );
        f.set_terminator(
            entry,
            TerminatorKind::Return {
                values: vec![value(params[2])],
            },
            origin.clone(),
        )
        .expect("ret");
    }

    let specs = vec![CExportSpec::renamed("set_i8_from_shared", "c_set_i8")];
    let target = CTarget::host().expect("supported host target");
    let export_plan = plan_c_library_exports(target, module, &specs).expect("export plan");
    let ir = render_verified_library_program_with_debug(&program, &sources, &export_plan)
        .expect("verified library IR with inout null check");

    for needle in [
        "define zeroext i1 @c_set_i8(ptr %arg0, i8 signext %arg1, i1 zeroext %arg2)",
        "icmp eq ptr %arg0, null",
        "null pointer passed to C ABI inout parameter",
        "alloca i8",
        "store i8 %arg1, ptr",
    ] {
        assert_diagnostic!(ir.contains(needle), "missing `{needle}` in IR:\n{ir}");
    }
    assert_diagnostic!(
        !ir.contains("ptr nonnull %arg0"),
        "inout pointer parameter must not carry nonnull attribute:\n{ir}"
    );
}

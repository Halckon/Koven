//! LLVM IR verification tests for C ABI v0.2 features:
//! Boolean/Float/Double scalars, `inout` scalar pointers, and read-only `String` views.

use crate::c_abi::{CExportSpec, CTarget, plan_c_library_exports};
use crate::ssa::model::{
    EntityId, EntityType, LoanKind, Operation, Origin, PlaceAccess, Program, SsaTypeKind,
    TerminatorKind,
};
use lang_frontend::source::SourceMap;

use super::*;

#[test]
fn c_export_wrappers_emit_v02_bool_float_double_and_shared_loan_alloca_ir() {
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
        "%arg0_slot = alloca i8",
        "%arg1_slot = alloca i8",
        "%arg0_in = load i8, ptr %arg0",
        "store i8 %arg0_in, ptr %arg0_slot",
        "store i8 %arg1, ptr %arg1_slot",
        "call i1 @f0.set_i8_from_shared(ptr %arg0_slot, ptr %arg1_slot, i1 %arg2)",
        "%arg0_out = load i8, ptr %arg0_slot",
        "store i8 %arg0_out, ptr %arg0",
    ] {
        assert_diagnostic!(ir.contains(needle), "missing `{needle}` in IR:\n{ir}");
    }
    assert_diagnostic!(
        !ir.contains("ptr nonnull %arg0"),
        "inout pointer parameter must not carry nonnull attribute:\n{ir}"
    );
}

#[test]
fn c_export_wrappers_emit_v02_string_view_checks_and_zero_copy_slot_ir() {
    let mut sources = SourceMap::default();
    let src = sources
        .add_source("v02_str.ko", "fun str_len(s: String): Int = s.length\n")
        .expect("source");
    let origin = Origin::Source(sources.span(src, 0, 12).expect("span"));
    let mut program = Program::default();
    let mid = program.add_module("v02_str_lib");
    let module = program.module_mut(mid).expect("module");
    let str_ty = module.add_string_owner_type();
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let id = module
        .add_function("str_len", vec![i32_ty], origin.clone())
        .expect("fn");
    {
        let f = module.function_mut(id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: str_ty,
                }],
                origin.clone(),
            )
            .expect("entry");
        let EntityId::Loan(loan) = f.block(entry).expect("b").parameters[0] else {
            panic!("loan")
        };
        let len = append(
            f,
            entry,
            Operation::StringByteLength { source: loan },
            vec![EntityType::Value(i32_ty)],
            &origin,
        );
        f.set_terminator(
            entry,
            TerminatorKind::Return {
                values: vec![value(len[0])],
            },
            origin.clone(),
        )
        .expect("ret");
    }
    let plan = plan_c_library_exports(
        CTarget::host().expect("host"),
        module,
        &[CExportSpec::renamed("str_len", "c_str_len")],
    )
    .expect("plan");
    let ir = render_verified_library_program_with_debug(&program, &sources, &plan)
        .expect("verified StringView IR");
    for needle in [
        "define i32 @c_str_len(ptr %arg0_ptr, i64 %arg0_len)",
        "@koven.utf8.error_offset",
        "@koven.zst.sentinel",
        "null pointer passed with non-zero length to C ABI String parameter",
        "byte length exceeds maximum Koven String length in C ABI parameter",
        "invalid UTF-8 passed to C ABI String parameter",
    ] {
        assert_diagnostic!(ir.contains(needle), "missing `{needle}` in IR:\n{ir}");
    }
    assert_diagnostic!(!ir.contains("ptr nonnull %arg0_ptr"), "{ir}");
}

#[test]
fn c_export_wrappers_emit_v02_string_buffer_return_checks_memcpy_and_drop_ir() {
    let mut sources = SourceMap::default();
    let src = sources
        .add_source("v02_str_out.ko", "fun greeting(): String = \"hello\"\n")
        .expect("source");
    let origin = Origin::Source(sources.span(src, 0, 12).expect("span"));
    let mut program = Program::default();
    let mid = program.add_module("v02_str_out_lib");
    let module = program.module_mut(mid).expect("module");
    let str_ty = module.add_string_owner_type();

    // Module has ZERO internal drops and ZERO internal aborts; the C export wrapper
    // must still synthesize `koven.drop.t...`, `free`, `abort`, and `llvm.memcpy`.
    let id = module
        .add_function("greeting", vec![str_ty], origin.clone())
        .expect("fn");
    {
        let f = module.function_mut(id).expect("f");
        let entry = f.add_block(vec![], origin.clone()).expect("entry");
        let lit = append(
            f,
            entry,
            Operation::StringLiteral {
                string: str_ty,
                bytes: b"hello".to_vec(),
            },
            vec![EntityType::Value(str_ty)],
            &origin,
        );
        f.set_terminator(
            entry,
            TerminatorKind::Return {
                values: vec![value(lit[0])],
            },
            origin.clone(),
        )
        .expect("ret");
    }

    let plan = plan_c_library_exports(
        CTarget::host().expect("host"),
        module,
        &[CExportSpec::renamed("greeting", "c_greeting")],
    )
    .expect("plan");
    let ir = render_verified_library_program_with_debug(&program, &sources, &plan)
        .expect("verified StringBuffer return IR");
    for needle in [
        "define i32 @c_greeting(ptr %out_ptr, i64 %out_cap, ptr %out_len)",
        "null out_len pointer passed to C ABI String return",
        "null out_ptr passed with non-zero out_cap to C ABI String return",
        "llvm.memcpy",
        "call void @koven.drop.t",
        "declare void @free(ptr)",
    ] {
        assert_diagnostic!(ir.contains(needle), "missing `{needle}` in IR:\n{ir}");
    }
    assert_diagnostic!(!ir.contains("ptr nonnull %out_ptr"), "{ir}");
    assert_diagnostic!(!ir.contains("ptr nonnull %out_len"), "{ir}");
}

#[test]
fn c_export_wrappers_emit_v03_char_unicode_validation_and_inout_slot_ir() {
    let mut sources = SourceMap::default();
    let src = sources
        .add_source("v03_char.ko", "fun id_c(c: Char): Char = c\n")
        .expect("source");
    let origin = Origin::Source(sources.span(src, 0, 12).expect("span"));
    let mut program = Program::default();
    let mid = program.add_module("v03_char_lib");
    let module = program.module_mut(mid).expect("module");
    let char_ty = module.intern_type(SsaTypeKind::Char);

    let id = module
        .add_function("id_char", vec![char_ty], origin.clone())
        .expect("fn");
    {
        let f = module.function_mut(id).expect("f");
        let entry = f
            .add_block(vec![EntityType::Value(char_ty)], origin.clone())
            .expect("entry");
        let arg = value(f.block(entry).expect("b").parameters[0]);
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![arg] },
            origin.clone(),
        )
        .expect("ret");
    }

    let plan = plan_c_library_exports(
        CTarget::host().expect("host"),
        module,
        &[CExportSpec::renamed("id_char", "c_id_char")],
    )
    .expect("plan");
    assert!(plan.has_char_input());
    assert!(plan.needs_runtime_abort());
    let ir = render_verified_library_program_with_debug(&program, &sources, &plan)
        .expect("verified Char IR");
    for needle in [
        "define i32 @c_id_char(i32 %arg0)",
        "icmp ugt i32 %arg0, 1114111",
        "and i32 %arg0, -2048",
        "icmp eq i32 %arg0_surrogate_mask, 55296",
        "invalid Unicode scalar value passed to C ABI Char parameter",
    ] {
        assert_diagnostic!(ir.contains(needle), "missing `{needle}` in IR:\n{ir}");
    }
}

#[test]
fn c_export_wrappers_emit_v03_nullable_scalar_param_and_out_val_ir() {
    let mut sources = SourceMap::default();
    let src = sources
        .add_source("v03_nullable.ko", "fun id_opt_char(c: Char?): Char? = c\n")
        .expect("source");
    let origin = Origin::Source(sources.span(src, 0, 12).expect("span"));
    let mut program = Program::default();
    let mid = program.add_module("v03_nullable_lib");
    let module = program.module_mut(mid).expect("module");
    let char_ty = module.intern_type(SsaTypeKind::Char);
    let opt_char_ty = module.intern_type(SsaTypeKind::InlineNullable {
        inner: char_ty,
        niche: false,
    });

    let id = module
        .add_function("id_opt_char", vec![opt_char_ty], origin.clone())
        .expect("fn");
    {
        let f = module.function_mut(id).expect("f");
        let entry = f
            .add_block(vec![EntityType::Value(opt_char_ty)], origin.clone())
            .expect("entry");
        let arg = value(f.block(entry).expect("b").parameters[0]);
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![arg] },
            origin.clone(),
        )
        .expect("ret");
    }

    let plan = plan_c_library_exports(
        CTarget::host().expect("host"),
        module,
        &[CExportSpec::renamed("id_opt_char", "c_id_opt_char")],
    )
    .expect("plan");
    assert!(plan.has_nullable_scalar_return());
    assert!(plan.has_char_input());
    assert!(plan.uses_bool());
    let ir = render_verified_library_program_with_debug(&program, &sources, &plan)
        .expect("verified nullable scalar IR");
    for needle in [
        "define zeroext i1 @c_id_opt_char(ptr %arg0, ptr %out_val)",
        "null out_val pointer passed to C ABI nullable scalar return",
        "invalid Unicode scalar value passed to C ABI Char parameter",
        "extractvalue %koven.nullable.",
        "ret i1 %ret_present",
    ] {
        assert_diagnostic!(ir.contains(needle), "missing `{needle}` in IR:\n{ir}");
    }
    assert_diagnostic!(!ir.contains("ptr nonnull %arg0"), "{ir}");
    assert_diagnostic!(!ir.contains("ptr nonnull %out_val"), "{ir}");
}

#[test]
fn c_export_wrappers_emit_v03_scalar_slice_view_guards_and_aligned_sentinel_ir() {
    use crate::ssa::model::SequentialContainerKind;

    let mut sources = SourceMap::default();
    let src = sources
        .add_source(
            "v03_slice.ko",
            "fun len_f64(xs: Array<Double>): Int = xs.size\n",
        )
        .expect("source");
    let origin = Origin::Source(sources.span(src, 0, 12).expect("span"));
    let mut program = Program::default();
    let mid = program.add_module("v03_slice_lib");
    let module = program.module_mut(mid).expect("module");
    let f64_ty = module.intern_type(SsaTypeKind::Float64);
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let arr_f64_ty = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::Array,
        element: f64_ty,
    });

    let id = module
        .add_function("len_f64", vec![i32_ty], origin.clone())
        .expect("fn");
    {
        let f = module.function_mut(id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: arr_f64_ty,
                }],
                origin.clone(),
            )
            .expect("entry");
        let zero = append(
            f,
            entry,
            Operation::Constant(crate::ssa::model::ScalarConstant::Integer(0)),
            vec![EntityType::Value(i32_ty)],
            &origin,
        );
        f.set_terminator(
            entry,
            TerminatorKind::Return {
                values: vec![value(zero[0])],
            },
            origin.clone(),
        )
        .expect("ret");
    }

    let plan = plan_c_library_exports(
        CTarget::host().expect("host"),
        module,
        &[CExportSpec::renamed("len_f64", "c_len_f64")],
    )
    .expect("plan");
    assert!(plan.has_scalar_slice_view());
    assert_eq!(plan.min_sentinel_alignment(), 8);
    let ir = render_verified_library_program_with_debug(&program, &sources, &plan)
        .expect("verified ScalarSliceView IR");
    for needle in [
        "define i32 @c_len_f64(ptr %arg0_ptr, i64 %arg0_len)",
        "@koven.zst.sentinel = private constant i8 0, align 8",
        "null pointer passed with non-zero length to C ABI sequence parameter",
        "element count exceeds maximum Koven sequence length in C ABI parameter",
        "misaligned pointer passed to C ABI sequence parameter",
    ] {
        assert_diagnostic!(ir.contains(needle), "missing `{needle}` in IR:\n{ir}");
    }
    assert_diagnostic!(!ir.contains("ptr nonnull %arg0_ptr"), "{ir}");
}

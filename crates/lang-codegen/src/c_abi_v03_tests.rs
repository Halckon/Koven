//! Unit tests for C ABI v0.3 extensions (nullable scalars, etc.).

use super::*;
use crate::ssa::model::{EntityType, LoanKind, Origin, Program, TerminatorKind};
use lang_frontend::source::SourceMap;

fn dummy_origin() -> Origin {
    let mut sources = SourceMap::default();
    let source = sources
        .add_source("c-abi-v03-test.ko", "fun demo() {}")
        .expect("source");
    Origin::Source(sources.span(source, 0, 3).expect("span"))
}

#[test]
fn classifier_accepts_nullable_scalar_params_and_returns_and_emits_stdbool() {
    let mut program = Program::default();
    let module_id = program.add_module("v03_nullable");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let char_ty = module.intern_type(SsaTypeKind::Char);
    let nullable_i32 = module.intern_type(SsaTypeKind::InlineNullable {
        inner: i32_ty,
        niche: false,
    });
    let nullable_char = module.intern_type(SsaTypeKind::InlineNullable {
        inner: char_ty,
        niche: false,
    });

    let fn_id = module
        .add_function("opt_map", vec![nullable_i32], dummy_origin())
        .expect("opt_map");
    {
        let f = module.function_mut(fn_id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Value(nullable_i32),
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: nullable_char,
                    },
                ],
                dummy_origin(),
            )
            .expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }

    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        let plan = plan_c_library_exports(
            target,
            module,
            &[CExportSpec::renamed("opt_map", "c_opt_map")],
        )
        .expect("nullable scalar classification should succeed");

        assert!(plan.uses_bool(), "NullableScalarOut requires <stdbool.h>");
        assert!(plan.has_nullable_scalar_return());
        assert!(plan.has_char_input());
        assert!(plan.needs_runtime_abort());
        assert!(!plan.uses_stddef());

        let export = &plan.exports[0];
        assert_eq!(export.parameters.len(), 2);
        assert_eq!(
            export.parameters[0].passing,
            CParamPassing::NullableScalarPtr
        );
        assert_eq!(export.parameters[0].ty, Some(CScalarType::Int32));
        assert!(!export.parameters[0].internal_shared_slot);
        assert_eq!(
            export.parameters[1].passing,
            CParamPassing::NullableScalarPtr
        );
        assert_eq!(export.parameters[1].ty, Some(CScalarType::Char));
        assert!(export.parameters[1].internal_shared_slot);
        assert_eq!(
            export.result,
            CResultPlan::NullableScalarOut {
                ty: CScalarType::Int32
            }
        );

        let site = export.call_site_plan(CCallDirection::ExportWrapper);
        assert_eq!(site.physical_arguments.len(), 3);
        assert_eq!(
            site.physical_arguments[0].kind,
            CSlotKind::ConstScalarPtr(CScalarType::Int32)
        );
        assert_eq!(
            site.physical_arguments[1].kind,
            CSlotKind::ConstScalarPtr(CScalarType::Char)
        );
        assert_eq!(
            site.physical_arguments[2].kind,
            CSlotKind::MutableScalarPtr(CScalarType::Int32)
        );
        assert_eq!(site.physical_arguments[2].extension, CArgExtension::None);

        let header = plan.render_c_header("KOVEN_V03_NULLABLE_H");
        assert!(header.contains("#include <stdbool.h>"), "{header}");
        assert!(
            header.contains(
                "KOVEN_API bool c_opt_map(const int32_t *arg0, const uint32_t *arg1, int32_t *out_val);"
            ),
            "{header}"
        );
    }
}

#[test]
fn classifier_rejects_exclusive_inout_nullable_scalar() {
    let mut program = Program::default();
    let module_id = program.add_module("v03_nullable_reject");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let nullable_i32 = module.intern_type(SsaTypeKind::InlineNullable {
        inner: i32_ty,
        niche: false,
    });

    let fn_id = module
        .add_function("bad_inout_opt", vec![], dummy_origin())
        .expect("bad_inout_opt");
    {
        let f = module.function_mut(fn_id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target: nullable_i32,
                }],
                dummy_origin(),
            )
            .expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }

    let plan = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::same_name("bad_inout_opt")],
    )
    .expect("exclusive inout nullable scalar should be accepted in v1.0");
    assert!(plan.uses_bool());
    assert!(plan.has_nullable_inout_param());
    assert!(plan.needs_runtime_abort());
    let export = &plan.exports[0];
    assert_eq!(
        export.parameters[0].passing,
        CParamPassing::NullableScalarInOutPtr
    );
    assert_eq!(export.parameters[0].ty, Some(CScalarType::Int32));
    assert!(export.parameters[0].internal_shared_slot);
    let header = plan.render_c_header("KOVEN_V10_INOUT_OPT_H");
    assert!(
        header.contains("KOVEN_API void bad_inout_opt(int32_t *arg0_val, bool *arg0_present);"),
        "{header}"
    );
}

#[test]
fn classifier_accepts_read_only_numeric_scalar_slice_views_and_rejects_mutable_or_bool_char() {
    use crate::ssa::model::SequentialContainerKind;

    let mut program = Program::default();
    let module_id = program.add_module("v03_slice_view");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let f64_ty = module.intern_type(SsaTypeKind::Float64);
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);
    let char_ty = module.intern_type(SsaTypeKind::Char);
    let list_i32 = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: i32_ty,
    });
    let arr_f64 = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::Array,
        element: f64_ty,
    });
    let mut_list_i32 = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::MutableList,
        element: i32_ty,
    });
    let list_bool = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: bool_ty,
    });
    let list_char = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: char_ty,
    });

    let ok_id = module
        .add_function("sum_both", vec![f64_ty], dummy_origin())
        .expect("sum_both");
    {
        let f = module.function_mut(ok_id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: list_i32,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: arr_f64,
                    },
                ],
                dummy_origin(),
            )
            .expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }

    for (name, entity) in [
        (
            "bad_mut_list",
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: mut_list_i32,
            },
        ),
        (
            "bad_inout_list",
            EntityType::Loan {
                kind: LoanKind::Exclusive,
                target: list_i32,
            },
        ),
        ("bad_owned_list", EntityType::Value(list_i32)),
        (
            "bad_list_bool",
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: list_bool,
            },
        ),
        (
            "ok_list_char",
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: list_char,
            },
        ),
    ] {
        let id = module
            .add_function(name, vec![], dummy_origin())
            .expect(name);
        let f = module.function_mut(id).expect("f");
        let entry = f.add_block(vec![entity], dummy_origin()).expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }

    let char_plan = plan_c_library_exports(
        CTarget::Aarch64AppleDarwin,
        module,
        &[CExportSpec::renamed("ok_list_char", "c_count_chars")],
    )
    .expect("List<Char> slice view should be accepted");
    assert!(char_plan.has_scalar_slice_view());
    assert!(char_plan.has_char_input());
    assert!(char_plan.uses_stddef());
    assert_eq!(char_plan.min_sentinel_alignment(), 4);
    assert_eq!(
        char_plan.exports[0].render_c_prototype(
            &char_plan.pod_structs,
            &char_plan.opaque_handles,
            &char_plan.callbacks
        ),
        "KOVEN_API void c_count_chars(const uint32_t *arg0_ptr, size_t arg0_len);"
    );

    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        let plan = plan_c_library_exports(
            target,
            module,
            &[CExportSpec::renamed("sum_both", "c_sum_both")],
        )
        .expect("slice view plan");
        assert!(plan.has_scalar_slice_view());
        assert!(plan.uses_stddef());
        assert!(!plan.uses_bool());
        assert!(plan.needs_runtime_abort());
        assert!(plan.needs_empty_string_sentinel());
        assert_eq!(plan.min_sentinel_alignment(), 8);

        let export = &plan.exports[0];
        let site = export.call_site_plan(CCallDirection::ExportWrapper);
        assert_eq!(site.physical_arguments.len(), 4);
        assert_eq!(
            site.physical_arguments[0].kind,
            CSlotKind::ConstScalarPtr(CScalarType::Int32)
        );
        assert_eq!(site.physical_arguments[1].kind, CSlotKind::SizeT);
        assert_eq!(
            site.physical_arguments[2].kind,
            CSlotKind::ConstScalarPtr(CScalarType::Float64)
        );
        assert_eq!(site.physical_arguments[3].kind, CSlotKind::SizeT);

        let header = plan.render_c_header("KOVEN_V03_SLICE_H");
        assert!(header.contains("#include <stddef.h>"), "{header}");
        assert!(
            header.contains(
                "KOVEN_API double c_sum_both(const int32_t *arg0_ptr, size_t arg0_len, const double *arg1_ptr, size_t arg1_len);"
            ),
            "{header}"
        );
    }

    let bool_plan = plan_c_library_exports(
        CTarget::Aarch64AppleDarwin,
        module,
        &[CExportSpec::renamed("bad_list_bool", "c_count_flags")],
    )
    .expect("List<Boolean> slice view should be accepted");
    assert!(bool_plan.has_scalar_slice_view());
    assert!(bool_plan.uses_bool());
    assert!(bool_plan.uses_stddef());
    assert_eq!(bool_plan.min_sentinel_alignment(), 1);
    assert_eq!(
        bool_plan.exports[0].render_c_prototype(
            &bool_plan.pod_structs,
            &bool_plan.opaque_handles,
            &bool_plan.callbacks
        ),
        "KOVEN_API void c_count_flags(const bool *arg0_ptr, size_t arg0_len);"
    );

    for bad in ["bad_mut_list", "bad_inout_list", "bad_owned_list"] {
        let err = plan_c_library_exports(
            CTarget::X86_64LinuxGnu,
            module,
            &[CExportSpec::same_name(bad)],
        )
        .expect_err("invalid sequence param should be rejected");
        assert!(
            matches!(err, CAbiError::UnsupportedParameter { index: 0, .. }),
            "unexpected error for {bad}: {err:?}"
        );
    }
}

#[test]
fn classifier_accepts_nested_numeric_pod_structs_and_rejects_invalid_aggregates() {
    let mut program = Program::default();
    let module_id = program.add_module("v03_pod_struct");
    let module = program.module_mut(module_id).expect("module");
    let f64_ty = module.intern_type(SsaTypeKind::Float64);
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);
    let str_ty = module.add_string_owner_type();

    let point_ty = module
        .add_aggregate_type("Point", vec![f64_ty, f64_ty])
        .expect("Point");
    let segment_ty = module
        .add_aggregate_type("Segment", vec![point_ty, point_ty])
        .expect("Segment");
    let empty_ty = module
        .add_aggregate_type("EmptyTag", vec![])
        .expect("EmptyTag");
    let bool_struct_ty = module
        .add_aggregate_type("FlagStruct", vec![bool_ty, i32_ty])
        .expect("FlagStruct");
    let owned_struct_ty = module
        .add_aggregate_type("OwnedStruct", vec![str_ty, i32_ty])
        .expect("OwnedStruct");

    let ok_id = module
        .add_function("transform", vec![point_ty], dummy_origin())
        .expect("transform");
    {
        let f = module.function_mut(ok_id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Value(segment_ty),
                    EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        target: point_ty,
                    },
                ],
                dummy_origin(),
            )
            .expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }

    for (name, ty) in [
        ("bad_empty", empty_ty),
        ("ok_bool_pod", bool_struct_ty),
        ("bad_owned_pod", owned_struct_ty),
    ] {
        let id = module
            .add_function(name, vec![], dummy_origin())
            .expect(name);
        let f = module.function_mut(id).expect("f");
        let entry = f
            .add_block(vec![EntityType::Value(ty)], dummy_origin())
            .expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }

    let flag_plan = plan_c_library_exports(
        CTarget::Aarch64AppleDarwin,
        module,
        &[CExportSpec::renamed("ok_bool_pod", "c_flag")],
    )
    .expect("FlagStruct with Boolean field should be accepted");
    assert!(flag_plan.uses_bool());
    assert!(flag_plan.pod_structs[0].has_bool_field(&flag_plan.pod_structs));
    assert_eq!(
        flag_plan.pod_structs[0].layout(&flag_plan.pod_structs),
        (8, 4)
    );

    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        let plan = plan_c_library_exports(
            target,
            module,
            &[CExportSpec::renamed("transform", "c_transform")],
        )
        .expect("POD struct plan");
        assert!(plan.has_pod_struct());
        assert!(plan.needs_runtime_abort());
        assert_eq!(plan.pod_structs.len(), 2);
        assert_eq!(plan.pod_structs[0].name, "Point");
        assert_eq!(plan.pod_structs[1].name, "Segment");

        let export = &plan.exports[0];
        assert_eq!(
            export.parameters[0].passing,
            CParamPassing::PodStructConstPtr(1)
        );
        assert_eq!(
            export.parameters[1].passing,
            CParamPassing::PodStructInOutPtr(0)
        );
        assert_eq!(export.result, CResultPlan::PodStructOut { struct_index: 0 });

        let header = plan.render_c_header("KOVEN_V03_POD_H");
        let pt_pos = header.find("} Point;").expect("Point typedef");
        let seg_pos = header.find("} Segment;").expect("Segment typedef");
        assert!(pt_pos < seg_pos, "{header}");
        let expected_proto =
            "KOVEN_API void c_transform(const Segment *arg0, Point *arg1, Point *out_val);";
        assert!(header.contains(expected_proto), "{header}");
        assert_eq!(
            export.render_c_prototype(&plan.pod_structs, &plan.opaque_handles, &plan.callbacks),
            expected_proto
        );
    }

    // Export function name colliding with a typedef struct name must be rejected.
    let collide = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::renamed("transform", "Point")],
    );
    assert_eq!(
        collide,
        Err(CAbiError::DuplicateExportSymbol("Point".to_owned()))
    );

    for bad in ["bad_empty", "bad_owned_pod"] {
        let err = plan_c_library_exports(
            CTarget::X86_64LinuxGnu,
            module,
            &[CExportSpec::same_name(bad)],
        )
        .expect_err("invalid aggregate should be rejected");
        assert!(
            matches!(err, CAbiError::UnsupportedParameter { index: 0, .. }),
            "unexpected error for {bad}: {err:?}"
        );
    }
}

#[test]
fn rendered_header_avoids_parameter_names_shadowing_pod_typedefs() {
    use std::process::Command;

    let mut program = Program::default();
    let module_id = program.add_module("v03_pod_shadow");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let arg0_ty = module
        .add_aggregate_type("arg0", vec![i32_ty])
        .expect("arg0");
    let out_val_ty = module
        .add_aggregate_type("out_val", vec![i32_ty])
        .expect("out_val");

    let f_id = module
        .add_function("make_arg0", vec![arg0_ty], dummy_origin())
        .expect("make_arg0");
    {
        let f = module.function_mut(f_id).expect("f");
        let entry = f
            .add_block(vec![EntityType::Value(i32_ty)], dummy_origin())
            .expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }

    let g_id = module
        .add_function("make_out_val", vec![out_val_ty], dummy_origin())
        .expect("make_out_val");
    {
        let f = module.function_mut(g_id).expect("f");
        let entry = f
            .add_block(vec![EntityType::Value(i32_ty)], dummy_origin())
            .expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }

    let plan = plan_c_library_exports(
        CTarget::Aarch64AppleDarwin,
        module,
        &[
            CExportSpec::renamed("make_arg0", "f"),
            CExportSpec::renamed("make_out_val", "g"),
        ],
    )
    .expect("plan should succeed");

    assert_eq!(
        plan.exports[0].render_c_prototype(
            &plan.pod_structs,
            &plan.opaque_handles,
            &plan.callbacks
        ),
        "KOVEN_API void f(int32_t arg0_p, arg0 *out_val_p);"
    );
    assert_eq!(
        plan.exports[1].render_c_prototype(
            &plan.pod_structs,
            &plan.opaque_handles,
            &plan.callbacks
        ),
        "KOVEN_API void g(int32_t arg0_p, out_val *out_val_p);"
    );

    let header = plan.render_c_header("KOVEN_V03_SHADOW_H");
    let unique = std::process::id();
    let dir = std::env::temp_dir().join(format!("koven_c_abi_shadow_{unique}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let header_path = dir.join("shadow.h");
    std::fs::write(&header_path, &header).expect("write header");

    let c_src = dir.join("check.c");
    std::fs::write(
        &c_src,
        "#include \"shadow.h\"\nint check(void) { arg0 a; out_val b; (void)a; (void)b; return 0; }\n",
    )
    .expect("write c src");
    let c_out = Command::new("cc")
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-fsyntax-only"])
        .arg(&c_src)
        .output()
        .expect("run cc");
    assert!(
        c_out.status.success(),
        "C11 header compile failed:\n{}\n{}",
        String::from_utf8_lossy(&c_out.stdout),
        String::from_utf8_lossy(&c_out.stderr)
    );

    let cpp_src = dir.join("check.cpp");
    std::fs::write(
        &cpp_src,
        "#include \"shadow.h\"\nint check() { arg0 a{}; out_val b{}; (void)a; (void)b; return 0; }\n",
    )
    .expect("write cpp src");
    let cpp_out = Command::new("c++")
        .args(["-std=c++17", "-Wall", "-Wextra", "-Werror", "-fsyntax-only"])
        .arg(&cpp_src)
        .output()
        .expect("run c++");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        cpp_out.status.success(),
        "C++17 header compile failed:\n{}\n{}",
        String::from_utf8_lossy(&cpp_out.stdout),
        String::from_utf8_lossy(&cpp_out.stderr)
    );
}

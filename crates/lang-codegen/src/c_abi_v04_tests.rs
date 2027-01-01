//! Unit tests for C ABI v0.4 extensions (read-only POD struct sequence views).

use super::*;
use crate::ssa::model::{
    EntityType, LoanKind, Origin, Program, SequentialContainerKind, TerminatorKind,
};
use lang_frontend::source::SourceMap;

fn dummy_origin() -> Origin {
    let mut sources = SourceMap::default();
    let source = sources
        .add_source("c-abi-v04-test.ko", "fun demo() {}")
        .expect("source");
    Origin::Source(sources.span(source, 0, 3).expect("span"))
}

#[test]
fn pod_struct_layout_computes_natural_size_and_alignment() {
    let mut program = Program::default();
    let module_id = program.add_module("v04_layout");
    let module = program.module_mut(module_id).expect("module");
    let mut dummy_ty = |_| module.intern_type(SsaTypeKind::Float64);
    let point = CPodStructDef {
        name: "Point".to_owned(),
        ssa_type: dummy_ty(0),
        fields: vec![
            CPodField {
                name: "x".to_owned(),
                ty: CPodFieldType::Scalar(CScalarType::Float64),
            },
            CPodField {
                name: "y".to_owned(),
                ty: CPodFieldType::Scalar(CScalarType::Float64),
            },
        ],
    };
    let segment = CPodStructDef {
        name: "Segment".to_owned(),
        ssa_type: dummy_ty(1),
        fields: vec![
            CPodField {
                name: "a".to_owned(),
                ty: CPodFieldType::Struct(0),
            },
            CPodField {
                name: "b".to_owned(),
                ty: CPodFieldType::Struct(0),
            },
        ],
    };
    let padded = CPodStructDef {
        name: "Padded".to_owned(),
        ssa_type: dummy_ty(2),
        fields: vec![
            CPodField {
                name: "tag".to_owned(),
                ty: CPodFieldType::Scalar(CScalarType::Int8),
            },
            CPodField {
                name: "value".to_owned(),
                ty: CPodFieldType::Scalar(CScalarType::Int64),
            },
        ],
    };
    let tail_padded = CPodStructDef {
        name: "TailPadded".to_owned(),
        ssa_type: dummy_ty(3),
        fields: vec![
            CPodField {
                name: "value".to_owned(),
                ty: CPodFieldType::Scalar(CScalarType::Int64),
            },
            CPodField {
                name: "tag".to_owned(),
                ty: CPodFieldType::Scalar(CScalarType::Int8),
            },
        ],
    };

    let defs = vec![point, segment, padded, tail_padded];
    assert_eq!(defs[0].layout(&defs), (16, 8));
    assert_eq!(defs[1].layout(&defs), (32, 8));
    assert_eq!(defs[2].layout(&defs), (16, 8));
    assert_eq!(defs[3].layout(&defs), (16, 8));
}

#[test]
fn classifier_accepts_read_only_pod_struct_slice_views_and_rejects_invalid_forms() {
    let mut program = Program::default();
    let module_id = program.add_module("v04_pod_slice");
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
    let flag_struct_ty = module
        .add_aggregate_type("FlagStruct", vec![bool_ty, i32_ty])
        .expect("FlagStruct");
    let owned_struct_ty = module
        .add_aggregate_type("OwnedStruct", vec![str_ty, i32_ty])
        .expect("OwnedStruct");

    let list_point = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: point_ty,
    });
    let arr_segment = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::Array,
        element: segment_ty,
    });
    let mut_list_point = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::MutableList,
        element: point_ty,
    });
    let list_flag = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: flag_struct_ty,
    });
    let list_owned = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: owned_struct_ty,
    });

    let ok_id = module
        .add_function("measure_all", vec![f64_ty], dummy_origin())
        .expect("measure_all");
    {
        let f = module.function_mut(ok_id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: list_point,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: arr_segment,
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
            "bad_mut_list_pod",
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: mut_list_point,
            },
        ),
        (
            "bad_inout_list_pod",
            EntityType::Loan {
                kind: LoanKind::Exclusive,
                target: list_point,
            },
        ),
        ("bad_owned_list_pod", EntityType::Value(list_point)),
        (
            "bad_list_flag_struct",
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: list_flag,
            },
        ),
        (
            "bad_list_owned_struct",
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: list_owned,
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

    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        let plan = plan_c_library_exports(
            target,
            module,
            &[CExportSpec::renamed("measure_all", "c_measure_all")],
        )
        .expect("POD struct slice view plan");
        assert!(plan.has_pod_slice_view());
        assert!(plan.has_pod_struct());
        assert!(plan.uses_stddef());
        assert!(!plan.uses_bool());
        assert!(plan.needs_runtime_abort());
        assert!(plan.needs_empty_string_sentinel());
        assert_eq!(plan.min_sentinel_alignment(), 8);

        let export = &plan.exports[0];
        assert_eq!(
            export.parameters[0].passing,
            CParamPassing::PodStructSliceView(0)
        );
        assert_eq!(
            export.parameters[1].passing,
            CParamPassing::PodStructSliceView(1)
        );

        let site = export.call_site_plan(CCallDirection::ExportWrapper);
        assert_eq!(site.physical_arguments.len(), 4);
        assert_eq!(
            site.physical_arguments[0].kind,
            CSlotKind::ConstStructPtr(0)
        );
        assert_eq!(site.physical_arguments[1].kind, CSlotKind::SizeT);
        assert_eq!(
            site.physical_arguments[2].kind,
            CSlotKind::ConstStructPtr(1)
        );
        assert_eq!(site.physical_arguments[3].kind, CSlotKind::SizeT);

        let expected_proto = "KOVEN_API double c_measure_all(const Point *arg0_ptr, size_t arg0_len, const Segment *arg1_ptr, size_t arg1_len);";
        let header = plan.render_c_header("KOVEN_V04_POD_SLICE_H");
        assert!(header.contains("#include <stddef.h>"), "{header}");
        assert!(header.contains(expected_proto), "{header}");
        assert_eq!(
            export.render_c_prototype(&plan.pod_structs, &plan.opaque_handles, &plan.callbacks),
            expected_proto
        );
    }

    for bad in [
        "bad_mut_list_pod",
        "bad_inout_list_pod",
        "bad_owned_list_pod",
        "bad_list_owned_struct",
    ] {
        let err = plan_c_library_exports(
            CTarget::X86_64LinuxGnu,
            module,
            &[CExportSpec::same_name(bad)],
        )
        .expect_err("invalid POD slice param should be rejected");
        assert!(
            matches!(err, CAbiError::UnsupportedParameter { index: 0, .. }),
            "unexpected error for {bad}: {err:?}"
        );
    }
    let flag_slice_plan = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::renamed("bad_list_flag_struct", "c_flag_slice")],
    )
    .expect("read-only POD slice with Boolean field should be accepted");
    assert!(flag_slice_plan.has_pod_slice_view());
    assert!(flag_slice_plan.uses_bool());
}

#[test]
fn pod_slice_view_avoids_shadowing_typedef_named_arg0_ptr() {
    let mut program = Program::default();
    let module_id = program.add_module("v04_pod_slice_shadow");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let shadow_ty = module
        .add_aggregate_type("arg0_ptr", vec![i32_ty])
        .expect("arg0_ptr");
    let list_shadow = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: shadow_ty,
    });

    let f_id = module
        .add_function("consume_shadows", vec![i32_ty], dummy_origin())
        .expect("consume_shadows");
    {
        let f = module.function_mut(f_id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: list_shadow,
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
        CTarget::Aarch64AppleDarwin,
        module,
        &[CExportSpec::renamed("consume_shadows", "c_consume")],
    )
    .expect("plan");

    let proto = plan.exports[0].render_c_prototype(
        &plan.pod_structs,
        &plan.opaque_handles,
        &plan.callbacks,
    );
    assert_eq!(
        proto,
        "KOVEN_API int32_t c_consume(const arg0_ptr *arg0_p1_ptr, size_t arg0_p1_len);"
    );
}

#[test]
fn classifier_accepts_nullable_pod_struct_params_and_returns_and_rejects_inout() {
    let mut program = Program::default();
    let module_id = program.add_module("v04_nullable_pod");
    let module = program.module_mut(module_id).expect("module");
    let f64_ty = module.intern_type(SsaTypeKind::Float64);
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);

    let point_ty = module
        .add_aggregate_type("Point", vec![f64_ty, f64_ty])
        .expect("Point");
    let opt_point_ty = module.intern_type(SsaTypeKind::InlineNullable {
        inner: point_ty,
        niche: false,
    });
    let flag_ty = module
        .add_aggregate_type("FlagStruct", vec![bool_ty, i32_ty])
        .expect("FlagStruct");
    let opt_flag_ty = module.intern_type(SsaTypeKind::InlineNullable {
        inner: flag_ty,
        niche: false,
    });

    let ok_id = module
        .add_function("shift_opt", vec![opt_point_ty], dummy_origin())
        .expect("shift_opt");
    {
        let f = module.function_mut(ok_id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Value(opt_point_ty),
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: opt_point_ty,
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
            "bad_inout_opt_pod",
            EntityType::Loan {
                kind: LoanKind::Exclusive,
                target: opt_point_ty,
            },
        ),
        ("bad_opt_flag", EntityType::Value(opt_flag_ty)),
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

    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        let plan = plan_c_library_exports(
            target,
            module,
            &[CExportSpec::renamed("shift_opt", "c_shift_opt")],
        )
        .expect("nullable POD struct plan");
        assert!(plan.has_pod_struct());
        assert!(plan.uses_bool());
        assert!(plan.has_nullable_scalar_return());
        assert!(plan.needs_runtime_abort());
        assert!(!plan.uses_stddef());

        let export = &plan.exports[0];
        assert_eq!(
            export.parameters[0].passing,
            CParamPassing::NullablePodStructPtr(0)
        );
        assert!(!export.parameters[0].internal_shared_slot);
        assert_eq!(
            export.parameters[1].passing,
            CParamPassing::NullablePodStructPtr(0)
        );
        assert!(export.parameters[1].internal_shared_slot);
        assert_eq!(
            export.result,
            CResultPlan::NullablePodStructOut { struct_index: 0 }
        );

        let site = export.call_site_plan(CCallDirection::ExportWrapper);
        assert_eq!(site.physical_arguments.len(), 3);
        assert_eq!(
            site.physical_arguments[0].kind,
            CSlotKind::ConstStructPtr(0)
        );
        assert_eq!(
            site.physical_arguments[1].kind,
            CSlotKind::ConstStructPtr(0)
        );
        assert_eq!(
            site.physical_arguments[2].kind,
            CSlotKind::MutableStructPtr(0)
        );

        let expected_proto =
            "KOVEN_API bool c_shift_opt(const Point *arg0, const Point *arg1, Point *out_val);";
        let header = plan.render_c_header("KOVEN_V04_NULLABLE_POD_H");
        assert!(header.contains("#include <stdbool.h>"), "{header}");
        assert!(header.contains(expected_proto), "{header}");
        assert_eq!(
            export.render_c_prototype(&plan.pod_structs, &plan.opaque_handles, &plan.callbacks),
            expected_proto
        );
    }

    let bad = "bad_inout_opt_pod";
    let err = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::same_name(bad)],
    )
    .expect_err("invalid nullable POD param should be rejected");
    assert!(
        matches!(err, CAbiError::UnsupportedParameter { index: 0, .. }),
        "unexpected error for {bad}: {err:?}"
    );
    let opt_flag_plan = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::renamed("bad_opt_flag", "c_opt_flag")],
    )
    .expect("nullable POD struct with Boolean field should be accepted");
    assert!(opt_flag_plan.uses_bool());
    assert!(opt_flag_plan.pod_structs[0].has_bool_field(&opt_flag_plan.pod_structs));
}

#[test]
fn classifier_accepts_char_fields_inside_pod_structs_and_tracks_char_input() {
    let mut program = Program::default();
    let module_id = program.add_module("v04_pod_char");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let char_ty = module.intern_type(SsaTypeKind::Char);
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);

    let entry_ty = module
        .add_aggregate_type("CharEntry", vec![char_ty, i32_ty])
        .expect("CharEntry");
    let pair_ty = module
        .add_aggregate_type("CharPair", vec![entry_ty, entry_ty])
        .expect("CharPair");
    let opt_entry_ty = module.intern_type(SsaTypeKind::InlineNullable {
        inner: entry_ty,
        niche: false,
    });
    let list_pair_ty = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: pair_ty,
    });
    let num_ty = module
        .add_aggregate_type("NumOnly", vec![i32_ty, i32_ty])
        .expect("NumOnly");
    let flag_ty = module
        .add_aggregate_type("FlagStruct", vec![bool_ty, i32_ty])
        .expect("FlagStruct");

    let fn_id = module
        .add_function("score_entries", vec![entry_ty], dummy_origin())
        .expect("score_entries");
    {
        let f = module.function_mut(fn_id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: entry_ty,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        target: entry_ty,
                    },
                    EntityType::Value(opt_entry_ty),
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: list_pair_ty,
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

    let num_fn_id = module
        .add_function("sum_num", vec![i32_ty], dummy_origin())
        .expect("sum_num");
    {
        let f = module.function_mut(num_fn_id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: num_ty,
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

    let bad_fn_id = module
        .add_function("bad_flag", vec![], dummy_origin())
        .expect("bad_flag");
    {
        let f = module.function_mut(bad_fn_id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: flag_ty,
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
        CTarget::Aarch64AppleDarwin,
        module,
        &[CExportSpec::renamed("score_entries", "c_score_entries")],
    )
    .expect("POD struct with Char field should be accepted");
    assert!(plan.has_char_input());
    assert!(plan.has_pod_slice_view());
    assert!(plan.needs_runtime_abort());
    assert!(plan.pod_structs[0].has_char_field(&plan.pod_structs));
    assert!(plan.pod_structs[1].has_char_field(&plan.pod_structs));
    assert_eq!(plan.pod_structs[0].layout(&plan.pod_structs), (8, 4));
    assert_eq!(plan.pod_structs[1].layout(&plan.pod_structs), (16, 4));

    let num_plan = plan_c_library_exports(
        CTarget::Aarch64AppleDarwin,
        module,
        &[CExportSpec::renamed("sum_num", "c_sum_num")],
    )
    .expect("numeric POD plan");
    assert!(!num_plan.has_char_input());
    assert!(!num_plan.pod_structs[0].has_char_field(&num_plan.pod_structs));

    let flag_plan = plan_c_library_exports(
        CTarget::Aarch64AppleDarwin,
        module,
        &[CExportSpec::renamed("bad_flag", "c_flag_ok")],
    )
    .expect("standalone Bool field in POD struct should now be accepted");
    assert!(flag_plan.uses_bool());
    assert!(flag_plan.pod_structs[0].has_bool_field(&flag_plan.pod_structs));
    assert!(!flag_plan.pod_structs[0].has_char_field(&flag_plan.pod_structs));

    let header = plan.render_c_header("KOVEN_V04_POD_CHAR_H");
    assert!(
        header.contains(
            "static_assert(sizeof(CharEntry) == 8 && alignof(CharEntry) == 4, \"CharEntry ABI layout mismatch\");"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "_Static_assert(sizeof(CharEntry) == 8 && _Alignof(CharEntry) == 4, \"CharEntry ABI layout mismatch\");"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "static_assert(sizeof(CharPair) == 16 && alignof(CharPair) == 4, \"CharPair ABI layout mismatch\");"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "_Static_assert(sizeof(CharPair) == 16 && _Alignof(CharPair) == 4, \"CharPair ABI layout mismatch\");"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "/* Contract: arg0 non-null const CharEntry* (Unicode); arg1 non-null inout CharEntry* (Unicode); arg2 nullable CharEntry* (Unicode); arg3 aligned CharPair slice (NULL+0 allowed, Unicode); writes non-null out_val */"
        ),
        "{header}"
    );
}

#[test]
fn cross_target_v04_header_and_symbol_scripts_are_deterministic_and_exact() {
    let mut program = Program::default();
    let module_id = program.add_module("v04_cross_target");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);
    let char_ty = module.intern_type(SsaTypeKind::Char);
    let str_ty = module.add_string_owner_type();

    let mixed_ty = module
        .add_aggregate_type("MixedEntry", vec![bool_ty, char_ty, i32_ty])
        .expect("MixedEntry");
    let opt_mixed_ty = module.intern_type(SsaTypeKind::InlineNullable {
        inner: mixed_ty,
        niche: false,
    });
    let num_ty = module
        .add_aggregate_type("NumPair", vec![i32_ty, i32_ty])
        .expect("NumPair");
    let list_num_ty = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: num_ty,
    });
    let list_char_ty = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: char_ty,
    });

    let f_id = module
        .add_function("process_mixed", vec![opt_mixed_ty], dummy_origin())
        .expect("process_mixed");
    {
        let f = module.function_mut(f_id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        target: mixed_ty,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: str_ty,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: list_char_ty,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: list_num_ty,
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

    let linux_plan = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::renamed("process_mixed", "c_process_mixed")],
    )
    .expect("linux plan");
    let macos_plan = plan_c_library_exports(
        CTarget::Aarch64AppleDarwin,
        module,
        &[CExportSpec::renamed("process_mixed", "c_process_mixed")],
    )
    .expect("macos plan");

    let linux_header = linux_plan.render_c_header("KOVEN_V04_CROSS_H");
    let macos_header = macos_plan.render_c_header("KOVEN_V04_CROSS_H");
    assert_eq!(linux_header, macos_header);
    assert_eq!(
        linux_header,
        linux_plan.render_c_header("KOVEN_V04_CROSS_H")
    );
    assert!(
        linux_header.contains("#include <stddef.h>"),
        "{linux_header}"
    );
    assert!(
        linux_header.contains("#include <stdbool.h>"),
        "{linux_header}"
    );
    assert!(
        linux_header.contains("static_assert(sizeof(MixedEntry) == 12 && alignof(MixedEntry) == 4"),
        "{linux_header}"
    );
    assert!(
        linux_header.contains("/* Contract: arg0 non-null inout MixedEntry* (Unicode, bool-normalized); arg1 UTF-8 view (NULL+0 allowed); arg2 aligned Unicode scalar slice (NULL+0 allowed); arg3 aligned NumPair slice (NULL+0 allowed); returns true if written to non-null out_val */"),
        "{linux_header}"
    );

    assert_eq!(
        linux_plan.render_elf_version_script("KOVEN_V04"),
        "KOVEN_V04 {\n    global:\n        c_process_mixed;\n    local:\n        *;\n};\n"
    );
    assert_eq!(
        macos_plan.render_macho_exported_symbols_list(),
        "_c_process_mixed\n"
    );
}

#[test]
fn pod_bool_and_mixed_slice_views_are_accepted_with_contracts() {
    let mut program = Program::default();
    let module_id = program.add_module("v04_pod_bool_slice");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let char_ty = module.intern_type(SsaTypeKind::Char);
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);

    let flag_ty = module
        .add_aggregate_type("FlagEntry", vec![i32_ty, bool_ty])
        .expect("FlagEntry");
    let mixed_ty = module
        .add_aggregate_type("MixedEntry", vec![char_ty, bool_ty])
        .expect("MixedEntry");
    let list_flag_ty = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: flag_ty,
    });
    let array_mixed_ty = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::Array,
        element: mixed_ty,
    });

    let f_id = module
        .add_function("sum_flags_and_mixed", vec![i32_ty], dummy_origin())
        .expect("sum_flags_and_mixed");
    {
        let f = module.function_mut(f_id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: list_flag_ty,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: array_mixed_ty,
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

    let plan = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::renamed(
            "sum_flags_and_mixed",
            "c_sum_flags_and_mixed",
        )],
    )
    .expect("POD bool/mixed slice plan");
    assert!(plan.has_pod_slice_view());
    let header = plan.render_c_header("KOVEN_V04_POD_BOOL_SLICE_H");
    assert!(header.contains("#include <stddef.h>"), "{header}");
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(
        header.contains(
            "/* Contract: arg0 aligned FlagEntry slice (NULL+0 allowed, bool bytes must be 0/1); arg1 aligned MixedEntry slice (NULL+0 allowed, Unicode, bool bytes must be 0/1) */"
        ),
        "{header}"
    );
}

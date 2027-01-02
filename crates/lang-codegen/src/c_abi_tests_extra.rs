//! Extended unit tests for C ABI v0.1/v0.2 target metadata, scalars, and String views.

use super::tests::{add_simple_fn, dummy_origin};
use super::*;
use crate::ssa::model::{Program, TerminatorKind};

#[test]
fn target_triple_parsing_linker_prefixes_and_scalar_metadata_are_exact() {
    assert_eq!(
        CTarget::from_triple("x86_64-unknown-linux-gnu"),
        Ok(CTarget::X86_64LinuxGnu)
    );
    assert_eq!(
        CTarget::from_triple("x86_64-pc-linux-musl"),
        Ok(CTarget::X86_64LinuxGnu)
    );
    assert_eq!(
        CTarget::from_triple("aarch64-apple-darwin"),
        Ok(CTarget::Aarch64AppleDarwin)
    );
    assert_eq!(
        CTarget::from_triple("aarch64-apple-darwin24.0.0"),
        Ok(CTarget::Aarch64AppleDarwin)
    );

    for unsupported in [
        "",
        "wasm32-unknown-unknown",
        "x86_64-pc-windows-msvc",
        "riscv64-unknown-linux-gnu",
        "aarch64-unknown-linux-gnu",
    ] {
        assert_eq!(
            CTarget::from_triple(unsupported),
            Err(CAbiError::UnsupportedTarget(unsupported.to_owned()))
        );
    }

    assert_eq!(CTarget::X86_64LinuxGnu.triple(), "x86_64-unknown-linux-gnu");
    assert_eq!(CTarget::X86_64LinuxGnu.linker_symbol_prefix(), "");
    assert_eq!(CTarget::Aarch64AppleDarwin.triple(), "aarch64-apple-darwin");
    assert_eq!(CTarget::Aarch64AppleDarwin.linker_symbol_prefix(), "_");

    let expected_scalars = [
        (CScalarType::Bool, 1, false, false, "bool", Some("zeroext")),
        (CScalarType::Char, 4, false, false, "uint32_t", None),
        (CScalarType::Int8, 1, true, false, "int8_t", Some("signext")),
        (
            CScalarType::Uint8,
            1,
            false,
            false,
            "uint8_t",
            Some("zeroext"),
        ),
        (
            CScalarType::Int16,
            2,
            true,
            false,
            "int16_t",
            Some("signext"),
        ),
        (
            CScalarType::Uint16,
            2,
            false,
            false,
            "uint16_t",
            Some("zeroext"),
        ),
        (CScalarType::Int32, 4, true, false, "int32_t", None),
        (CScalarType::Uint32, 4, false, false, "uint32_t", None),
        (CScalarType::Int64, 8, true, false, "int64_t", None),
        (CScalarType::Uint64, 8, false, false, "uint64_t", None),
        (CScalarType::Float32, 4, false, true, "float", None),
        (CScalarType::Float64, 8, false, true, "double", None),
    ];
    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        for (ty, bytes, signed, is_float, c_name, llvm_attr) in expected_scalars {
            assert_eq!(ty.size_bytes(), bytes);
            assert_eq!(ty.alignment(), bytes);
            assert_eq!(ty.is_signed(), signed);
            assert_eq!(ty.is_float(), is_float);
            assert_eq!(ty.c_type_name(), c_name);
            assert_eq!(
                CArgExtension::for_scalar(target, ty).llvm_attribute_name(),
                llvm_attr
            );
        }
    }
}

#[test]
fn classifier_rejects_unsupported_returns_multi_return_and_missing_entry_block() {
    let mut program = Program::default();
    let module_id = program.add_module("c_abi_bad_returns");
    let module = program.module_mut(module_id).expect("module");

    let net_ret_id = add_simple_fn(module, "ret_net", &[], Some(SsaTypeKind::NetHandle));
    let net_arg_id = add_simple_fn(module, "arg_net", &[SsaTypeKind::NetHandle], None);

    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let multi_ret_id = module
        .add_function("ret_two", vec![i32_ty, i32_ty], dummy_origin())
        .expect("add multi-return fn");
    let entry = module
        .function_mut(multi_ret_id)
        .expect("fn")
        .add_block(vec![], dummy_origin())
        .expect("entry");
    module
        .function_mut(multi_ret_id)
        .expect("fn")
        .set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");

    let no_block_id = module
        .add_function("no_entry_block", vec![i32_ty], dummy_origin())
        .expect("add blockless fn");

    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        assert!(matches!(
            classify_c_fn_abi(
                target,
                module,
                module.function(net_ret_id).expect("net_ret"),
                "c_ret_net",
            ),
            Err(CAbiError::UnsupportedReturn { .. })
        ));
        assert!(matches!(
            classify_c_fn_abi(
                target,
                module,
                module.function(net_arg_id).expect("net_arg"),
                "c_arg_net",
            ),
            Err(CAbiError::UnsupportedParameter { index: 0, .. })
        ));
        assert!(matches!(
            classify_c_fn_abi(
                target,
                module,
                module.function(multi_ret_id).expect("multi_ret"),
                "c_ret_two",
            ),
            Err(CAbiError::UnsupportedReturn { .. })
        ));
        assert_eq!(
            classify_c_fn_abi(
                target,
                module,
                module.function(no_block_id).expect("no_block"),
                "c_no_block",
            ),
            Err(CAbiError::MissingEntryBlock("c_no_block".to_owned()))
        );
        assert_eq!(
            plan_c_library_exports(target, module, &[CExportSpec::same_name("missing_fn")]),
            Err(CAbiError::UnknownExportFunction("missing_fn".to_owned()))
        );
    }
}

#[test]
fn export_wrapper_and_reverse_import_are_symmetric_across_all_12_scalars_and_both_targets() {
    let all_ssa_scalars = [
        (
            SsaTypeKind::Boolean,
            CScalarType::Bool,
            CArgExtension::ZeroExt,
        ),
        (SsaTypeKind::Char, CScalarType::Char, CArgExtension::None),
        (
            SsaTypeKind::Integer {
                bits: 8,
                signed: true,
            },
            CScalarType::Int8,
            CArgExtension::SignExt,
        ),
        (
            SsaTypeKind::Integer {
                bits: 8,
                signed: false,
            },
            CScalarType::Uint8,
            CArgExtension::ZeroExt,
        ),
        (
            SsaTypeKind::Integer {
                bits: 16,
                signed: true,
            },
            CScalarType::Int16,
            CArgExtension::SignExt,
        ),
        (
            SsaTypeKind::Integer {
                bits: 16,
                signed: false,
            },
            CScalarType::Uint16,
            CArgExtension::ZeroExt,
        ),
        (
            SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            },
            CScalarType::Int32,
            CArgExtension::None,
        ),
        (
            SsaTypeKind::Integer {
                bits: 32,
                signed: false,
            },
            CScalarType::Uint32,
            CArgExtension::None,
        ),
        (
            SsaTypeKind::Integer {
                bits: 64,
                signed: true,
            },
            CScalarType::Int64,
            CArgExtension::None,
        ),
        (
            SsaTypeKind::Integer {
                bits: 64,
                signed: false,
            },
            CScalarType::Uint64,
            CArgExtension::None,
        ),
        (
            SsaTypeKind::Float32,
            CScalarType::Float32,
            CArgExtension::None,
        ),
        (
            SsaTypeKind::Float64,
            CScalarType::Float64,
            CArgExtension::None,
        ),
    ];

    let mut program = Program::default();
    let module_id = program.add_module("c_abi_symmetry_all11");
    let module = program.module_mut(module_id).expect("module");
    let fn_ids: Vec<_> = all_ssa_scalars
        .iter()
        .enumerate()
        .map(|(idx, (ssa_ty, _, _))| {
            add_simple_fn(
                module,
                &format!("id_{idx}"),
                std::slice::from_ref(ssa_ty),
                Some(ssa_ty.clone()),
            )
        })
        .collect();

    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        for (idx, (&fn_id, &(_, expected_scalar, expected_ext))) in
            fn_ids.iter().zip(all_ssa_scalars.iter()).enumerate()
        {
            let plan = classify_c_fn_abi(
                target,
                module,
                module.function(fn_id).expect("fn"),
                &format!("sym_id_{idx}"),
            )
            .expect("classify");
            assert_eq!(plan.parameters.len(), 1);
            assert_eq!(plan.parameters[0].ty, Some(expected_scalar));
            assert_eq!(plan.parameters[0].extension, expected_ext);
            assert_eq!(
                plan.result,
                CResultPlan::Direct {
                    ty: expected_scalar,
                    extension: expected_ext,
                }
            );
            let export_site = plan.call_site_plan(CCallDirection::ExportWrapper);
            let import_site = plan.call_site_plan(CCallDirection::ReverseImport);
            assert_eq!(
                export_site.physical_arguments,
                import_site.physical_arguments
            );
            assert_eq!(export_site.result, import_site.result);
        }
    }
}

#[test]
fn header_includes_stdbool_only_when_bool_is_used() {
    let float_only = CLibraryExportPlan::from_signatures(
        CTarget::Aarch64AppleDarwin,
        &[(
            "mix_fp",
            &[CScalarType::Float32, CScalarType::Float64],
            CResultPlan::Direct {
                ty: CScalarType::Float64,
                extension: CArgExtension::None,
            },
        )],
    )
    .expect("float plan");
    assert!(!float_only.uses_bool());
    let fp_header = float_only.render_c_header("KOVEN_FP_ONLY_H");
    assert!(fp_header.contains("#include <stdint.h>\n\n"));
    assert!(!fp_header.contains("<stdbool.h>"));
    assert!(fp_header.contains("KOVEN_API double mix_fp(float arg0, double arg1);"));

    let with_bool_param = CLibraryExportPlan::from_signatures(
        CTarget::X86_64LinuxGnu,
        &[(
            "toggle",
            &[CScalarType::Bool],
            CResultPlan::Direct {
                ty: CScalarType::Bool,
                extension: CArgExtension::ZeroExt,
            },
        )],
    )
    .expect("bool plan");
    assert!(with_bool_param.uses_bool());
    let bool_header = with_bool_param.render_c_header("KOVEN_BOOL_H");
    assert!(bool_header.contains("#include <stdint.h>\n#include <stdbool.h>\n\n"));
    assert!(bool_header.contains("KOVEN_API bool toggle(bool arg0);"));

    let with_bool_return_only = CLibraryExportPlan::from_signatures(
        CTarget::Aarch64AppleDarwin,
        &[(
            "is_positive",
            &[CScalarType::Float64],
            CResultPlan::Direct {
                ty: CScalarType::Bool,
                extension: CArgExtension::ZeroExt,
            },
        )],
    )
    .expect("bool ret plan");
    assert!(with_bool_return_only.uses_bool());
    assert!(
        with_bool_return_only
            .render_c_header("KOVEN_BOOL_RET_H")
            .contains("#include <stdbool.h>")
    );
}

#[test]
fn classifier_accepts_shared_string_view_expands_two_slots_and_emits_stddef() {
    let mut program = Program::default();
    let module_id = program.add_module("c_abi_string_view");
    let module = program.module_mut(module_id).expect("module");
    let str_ty = module.intern_type(SsaTypeKind::StringOwner);
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);

    let fn_id = module
        .add_function("check_text", vec![bool_ty], dummy_origin())
        .expect("add_function");
    {
        let f = module.function_mut(fn_id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: str_ty,
                    },
                    EntityType::Value(i32_ty),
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

    // Owned (consume) StringOwner value parameter must remain rejected.
    let owned_str_id = add_simple_fn(module, "consume_str", &[SsaTypeKind::StringOwner], None);

    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        let plan = plan_c_library_exports(
            target,
            module,
            &[CExportSpec::renamed("check_text", "c_check_text")],
        )
        .expect("shared StringView plan");
        assert!(plan.has_string_view());
        assert!(plan.uses_stddef());
        assert!(plan.needs_runtime_abort());
        assert!(plan.needs_empty_string_sentinel());
        let fn_plan = &plan.exports[0];
        assert_eq!(fn_plan.parameters.len(), 2);
        assert_eq!(fn_plan.parameters[0].passing, CParamPassing::StringView);
        assert_eq!(fn_plan.parameters[0].ty, None);
        assert_eq!(fn_plan.parameters[0].physical_slots.len(), 2);
        assert_eq!(fn_plan.parameters[0].physical_slots[0].physical_index, 0);
        assert_eq!(
            fn_plan.parameters[0].physical_slots[0].kind,
            CSlotKind::ConstBytePtr
        );
        assert_eq!(fn_plan.parameters[0].physical_slots[1].physical_index, 1);
        assert_eq!(
            fn_plan.parameters[0].physical_slots[1].kind,
            CSlotKind::SizeT
        );
        assert_eq!(fn_plan.parameters[1].physical_slots[0].physical_index, 2);

        let header = plan.render_c_header("KOVEN_STR_VIEW_H");
        assert!(
            header.contains("#include <stdint.h>\n#include <stddef.h>\n#include <stdbool.h>\n")
        );
        assert!(header.contains(
            "KOVEN_API bool c_check_text(const uint8_t *arg0_ptr, size_t arg0_len, int32_t arg1);"
        ));

        assert!(matches!(
            classify_c_fn_abi(
                target,
                module,
                module.function(owned_str_id).expect("owned"),
                "c_consume_str",
            ),
            Err(CAbiError::UnsupportedParameter { index: 0, .. })
        ));
    }
}

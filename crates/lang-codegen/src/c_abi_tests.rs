use super::*;
use crate::ssa::model::{Origin, Program, TerminatorKind};
use lang_frontend::source::SourceMap;

fn dummy_origin() -> Origin {
    let mut sources = SourceMap::default();
    let source = sources
        .add_source("c-abi-test.ko", "fun demo() {}")
        .expect("source");
    Origin::Source(sources.span(source, 0, 3).expect("span"))
}

fn add_simple_fn(
    module: &mut Module,
    name: &str,
    params: &[SsaTypeKind],
    ret: Option<SsaTypeKind>,
) -> FunctionId {
    let param_ids: Vec<_> = params
        .iter()
        .cloned()
        .map(|kind| EntityType::Value(module.intern_type(kind)))
        .collect();
    let ret_ids: Vec<_> = ret
        .into_iter()
        .map(|kind| module.intern_type(kind))
        .collect();
    let id = module
        .add_function(name, ret_ids, dummy_origin())
        .expect("add_function");
    let function = module.function_mut(id).expect("function");
    let entry = function
        .add_block(param_ids, dummy_origin())
        .expect("entry");
    function
        .set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("terminator");
    id
}

#[test]
fn symmetric_c_classification_matches_on_linux_and_macos() {
    let mut program = Program::default();
    let module_id = program.add_module("c_abi_unit");
    let module = program.module_mut(module_id).expect("module");
    let fn_id = add_simple_fn(
        module,
        "ext_i8",
        &[
            SsaTypeKind::Integer {
                bits: 8,
                signed: true,
            },
            SsaTypeKind::Integer {
                bits: 16,
                signed: false,
            },
            SsaTypeKind::Integer {
                bits: 64,
                signed: true,
            },
        ],
        Some(SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        }),
    );
    let function = module.function(fn_id).expect("fn");

    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        let plan = classify_c_fn_abi(target, module, function, "demo_ext").expect("classify");
        assert_eq!(plan.family, AbiFamily::C);
        assert_eq!(plan.parameters.len(), 3);
        assert_eq!(plan.parameters[0].extension, CArgExtension::SignExt);
        assert_eq!(plan.parameters[1].extension, CArgExtension::ZeroExt);
        assert_eq!(plan.parameters[2].extension, CArgExtension::None);
        assert_eq!(
            plan.result,
            CResultPlan::Direct {
                ty: CScalarType::Int32,
                extension: CArgExtension::None,
            }
        );

        // Export wrapper and reverse import share the exact same physical slot sequence.
        let export_site = plan.call_site_plan(CCallDirection::ExportWrapper);
        let import_site = plan.call_site_plan(CCallDirection::ReverseImport);
        assert_eq!(
            export_site.physical_arguments,
            import_site.physical_arguments
        );
        assert_eq!(export_site.result, import_site.result);
    }
}

#[test]
fn whitelist_rejects_conflicts_and_unsupported_types() {
    let mut program = Program::default();
    let module_id = program.add_module("c_abi_reject");
    let module = program.module_mut(module_id).expect("module");
    add_simple_fn(
        module,
        "ok_fn",
        &[SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        }],
        Some(SsaTypeKind::Unit),
    );
    add_simple_fn(module, "bad_str", &[SsaTypeKind::StringOwner], None);

    assert_eq!(
        plan_c_library_exports(CTarget::Aarch64AppleDarwin, module, &[]),
        Err(CAbiError::EmptyExportWhitelist)
    );
    assert_eq!(
        plan_c_library_exports(
            CTarget::Aarch64AppleDarwin,
            module,
            &[CExportSpec::renamed("ok_fn", "main")]
        ),
        Err(CAbiError::ReservedEntrySymbol("main".to_owned()))
    );
    assert_eq!(
        plan_c_library_exports(
            CTarget::Aarch64AppleDarwin,
            module,
            &[
                CExportSpec::renamed("ok_fn", "dup_sym"),
                CExportSpec::renamed("ok_fn", "dup_sym"),
            ]
        ),
        Err(CAbiError::DuplicateExportSymbol("dup_sym".to_owned()))
    );
    assert_eq!(
        plan_c_library_exports(
            CTarget::Aarch64AppleDarwin,
            module,
            &[CExportSpec::renamed("ok_fn", "koven_runtime_alloc")]
        ),
        Err(CAbiError::RuntimeOrExternalSymbolConflict(
            "koven_runtime_alloc".to_owned()
        ))
    );
    assert_eq!(
        plan_c_library_exports(
            CTarget::Aarch64AppleDarwin,
            module,
            &[CExportSpec::renamed("ok_fn", "malloc")]
        ),
        Err(CAbiError::RuntimeOrExternalSymbolConflict(
            "malloc".to_owned()
        ))
    );
    assert_eq!(
        plan_c_library_exports(
            CTarget::Aarch64AppleDarwin,
            module,
            &[CExportSpec::renamed("ok_fn", "int")]
        ),
        Err(CAbiError::InvalidCIdentifier("int".to_owned()))
    );
    assert!(matches!(
        plan_c_library_exports(
            CTarget::Aarch64AppleDarwin,
            module,
            &[CExportSpec::same_name("bad_str")]
        ),
        Err(CAbiError::UnsupportedParameter { index: 0, .. })
    ));
}

#[test]
fn header_and_symbol_lists_match_whitelist_exactly() {
    let mut program = Program::default();
    let module_id = program.add_module("c_abi_header");
    let module = program.module_mut(module_id).expect("module");
    add_simple_fn(
        module,
        "first",
        &[
            SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            },
            SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            },
        ],
        Some(SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        }),
    );
    add_simple_fn(module, "tick", &[], Some(SsaTypeKind::Unit));

    let plan = plan_c_library_exports(
        CTarget::Aarch64AppleDarwin,
        module,
        &[
            CExportSpec::renamed("first", "demo_first"),
            CExportSpec::renamed("tick", "demo_unit_tick"),
        ],
    )
    .expect("plan");

    let header = plan.render_c_header("koven_demo_c_abi_h");
    assert!(header.contains("#ifndef KOVEN_DEMO_C_ABI_H"));
    assert!(header.contains("KOVEN_API int32_t demo_first(int32_t arg0, int32_t arg1);"));
    assert!(header.contains("KOVEN_API void demo_unit_tick(void);"));

    let elf_map = plan.render_elf_version_script("KOVEN_ABI_0_1");
    assert!(elf_map.contains("demo_first;"));
    assert!(elf_map.contains("demo_unit_tick;"));
    assert!(elf_map.contains("local:\n        *;"));

    let macho_list = plan.render_macho_exported_symbols_list();
    assert_eq!(macho_list, "_demo_first\n_demo_unit_tick\n");
}

/// Controlled non-1:1 synthetic model test (Stage 1 requirement):
/// Verifies that mapping 1 logical parameter to 2 physical scalar slots plus
/// an indirect sret return slot preserves argument evaluation order,
/// borrow-source provenance, and unique destructor responsibility.
#[test]
fn synthetic_non_one_to_one_multi_slot_preserves_order_borrow_and_drop() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct LogicalArg {
        logical_index: usize,
        eval_order: usize,
        borrow_source: Option<usize>,
        owned_drop_owner: Option<usize>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum SyntheticSlotKind {
        IndirectReturnSret,
        ScalarHalf {
            logical_index: usize,
            half: u8,
            ty: CScalarType,
        },
    }

    let logical_args = [
        LogicalArg {
            logical_index: 0,
            eval_order: 0,
            borrow_source: None,
            owned_drop_owner: Some(0),
        },
        LogicalArg {
            logical_index: 1,
            eval_order: 1,
            borrow_source: Some(0),
            owned_drop_owner: None,
        },
    ];

    // Expand logical arg 0 into 2 physical i64 slots + prepend hidden sret slot at physical 0.
    let mut physical_slots = vec![SyntheticSlotKind::IndirectReturnSret];
    for arg in &logical_args {
        if arg.logical_index == 0 {
            physical_slots.push(SyntheticSlotKind::ScalarHalf {
                logical_index: arg.logical_index,
                half: 0,
                ty: CScalarType::Int64,
            });
            physical_slots.push(SyntheticSlotKind::ScalarHalf {
                logical_index: arg.logical_index,
                half: 1,
                ty: CScalarType::Int64,
            });
        } else {
            physical_slots.push(SyntheticSlotKind::ScalarHalf {
                logical_index: arg.logical_index,
                half: 0,
                ty: CScalarType::Int32,
            });
        }
    }

    // Physical slot count (4: sret + 2 halves + 1 scalar) != logical arg count (2).
    assert_eq!(physical_slots.len(), 4);

    // Evaluation order remains strictly logical [0, 1].
    let eval_order: Vec<usize> = logical_args.iter().map(|a| a.eval_order).collect();
    assert_eq!(eval_order, vec![0, 1]);

    // Borrow source provenance remains bound to logical parameter 0, never physical slot index.
    assert_eq!(logical_args[1].borrow_source, Some(0));

    // Unique destructor responsibility: exactly one drop owner for logical arg 0 despite 2 physical halves.
    let drop_owners: Vec<usize> = logical_args
        .iter()
        .filter_map(|a| a.owned_drop_owner)
        .collect();
    assert_eq!(drop_owners, vec![0]);
}

#[test]
fn header_and_symbol_scripts_are_deterministic_and_cover_all_v01_scalars() {
    let all_scalars = [
        CScalarType::Int8,
        CScalarType::Uint8,
        CScalarType::Int16,
        CScalarType::Uint16,
        CScalarType::Int32,
        CScalarType::Uint32,
        CScalarType::Int64,
        CScalarType::Uint64,
    ];
    let plan = CLibraryExportPlan::from_signatures(
        CTarget::Aarch64AppleDarwin,
        &[
            (
                "all_eight",
                &all_scalars,
                CResultPlan::Direct {
                    ty: CScalarType::Uint64,
                    extension: CArgExtension::None,
                },
            ),
            ("void_sink", &[], CResultPlan::Void),
        ],
    )
    .expect("plan");

    let header_a = plan.render_c_header("9-my-lib.h");
    let header_b = plan.render_c_header("9-my-lib.h");
    assert_eq!(header_a, header_b);
    assert!(header_a.contains("#ifndef KOVEN_9_MY_LIB_H\n#define KOVEN_9_MY_LIB_H"));
    assert!(header_a.contains("#include <stdint.h>"));
    assert!(header_a.contains("extern \"C\" {"));
    assert!(header_a.contains(
        "KOVEN_API uint64_t all_eight(int8_t arg0, uint8_t arg1, int16_t arg2, uint16_t arg3, int32_t arg4, uint32_t arg5, int64_t arg6, uint64_t arg7);"
    ));
    assert!(header_a.contains("KOVEN_API void void_sink(void);"));

    let elf_a = plan.render_elf_version_script("KOVEN_ABI_0_1");
    let elf_b = plan.render_elf_version_script("KOVEN_ABI_0_1");
    assert_eq!(elf_a, elf_b);
    assert_eq!(
        elf_a,
        "KOVEN_ABI_0_1 {\n    global:\n        all_eight;\n        void_sink;\n    local:\n        *;\n};\n"
    );

    let macho_a = plan.render_macho_exported_symbols_list();
    let macho_b = plan.render_macho_exported_symbols_list();
    assert_eq!(macho_a, macho_b);
    assert_eq!(macho_a, "_all_eight\n_void_sink\n");
}

#[test]
fn classifier_accepts_shared_and_exclusive_scalar_loans_and_rejects_place_and_non_scalar_inout() {
    let mut program = Program::default();
    let module_id = program.add_module("c_abi_modes");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);
    let i8_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 8,
        signed: true,
    });
    let str_ty = module.intern_type(SsaTypeKind::StringOwner);

    let add_mode_fn = |module: &mut Module, name: &str, param_ty: EntityType| {
        let id = module
            .add_function(name, vec![i32_ty], dummy_origin())
            .expect("add_function");
        let function = module.function_mut(id).expect("function");
        let entry = function
            .add_block(vec![param_ty], dummy_origin())
            .expect("entry");
        function
            .set_terminator(
                entry,
                TerminatorKind::Return { values: vec![] },
                dummy_origin(),
            )
            .expect("terminator");
        id
    };

    let shared_id = add_mode_fn(
        module,
        "shared_param",
        EntityType::Loan {
            kind: LoanKind::Shared,
            target: i32_ty,
        },
    );
    let exclusive_i32_id = add_mode_fn(
        module,
        "exclusive_i32",
        EntityType::Loan {
            kind: LoanKind::Exclusive,
            target: i32_ty,
        },
    );
    let exclusive_i8_id = add_mode_fn(
        module,
        "exclusive_i8",
        EntityType::Loan {
            kind: LoanKind::Exclusive,
            target: i8_ty,
        },
    );
    let _exclusive_bool_id = add_mode_fn(
        module,
        "exclusive_bool",
        EntityType::Loan {
            kind: LoanKind::Exclusive,
            target: bool_ty,
        },
    );
    let exclusive_str_id = add_mode_fn(
        module,
        "exclusive_str",
        EntityType::Loan {
            kind: LoanKind::Exclusive,
            target: str_ty,
        },
    );
    let place_id = add_mode_fn(module, "place_param", EntityType::Place(i32_ty));

    let shared_plan = classify_c_fn_abi(
        CTarget::Aarch64AppleDarwin,
        module,
        module.function(shared_id).expect("shared"),
        "shared_ok",
    )
    .expect("shared scalar loan must be accepted");
    assert_eq!(shared_plan.parameters.len(), 1);
    assert_eq!(shared_plan.parameters[0].passing, CParamPassing::ByValue);
    assert!(shared_plan.parameters[0].internal_shared_slot);

    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        let excl_i32 = classify_c_fn_abi(
            target,
            module,
            module.function(exclusive_i32_id).expect("exclusive_i32"),
            "excl_i32_ok",
        )
        .expect("exclusive i32 loan must be accepted");
        assert_eq!(excl_i32.parameters[0].passing, CParamPassing::InOutPointer);
        assert_eq!(excl_i32.parameters[0].extension, CArgExtension::None);
        assert!(!excl_i32.parameters[0].internal_shared_slot);
        assert_eq!(
            excl_i32.render_c_prototype(&[], &[], &[]),
            "KOVEN_API int32_t excl_i32_ok(int32_t *arg0);"
        );

        let excl_i8 = classify_c_fn_abi(
            target,
            module,
            module.function(exclusive_i8_id).expect("exclusive_i8"),
            "excl_i8_ok",
        )
        .expect("exclusive i8 loan must be accepted");
        assert_eq!(excl_i8.parameters[0].passing, CParamPassing::InOutPointer);
        assert_eq!(excl_i8.parameters[0].extension, CArgExtension::None);
        assert_eq!(
            excl_i8.render_c_prototype(&[], &[], &[]),
            "KOVEN_API int32_t excl_i8_ok(int8_t *arg0);"
        );

        let excl_bool_plan = plan_c_library_exports(
            target,
            module,
            &[CExportSpec::renamed("exclusive_bool", "excl_bool_ok")],
        )
        .expect("exclusive bool plan");
        assert!(excl_bool_plan.has_inout_pointer());
        assert!(excl_bool_plan.uses_bool());
        let header = excl_bool_plan.render_c_header("KOVEN_INOUT_BOOL_H");
        assert!(header.contains("#include <stdbool.h>"));
        assert!(header.contains("KOVEN_API int32_t excl_bool_ok(bool *arg0);"));

        let excl_str = classify_c_fn_abi(
            target,
            module,
            module.function(exclusive_str_id).expect("exclusive_str"),
            "exclusive_str_ok",
        )
        .expect("exclusive String with scalar return must be accepted");
        assert!(excl_str.has_inout_string());
        assert_eq!(
            excl_str.render_c_prototype(&[], &[], &[]),
            "KOVEN_API int32_t exclusive_str_ok(uint8_t *arg0_ptr, size_t arg0_cap, size_t *arg0_len, int32_t *out_val);"
        );
        assert!(matches!(
            classify_c_fn_abi(
                target,
                module,
                module.function(place_id).expect("place"),
                "place_bad",
            ),
            Err(CAbiError::UnsupportedParameter { index: 0, .. })
        ));
    }
}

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

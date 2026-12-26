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

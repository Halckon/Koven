//! Unit tests for C ABI v0.5 extensions (caller-buffered `inout String`).

use super::*;
use crate::ssa::model::{EntityType, LoanKind, Origin, Program, TerminatorKind};
use lang_frontend::source::SourceMap;

fn dummy_origin() -> Origin {
    let mut sources = SourceMap::default();
    let source = sources
        .add_source("c-abi-v05-test.ko", "fun demo() {}")
        .expect("source");
    Origin::Source(sources.span(source, 0, 3).expect("span"))
}

#[test]
fn classifier_accepts_inout_string_on_unit_functions_and_renders_header() {
    let mut program = Program::default();
    let module_id = program.add_module("v05_inout_string");
    let module = program.module_mut(module_id).expect("module");
    let str_ty = module.add_string_owner_type();
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let unit_ty = module.intern_type(SsaTypeKind::Unit);

    let ok_id = module
        .add_function("append_bang", vec![unit_ty], dummy_origin())
        .expect("append_bang");
    {
        let f = module.function_mut(ok_id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        target: str_ty,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: str_ty,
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

    let multi_id = module
        .add_function("swap_or_grow", vec![], dummy_origin())
        .expect("swap_or_grow");
    {
        let f = module.function_mut(multi_id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        target: str_ty,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        target: str_ty,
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

    let bad_ret_id = module
        .add_function("bad_non_unit_return", vec![i32_ty], dummy_origin())
        .expect("bad_non_unit_return");
    {
        let f = module.function_mut(bad_ret_id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target: str_ty,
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

    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        let plan = plan_c_library_exports(
            target,
            module,
            &[
                CExportSpec::renamed("append_bang", "c_append_bang"),
                CExportSpec::renamed("swap_or_grow", "c_swap_or_grow"),
            ],
        )
        .expect("inout String plan");
        assert!(plan.has_inout_string());
        assert!(plan.uses_stddef());
        assert!(plan.needs_runtime_abort());
        assert!(plan.needs_empty_string_sentinel());
        assert!(plan.string_buffer_return_types().contains(&str_ty));

        let export = &plan.exports[0];
        assert!(export.has_inout_string());
        assert_eq!(export.c_return_type_name(), "int32_t");
        assert_eq!(
            export.parameters[0].passing,
            CParamPassing::InOutStringBuffer
        );
        assert_eq!(export.parameters[1].passing, CParamPassing::StringView);

        let site = export.call_site_plan(CCallDirection::ExportWrapper);
        assert_eq!(site.physical_arguments.len(), 5);
        assert_eq!(site.physical_arguments[0].kind, CSlotKind::MutableBytePtr);
        assert_eq!(site.physical_arguments[1].kind, CSlotKind::SizeT);
        assert_eq!(site.physical_arguments[2].kind, CSlotKind::MutableSizeTPtr);
        assert_eq!(site.physical_arguments[3].kind, CSlotKind::ConstBytePtr);
        assert_eq!(site.physical_arguments[4].kind, CSlotKind::SizeT);

        let header = plan.render_c_header("KOVEN_V05_INOUT_STRING_H");
        assert!(header.contains("#include <stddef.h>"), "{header}");
        assert!(
            header.contains(
                "KOVEN_API int32_t c_append_bang(uint8_t *arg0_ptr, size_t arg0_cap, size_t *arg0_len, const uint8_t *arg1_ptr, size_t arg1_len);"
            ),
            "{header}"
        );
        assert!(
            header.contains(
                "KOVEN_API int32_t c_swap_or_grow(uint8_t *arg0_ptr, size_t arg0_cap, size_t *arg0_len, uint8_t *arg1_ptr, size_t arg1_cap, size_t *arg1_len);"
            ),
            "{header}"
        );
        assert!(
            header.contains(
                "arg0 caller-buffered inout UTF-8 string (len non-null, *len<=cap, NULL+0 allowed)"
            ),
            "{header}"
        );
        assert!(
            header.contains("returns 0=ok/1=buffer_too_small"),
            "{header}"
        );
    }

    let scalar_ret_plan = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::renamed(
            "bad_non_unit_return",
            "c_append_with_ret",
        )],
    )
    .expect("inout String with Direct scalar return should be accepted");
    let scalar_export = &scalar_ret_plan.exports[0];
    assert!(scalar_export.has_inout_string());
    assert_eq!(scalar_export.c_return_type_name(), "int32_t");
    let scalar_site = scalar_export.call_site_plan(CCallDirection::ExportWrapper);
    assert_eq!(scalar_site.physical_arguments.len(), 4);
    assert_eq!(
        scalar_site.physical_arguments[3].kind,
        CSlotKind::MutableScalarPtr(CScalarType::Int32)
    );
    let scalar_header = scalar_ret_plan.render_c_header("KOVEN_V05_INOUT_STR_RET_H");
    assert!(
        scalar_header.contains(
            "KOVEN_API int32_t c_append_with_ret(uint8_t *arg0_ptr, size_t arg0_cap, size_t *arg0_len, int32_t *out_val);"
        ),
        "{scalar_header}"
    );
    assert!(
        scalar_header.contains("writes non-null out_val; returns 0=ok/1=buffer_too_small"),
        "{scalar_header}"
    );

    let bad_str_ret_id = module
        .add_function("bad_str_return", vec![str_ty], dummy_origin())
        .expect("bad_str_return");
    {
        let f = module.function_mut(bad_str_ret_id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target: str_ty,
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
    let err = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::same_name("bad_str_return")],
    )
    .expect_err("inout String with StringBuffer return should be rejected");
    assert!(
        matches!(
            err,
            CAbiError::UnsupportedReturn {
                reason: "inout String parameters are only supported on Unit-, scalar-, POD-struct-, opaque-handle-, or nullable-String-returning functions",
                ..
            }
        ),
        "unexpected error: {err:?}"
    );
}

#[test]
fn classifier_accepts_inout_string_with_pod_struct_return() {
    let mut program = Program::default();
    let module_id = program.add_module("v05_inout_string_pod");
    let module = program.module_mut(module_id).expect("module");
    let str_ty = module.add_string_owner_type();
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let stats_ty = module.intern_type(SsaTypeKind::Aggregate {
        name: "Stats".to_owned(),
        fields: vec![i32_ty, i32_ty],
        ownership: crate::ssa::model::Ownership::Copyable,
    });

    let fn_id = module
        .add_function("append_stats", vec![stats_ty], dummy_origin())
        .expect("append_stats");
    {
        let f = module.function_mut(fn_id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target: str_ty,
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
        &[CExportSpec::renamed("append_stats", "c_append_stats")],
    )
    .expect("inout String with PodStructOut should be accepted");
    let export = &plan.exports[0];
    assert!(export.has_inout_string());
    assert_eq!(export.c_return_type_name(), "int32_t");
    let header = plan.render_c_header("KOVEN_V05_INOUT_STR_POD_H");
    assert!(
        header.contains(
            "KOVEN_API int32_t c_append_stats(uint8_t *arg0_ptr, size_t arg0_cap, size_t *arg0_len, Stats *out_val);"
        ),
        "{header}"
    );
    assert!(
        header.contains("writes non-null out_val; returns 0=ok/1=buffer_too_small"),
        "{header}"
    );
}

#[test]
fn classifier_accepts_opaque_handle_and_renders_typedef_and_free() {
    let mut program = Program::default();
    let module_id = program.add_module("v05_opaque_handle");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let counter_ty = module
        .declare_heap_owner("Counter")
        .expect("declare Counter");
    let payload_ty = module
        .add_aggregate_type("Counter.payload", vec![i32_ty])
        .expect("payload");
    module
        .define_heap_owner(counter_ty, payload_ty)
        .expect("define Counter");

    let new_id = module
        .add_function("new_counter", vec![counter_ty], dummy_origin())
        .expect("new_counter");
    {
        let f = module.function_mut(new_id).expect("f");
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

    let get_id = module
        .add_function("get_count", vec![i32_ty], dummy_origin())
        .expect("get_count");
    {
        let f = module.function_mut(get_id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: counter_ty,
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

    let inc_id = module
        .add_function("inc_count", vec![], dummy_origin())
        .expect("inc_count");
    {
        let f = module.function_mut(inc_id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        target: counter_ty,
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

    let plan = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[
            CExportSpec::renamed("new_counter", "c_new_counter"),
            CExportSpec::renamed("get_count", "c_get_count"),
            CExportSpec::renamed("inc_count", "c_inc_count"),
        ],
    )
    .expect("opaque handle plan");
    assert!(plan.has_opaque_handle());
    assert!(plan.needs_runtime_abort());
    assert!(plan.opaque_handle_drop_types().contains(&counter_ty));
    let header = plan.render_c_header("KOVEN_V05_HANDLE_H");
    assert!(
        header.contains("typedef struct Koven_Counter Koven_Counter;"),
        "{header}"
    );
    assert!(
        header.contains("KOVEN_API void Counter_free(Koven_Counter *handle);"),
        "{header}"
    );
    assert!(
        header.contains("KOVEN_API Koven_Counter *c_new_counter(int32_t arg0);"),
        "{header}"
    );
    assert!(
        header.contains("KOVEN_API int32_t c_get_count(const Koven_Counter *arg0);"),
        "{header}"
    );
    assert!(
        header.contains("KOVEN_API void c_inc_count(Koven_Counter **arg0, int32_t arg1);"),
        "{header}"
    );
    let elf_map = plan.render_elf_version_script("KOVEN_V05");
    assert!(elf_map.contains("Counter_free;"), "{elf_map}");
    let macho = plan.render_macho_exported_symbols_list();
    assert!(macho.contains("_Counter_free\n"), "{macho}");

    // By-value consuming handle param is rejected
    let consume_id = module
        .add_function("consume_counter", vec![], dummy_origin())
        .expect("consume_counter");
    {
        let f = module.function_mut(consume_id).expect("f");
        let entry = f
            .add_block(vec![EntityType::Value(counter_ty)], dummy_origin())
            .expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }
    let err = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::same_name("consume_counter")],
    )
    .expect_err("by-value handle consume must be rejected");
    assert!(
        matches!(
            err,
            CAbiError::UnsupportedParameter {
                reason: "by-value consuming opaque handle parameters are excluded from C ABI; pass borrowed or inout",
                ..
            }
        ),
        "unexpected error: {err:?}"
    );
}

#[test]
fn classifier_accepts_readonly_callback_and_renders_trampoline_contract() {
    use crate::ssa::model::CallableSignature;
    let mut program = Program::default();
    let module_id = program.add_module("v05_cb");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);
    let cb_ty = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![EntityType::Value(i32_ty)],
            returns: vec![bool_ty],
            never_returns: false,
        },
    });
    let fn_id = module
        .add_function("filter_int", vec![bool_ty], dummy_origin())
        .expect("filter_int");
    {
        let f = module.function_mut(fn_id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Value(i32_ty), EntityType::Value(cb_ty)],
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
        &[CExportSpec::renamed("filter_int", "c_filter_int")],
    )
    .expect("callback plan");
    assert!(plan.has_callback());
    assert!(plan.uses_bool());
    assert!(plan.needs_runtime_abort());
    let header = plan.render_c_header("KOVEN_V05_CB_H");
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(
        header.contains(
            "KOVEN_API bool c_filter_int(int32_t arg0, bool (*arg1_fn)(int32_t, void *user_data), void *arg1_data);"
        ),
        "{header}"
    );
    assert!(
        header
            .contains("non-null synchronous borrowed callback (must not escape, bool-normalized)"),
        "{header}"
    );
}

#[test]
fn exclusive_loan_callback_param_is_rejected() {
    use crate::ssa::model::CallableSignature;
    let mut program = Program::default();
    let module_id = program.add_module("v05_cb_excl");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let cb_ty = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![EntityType::Loan {
                kind: LoanKind::Exclusive,
                target: i32_ty,
            }],
            returns: vec![],
            never_returns: false,
        },
    });
    let fn_id = module
        .add_function("bad_cb", vec![], dummy_origin())
        .expect("bad_cb");
    {
        let f = module.function_mut(fn_id).expect("f");
        let entry = f
            .add_block(vec![EntityType::Value(cb_ty)], dummy_origin())
            .expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }
    let err = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::same_name("bad_cb")],
    )
    .expect_err("exclusive loan callback parameter must be rejected");
    assert!(
        matches!(
            err,
            CAbiError::UnsupportedParameter {
                reason: "inout parameters inside read-only callback signatures are excluded from C ABI",
                ..
            }
        ),
        "unexpected error: {err:?}"
    );
}

#[test]
fn inout_callback_param_is_rejected_at_ssa_layer() {
    use crate::ssa::model::CallableSignature;
    let mut program = Program::default();
    let module_id = program.add_module("v05_cb_inout_param");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let cb_ty = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![EntityType::Value(i32_ty)],
            returns: vec![i32_ty],
            never_returns: false,
        },
    });
    let fn_id = module
        .add_function("bad_inout_cb", vec![], dummy_origin())
        .expect("bad_inout_cb");
    {
        let f = module.function_mut(fn_id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target: cb_ty,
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
    let err = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::same_name("bad_inout_cb")],
    )
    .expect_err("inout callback parameter must be rejected");
    assert!(
        matches!(
            err,
            CAbiError::UnsupportedParameter {
                reason: "inout callback parameters are excluded from C ABI; pass as read-only borrowed callback",
                ..
            }
        ),
        "unexpected error: {err:?}"
    );
}

#[test]
fn never_returning_and_multi_return_callbacks_are_rejected_at_ssa_layer() {
    use crate::ssa::model::CallableSignature;

    let mut never_prog = Program::default();
    let mid = never_prog.add_module("v05_cb_never");
    let m = never_prog.module_mut(mid).expect("module");
    let cb_never = m.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![],
            returns: vec![],
            never_returns: true,
        },
    });
    let fn_id = m
        .add_function("bad_never_cb", vec![], dummy_origin())
        .expect("fn");
    {
        let f = m.function_mut(fn_id).expect("f");
        let entry = f
            .add_block(vec![EntityType::Value(cb_never)], dummy_origin())
            .expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }
    let err = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        m,
        &[CExportSpec::same_name("bad_never_cb")],
    )
    .expect_err("never-returning callback must be rejected");
    assert!(
        matches!(
            err,
            CAbiError::UnsupportedParameter {
                reason: "never-returning callback signatures are excluded from C ABI",
                ..
            }
        ),
        "unexpected error: {err:?}"
    );

    let mut multi_prog = Program::default();
    let mid2 = multi_prog.add_module("v05_cb_multi_ret");
    let m2 = multi_prog.module_mut(mid2).expect("module");
    let i32_ty = m2.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let cb_multi = m2.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![],
            returns: vec![i32_ty, i32_ty],
            never_returns: false,
        },
    });
    let fn_id2 = m2
        .add_function("bad_multi_cb", vec![], dummy_origin())
        .expect("fn2");
    {
        let f = m2.function_mut(fn_id2).expect("f2");
        let entry = f
            .add_block(vec![EntityType::Value(cb_multi)], dummy_origin())
            .expect("entry2");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term2");
    }
    let err2 = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        m2,
        &[CExportSpec::same_name("bad_multi_cb")],
    )
    .expect_err("multi-return callback must be rejected");
    assert!(
        matches!(
            err2,
            CAbiError::UnsupportedParameter {
                reason: "multiple return values inside callback signatures are excluded from C ABI",
                ..
            }
        ),
        "unexpected error: {err2:?}"
    );
}

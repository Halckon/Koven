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
                reason: "inout String parameters are only supported on Unit-, scalar-, or POD-struct-returning functions",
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

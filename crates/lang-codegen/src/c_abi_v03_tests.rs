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

    let err = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::same_name("bad_inout_opt")],
    )
    .expect_err("exclusive inout nullable scalar should be rejected");
    assert!(matches!(
        err,
        CAbiError::UnsupportedParameter { index: 0, .. }
    ));
}

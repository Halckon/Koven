//! Unit tests for C ABI v0.8 extensions:
//! - Exported functions accepting `String?` (`CParamPassing::NullableStringView`)
//! - Synchronous borrowed callbacks accepting `String?` (`CCallbackParamKind::NullableStringView`)
//! - Rejection of `inout String?` export parameters and by-value `String?` callback parameters

use super::*;
use crate::ssa::model::{CallableSignature, EntityType, LoanKind, Origin, Program, TerminatorKind};
use lang_frontend::source::SourceMap;

fn dummy_origin() -> Origin {
    let mut sources = SourceMap::default();
    let source = sources
        .add_source("c-abi-v08-test.ko", "fun demo() {}")
        .expect("source");
    Origin::Source(sources.span(source, 0, 3).expect("span"))
}

#[test]
fn classifier_accepts_nullable_string_view_param_and_rejects_inout() {
    let mut program = Program::default();
    let module_id = program.add_module("v08_opt_str_param");
    let module = program.module_mut(module_id).expect("module");
    let str_ty = module.add_string_owner_type();
    let opt_str_ty = module.intern_type(SsaTypeKind::InlineNullable {
        inner: str_ty,
        niche: true,
    });
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });

    let fn_ok = module
        .add_function("opt_len", vec![i32_ty], dummy_origin())
        .expect("opt_len");
    {
        let f = module.function_mut(fn_ok).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: opt_str_ty,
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
            &[CExportSpec::renamed("opt_len", "c_opt_len")],
        )
        .expect("String? view param should be accepted");
        assert!(plan.has_nullable_string_view());
        assert!(plan.uses_stddef());
        assert!(plan.uses_bool());
        assert!(plan.needs_runtime_abort());
        assert!(plan.needs_empty_string_sentinel());
        assert_eq!(
            plan.exports[0].parameters[0].passing,
            CParamPassing::NullableStringView
        );
        assert_eq!(plan.exports[0].parameters[0].physical_slots.len(), 3);
        let header = plan.render_c_header("KOVEN_V08_OPT_STR_PARAM_H");
        assert!(header.contains("#include <stddef.h>"), "{header}");
        assert!(header.contains("#include <stdbool.h>"), "{header}");
        assert!(
            header.contains(
                "arg0 nullable UTF-8 view (present=false => null; present=true allows NULL+0)"
            ),
            "{header}"
        );
        assert!(
            header.contains(
                "KOVEN_API int32_t c_opt_len(const uint8_t *arg0_ptr, size_t arg0_len, bool arg0_present);"
            ),
            "{header}"
        );
    }

    let fn_bad = module
        .add_function("inout_opt_str", vec![i32_ty], dummy_origin())
        .expect("inout_opt_str");
    {
        let f = module.function_mut(fn_bad).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target: opt_str_ty,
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
        &[CExportSpec::same_name("inout_opt_str")],
    )
    .expect_err("inout String? param must be rejected");
    assert!(
        err.to_string().contains("inout nullable String parameters"),
        "{err}"
    );
}

#[test]
fn classifier_accepts_nullable_string_view_callback_param_and_rejects_by_value() {
    let mut program = Program::default();
    let module_id = program.add_module("v08_cb_opt_str_param");
    let module = program.module_mut(module_id).expect("module");
    let str_ty = module.add_string_owner_type();
    let opt_str_ty = module.intern_type(SsaTypeKind::InlineNullable {
        inner: str_ty,
        niche: true,
    });
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });

    let cb_ok = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![EntityType::Loan {
                kind: LoanKind::Shared,
                target: opt_str_ty,
            }],
            returns: vec![i32_ty],
            never_returns: false,
        },
    });
    let fn_ok = module
        .add_function("with_opt_str_cb", vec![i32_ty], dummy_origin())
        .expect("with_opt_str_cb");
    {
        let f = module.function_mut(fn_ok).expect("f");
        let entry = f
            .add_block(vec![EntityType::Value(cb_ok)], dummy_origin())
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
        &[CExportSpec::same_name("with_opt_str_cb")],
    )
    .expect("callback String? param should be accepted");
    assert_eq!(
        plan.callbacks[0].params[0].kind,
        CCallbackParamKind::NullableStringView
    );
    assert!(plan.callbacks[0].needs_stddef());
    assert!(plan.callbacks[0].needs_stdbool());
    assert!(plan.uses_stddef());
    assert!(plan.uses_bool());
    let header = plan.render_c_header("KOVEN_V08_CB_OPT_STR_PARAM_H");
    assert!(
        header.contains("int32_t (*arg0_fn)(const uint8_t *, size_t, bool, void *user_data)"),
        "{header}"
    );

    let cb_bad = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![EntityType::Value(opt_str_ty)],
            returns: vec![i32_ty],
            never_returns: false,
        },
    });
    let fn_bad = module
        .add_function("with_bad_opt_str_cb", vec![i32_ty], dummy_origin())
        .expect("with_bad_opt_str_cb");
    {
        let f = module.function_mut(fn_bad).expect("f");
        let entry = f
            .add_block(vec![EntityType::Value(cb_bad)], dummy_origin())
            .expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }
    let err = plan_c_library_exports(
        CTarget::Aarch64AppleDarwin,
        module,
        &[CExportSpec::same_name("with_bad_opt_str_cb")],
    )
    .expect_err("by-value String? callback param must be rejected");
    assert!(
        err.to_string()
            .contains("by-value consuming nullable String parameters"),
        "{err}"
    );
}

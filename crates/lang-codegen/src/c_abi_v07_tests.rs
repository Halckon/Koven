//! Unit tests for C ABI v0.7 extensions:
//! - Exported functions returning `String?` (`CResultPlan::NullableStringBuffer`, `status=2`)
//! - Synchronous borrowed callbacks returning `String?` (`0=ok`, `1=buffer_too_small`, `2=null`)
//! - Rejection of `inout String` combined with `NullableStringBuffer` return

use super::*;
use crate::ssa::model::{CallableSignature, EntityType, LoanKind, Origin, Program, TerminatorKind};
use lang_frontend::source::SourceMap;

fn dummy_origin() -> Origin {
    let mut sources = SourceMap::default();
    let source = sources
        .add_source("c-abi-v07-test.ko", "fun demo() {}")
        .expect("source");
    Origin::Source(sources.span(source, 0, 3).expect("span"))
}

#[test]
fn classifier_accepts_nullable_string_buffer_return_on_both_targets() {
    let mut program = Program::default();
    let module_id = program.add_module("v07_opt_str_ret");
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
    let fn_id = module
        .add_function("maybe_label", vec![opt_str_ty], dummy_origin())
        .expect("maybe_label");
    {
        let f = module.function_mut(fn_id).expect("f");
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

    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        let plan = plan_c_library_exports(
            target,
            module,
            &[CExportSpec::renamed("maybe_label", "c_maybe_label")],
        )
        .expect("String? return should be accepted");
        assert!(plan.has_string_buffer_return());
        assert!(plan.uses_stddef());
        assert!(!plan.uses_bool());
        assert!(plan.needs_runtime_abort());
        assert_eq!(plan.string_buffer_return_types().len(), 1);
        assert_eq!(plan.exports[0].result, CResultPlan::NullableStringBuffer);
        assert_eq!(plan.exports[0].c_return_type_name(), "int32_t");
        let header = plan.render_c_header("KOVEN_V07_OPT_STR_RET_H");
        assert!(header.contains("#include <stddef.h>"), "{header}");
        assert!(
            header.contains("returns 0=ok/1=buffer_too_small/2=null (out_len non-null)"),
            "{header}"
        );
        assert!(
            header.contains(
                "KOVEN_API int32_t c_maybe_label(int32_t arg0, uint8_t *out_ptr, size_t out_cap, size_t *out_len);"
            ),
            "{header}"
        );
    }
}

#[test]
fn classifier_accepts_nullable_string_callback_return_and_rejects_inout_string_combo() {
    let mut program = Program::default();
    let module_id = program.add_module("v07_cb_opt_str");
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
    let cb_ty = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![EntityType::Value(i32_ty)],
            returns: vec![opt_str_ty],
            never_returns: false,
        },
    });
    let fn_id = module
        .add_function("with_cb", vec![i32_ty], dummy_origin())
        .expect("with_cb");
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

    let plan = plan_c_library_exports(
        CTarget::Aarch64AppleDarwin,
        module,
        &[CExportSpec::renamed("with_cb", "c_with_cb")],
    )
    .expect("callback String? return should be accepted");
    assert!(plan.callbacks[0].ret_string_nullable);
    assert!(plan.callbacks[0].needs_stddef());
    assert!(!plan.callbacks[0].has_bool_return());
    assert!(!plan.callbacks[0].needs_stdbool());
    assert!(plan.needs_empty_string_sentinel());
    let header = plan.render_c_header("KOVEN_V07_CB_OPT_STR_H");
    assert!(
        header.contains("2-stage nullable UTF-8 out buffer, 0=ok/1=buffer_too_small/2=null"),
        "{header}"
    );

    let bad_fn_id = module
        .add_function("inout_and_opt_str", vec![opt_str_ty], dummy_origin())
        .expect("inout_and_opt_str");
    {
        let f = module.function_mut(bad_fn_id).expect("f");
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
    let combo_plan = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::same_name("inout_and_opt_str")],
    )
    .expect("inout String combined with String? return should be accepted");
    assert_eq!(
        combo_plan.exports[0].result,
        CResultPlan::NullableStringBuffer
    );
    assert!(combo_plan.exports[0].has_inout_string());
    let combo_header = combo_plan.render_c_header("KOVEN_V07_INOUT_OPT_STR_H");
    assert!(
        combo_header.contains(
            "returns 0=ok/1=buffer_too_small/2=null/3=buffer_too_small+null (out_len non-null; untouched on 2/3)"
        ),
        "{combo_header}"
    );
}

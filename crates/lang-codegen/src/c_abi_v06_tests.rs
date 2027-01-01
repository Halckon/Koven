//! Unit tests for C ABI v0.6 extensions:
//! - `inout String` combined with opaque handle return (`Koven_T **out_val`, `int32_t` status)
//! - Read-only POD struct parameters (`const S *`) inside synchronous callbacks
//! - Read-only borrowed opaque handle parameters (`const Koven_T *`) inside synchronous callbacks

use super::*;
use crate::ssa::model::{
    CallableSignature, EntityType, LoanKind, Origin, Ownership, Program, TerminatorKind,
};
use lang_frontend::source::SourceMap;

fn dummy_origin() -> Origin {
    let mut sources = SourceMap::default();
    let source = sources
        .add_source("c-abi-v06-test.ko", "fun demo() {}")
        .expect("source");
    Origin::Source(sources.span(source, 0, 3).expect("span"))
}

#[test]
fn classifier_accepts_inout_string_with_opaque_handle_return() {
    let mut program = Program::default();
    let module_id = program.add_module("v06_inout_string_handle");
    let module = program.module_mut(module_id).expect("module");
    let str_ty = module.add_string_owner_type();
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let session_ty = module
        .declare_heap_owner("Session")
        .expect("declare Session");
    let payload_ty = module
        .add_aggregate_type("Session.payload", vec![i32_ty])
        .expect("payload");
    module
        .define_heap_owner(session_ty, payload_ty)
        .expect("define Session");

    let fn_id = module
        .add_function("open_session", vec![session_ty], dummy_origin())
        .expect("open_session");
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

    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        let plan = plan_c_library_exports(
            target,
            module,
            &[CExportSpec::renamed("open_session", "c_open_session")],
        )
        .expect("inout String + OpaqueHandleOut should be accepted");
        assert!(plan.has_inout_string());
        assert!(plan.has_opaque_handle());
        assert!(plan.uses_stddef());

        let export = &plan.exports[0];
        assert_eq!(export.c_return_type_name(), "int32_t");
        let site = export.call_site_plan(CCallDirection::ExportWrapper);
        assert_eq!(site.physical_arguments.len(), 4);
        assert_eq!(
            site.physical_arguments[3].kind,
            CSlotKind::MutableHandlePtr(0)
        );

        let header = plan.render_c_header("KOVEN_V06_INOUT_STR_HANDLE_H");
        assert!(
            header.contains(
                "KOVEN_API int32_t c_open_session(uint8_t *arg0_ptr, size_t arg0_cap, size_t *arg0_len, Koven_Session **out_val);"
            ),
            "{header}"
        );
        assert!(
            header.contains(
                "writes non-null out_val (even on 1=buffer_too_small; caller must release); returns 0=ok/1=buffer_too_small; returns owned handle; release with Session_free"
            ),
            "{header}"
        );
    }
}

#[test]
fn classifier_accepts_pod_and_opaque_handle_callback_params() {
    let mut program = Program::default();
    let module_id = program.add_module("v06_cb_pod_handle");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);
    let point_ty = module.intern_type(SsaTypeKind::Aggregate {
        name: "Point".to_owned(),
        fields: vec![i32_ty, bool_ty],
        ownership: Ownership::Copyable,
    });
    let box_ty = module
        .declare_heap_owner("Counter")
        .expect("declare Counter");
    let payload_ty = module
        .add_aggregate_type("Counter.payload", vec![i32_ty])
        .expect("payload");
    module
        .define_heap_owner(box_ty, payload_ty)
        .expect("define Counter");

    let cb_ty = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: point_ty,
                },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: box_ty,
                },
                EntityType::Value(i32_ty),
            ],
            returns: vec![bool_ty],
            never_returns: false,
        },
    });
    let fn_id = module
        .add_function("visit", vec![bool_ty], dummy_origin())
        .expect("visit");
    {
        let f = module.function_mut(fn_id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: point_ty,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: box_ty,
                    },
                    EntityType::Value(cb_ty),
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
        CTarget::Aarch64AppleDarwin,
        module,
        &[CExportSpec::renamed("visit", "c_visit")],
    )
    .expect("callback with POD + opaque handle params");
    assert!(plan.has_callback());
    assert!(plan.has_pod_struct());
    assert!(plan.has_opaque_handle());
    assert!(plan.uses_bool());
    assert_eq!(
        plan.callbacks[0].params[0].kind,
        CCallbackParamKind::PodStruct(0)
    );
    assert_eq!(
        plan.callbacks[0].params[1].kind,
        CCallbackParamKind::OpaqueHandle(0)
    );
    assert_eq!(
        plan.callbacks[0].params[2].kind,
        CCallbackParamKind::Scalar(CScalarType::Int32)
    );

    let header = plan.render_c_header("KOVEN_V06_CB_POD_HANDLE_H");
    assert!(
        header.contains(
            "KOVEN_API bool c_visit(const Point *arg0, const Koven_Counter *arg1, bool (*arg2_fn)(const Point *, const Koven_Counter *, int32_t, void *user_data), void *arg2_data);"
        ),
        "{header}"
    );
}

#[test]
fn by_value_opaque_handle_inside_callback_is_rejected() {
    let mut program = Program::default();
    let module_id = program.add_module("v06_cb_handle_consume");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let h_ty = module.declare_heap_owner("Token").expect("declare Token");
    let payload_ty = module
        .add_aggregate_type("Token.payload", vec![i32_ty])
        .expect("payload");
    module
        .define_heap_owner(h_ty, payload_ty)
        .expect("define Token");

    let cb_ty = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![EntityType::Value(h_ty)],
            returns: vec![],
            never_returns: false,
        },
    });
    let fn_id = module
        .add_function("bad_cb_consume", vec![], dummy_origin())
        .expect("bad_cb_consume");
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
        &[CExportSpec::same_name("bad_cb_consume")],
    )
    .expect_err("by-value opaque handle inside callback must be rejected");
    assert!(
        matches!(
            err,
            CAbiError::UnsupportedParameter {
                reason: "by-value consuming opaque handle parameters inside callback signatures are excluded from C ABI",
                ..
            }
        ),
        "unexpected error: {err:?}"
    );
}

#[test]
fn classifier_accepts_string_view_callback_param_and_emits_stddef() {
    let mut program = Program::default();
    let module_id = program.add_module("v06_cb_str");
    let module = program.module_mut(module_id).expect("module");
    let str_ty = module.add_string_owner_type();
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let cb_ty = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: str_ty,
                },
                EntityType::Value(i32_ty),
            ],
            returns: vec![i32_ty],
            never_returns: false,
        },
    });
    let fn_id = module
        .add_function("on_event", vec![i32_ty], dummy_origin())
        .expect("on_event");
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
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::renamed("on_event", "c_on_event")],
    )
    .expect("callback with String view should be accepted");
    assert!(plan.uses_stddef());
    assert_eq!(
        plan.callbacks[0].params[0].kind,
        CCallbackParamKind::StringView
    );
    let header = plan.render_c_header("KOVEN_V06_CB_STR_H");
    assert!(header.contains("#include <stddef.h>"), "{header}");
    assert!(
        header.contains(
            "KOVEN_API int32_t c_on_event(int32_t (*arg0_fn)(const uint8_t *, size_t, int32_t, void *user_data), void *arg0_data);"
        ),
        "{header}"
    );

    let bad_cb_ty = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![EntityType::Value(str_ty)],
            returns: vec![],
            never_returns: false,
        },
    });
    let bad_fn_id = module
        .add_function("bad_cb_str_val", vec![], dummy_origin())
        .expect("bad_cb_str_val");
    {
        let f = module.function_mut(bad_fn_id).expect("f");
        let entry = f
            .add_block(vec![EntityType::Value(bad_cb_ty)], dummy_origin())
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
        &[CExportSpec::same_name("bad_cb_str_val")],
    )
    .expect_err("by-value String inside callback must be rejected");
    assert!(
        matches!(
            err,
            CAbiError::UnsupportedParameter {
                reason: "by-value consuming String parameters inside callback signatures are excluded from C ABI",
                ..
            }
        ),
        "unexpected error: {err:?}"
    );
}

#[test]
fn classifier_accepts_nullable_scalar_and_pod_callback_params() {
    let mut program = Program::default();
    let module_id = program.add_module("v06_cb_nullable");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);
    let opt_i32 = module.intern_type(SsaTypeKind::InlineNullable {
        inner: i32_ty,
        niche: false,
    });
    let opt_bool = module.intern_type(SsaTypeKind::InlineNullable {
        inner: bool_ty,
        niche: false,
    });
    let pt_ty = module.intern_type(SsaTypeKind::Aggregate {
        name: "Pt".to_owned(),
        fields: vec![i32_ty, bool_ty],
        ownership: Ownership::Copyable,
    });
    let opt_pt = module.intern_type(SsaTypeKind::InlineNullable {
        inner: pt_ty,
        niche: false,
    });

    let cb_ty = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![
                EntityType::Value(opt_i32),
                EntityType::Value(opt_bool),
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: opt_pt,
                },
            ],
            returns: vec![i32_ty],
            never_returns: false,
        },
    });
    let fn_id = module
        .add_function("with_opt_cb", vec![i32_ty], dummy_origin())
        .expect("with_opt_cb");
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
        &[CExportSpec::renamed("with_opt_cb", "c_with_opt_cb")],
    )
    .expect("nullable scalar & POD callback params should be accepted");
    assert!(plan.uses_bool());
    assert_eq!(
        plan.callbacks[0].params[0].kind,
        CCallbackParamKind::NullableScalar(CScalarType::Int32)
    );
    assert_eq!(
        plan.callbacks[0].params[1].kind,
        CCallbackParamKind::NullableScalar(CScalarType::Bool)
    );
    assert_eq!(
        plan.callbacks[0].params[2].kind,
        CCallbackParamKind::NullablePodStruct(0)
    );
    let header = plan.render_c_header("KOVEN_V06_CB_NULLABLE_H");
    assert!(
        header.contains(
            "KOVEN_API int32_t c_with_opt_cb(int32_t (*arg0_fn)(const int32_t *, const bool *, const Pt *, void *user_data), void *arg0_data);"
        ),
        "{header}"
    );
}

#[test]
fn classifier_accepts_pod_struct_callback_return() {
    let mut program = Program::default();
    let module_id = program.add_module("v06_cb_pod_ret");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);
    let pt_ty = module.intern_type(SsaTypeKind::Aggregate {
        name: "Vec2".to_owned(),
        fields: vec![i32_ty, bool_ty],
        ownership: Ownership::Copyable,
    });
    let cb_ty = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![EntityType::Value(i32_ty)],
            returns: vec![pt_ty],
            never_returns: false,
        },
    });
    let fn_id = module
        .add_function("make_vec", vec![i32_ty], dummy_origin())
        .expect("make_vec");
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
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::renamed("make_vec", "c_make_vec")],
    )
    .expect("POD struct callback return should be accepted");
    assert!(plan.has_pod_struct());
    assert!(plan.uses_bool());
    assert_eq!(plan.callbacks[0].ret, None);
    assert_eq!(plan.callbacks[0].ret_pod_struct, Some((0, pt_ty)));
    let header = plan.render_c_header("KOVEN_V06_CB_POD_RET_H");
    assert!(
        header.contains(
            "KOVEN_API int32_t c_make_vec(void (*arg0_fn)(int32_t, Vec2 *out_val, void *user_data), void *arg0_data);"
        ),
        "{header}"
    );
}

#[test]
fn classifier_accepts_nullable_callback_return_and_scalar_slice_param() {
    let mut program = Program::default();
    let module_id = program.add_module("v06_cb_null_ret_slice");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let opt_i32 = module.intern_type(SsaTypeKind::InlineNullable {
        inner: i32_ty,
        niche: false,
    });
    let list_i32 = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: crate::ssa::model::SequentialContainerKind::List,
        element: i32_ty,
    });
    let cb_ty = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![EntityType::Loan {
                kind: LoanKind::Shared,
                target: list_i32,
            }],
            returns: vec![opt_i32],
            never_returns: false,
        },
    });
    let fn_id = module
        .add_function("find_opt", vec![i32_ty], dummy_origin())
        .expect("find_opt");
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
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::renamed("find_opt", "c_find_opt")],
    )
    .expect("nullable callback return + scalar slice param should be accepted");
    assert!(plan.uses_stddef());
    assert!(plan.uses_bool());
    assert_eq!(
        plan.callbacks[0].params[0].kind,
        CCallbackParamKind::ScalarSliceView(CScalarType::Int32)
    );
    assert!(matches!(
        plan.callbacks[0].ret_nullable,
        Some((
            crate::c_abi::callback::CCallbackNullableRet::Scalar(CScalarType::Int32),
            _
        ))
    ));
    let header = plan.render_c_header("KOVEN_V06_CB_NULL_RET_SLICE_H");
    assert!(
        header.contains(
            "KOVEN_API int32_t c_find_opt(bool (*arg0_fn)(const int32_t *, size_t, int32_t *out_val, void *user_data), void *arg0_data);"
        ),
        "{header}"
    );
}

#[test]
fn classifier_accepts_pod_slice_view_callback_param() {
    let mut program = Program::default();
    let module_id = program.add_module("v06_cb_pod_slice");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);
    let item_ty = module.intern_type(SsaTypeKind::Aggregate {
        name: "Row".to_owned(),
        fields: vec![i32_ty, bool_ty],
        ownership: Ownership::Copyable,
    });
    let list_item = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: crate::ssa::model::SequentialContainerKind::List,
        element: item_ty,
    });
    let cb_ty = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![EntityType::Loan {
                kind: LoanKind::Shared,
                target: list_item,
            }],
            returns: vec![i32_ty],
            never_returns: false,
        },
    });
    let fn_id = module
        .add_function("scan_rows", vec![i32_ty], dummy_origin())
        .expect("scan_rows");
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
        &[CExportSpec::renamed("scan_rows", "c_scan_rows")],
    )
    .expect("POD slice callback param should be accepted");
    assert!(plan.uses_stddef());
    assert!(plan.uses_bool());
    assert_eq!(
        plan.callbacks[0].params[0].kind,
        CCallbackParamKind::PodStructSliceView(0)
    );
    let header = plan.render_c_header("KOVEN_V06_CB_POD_SLICE_H");
    assert!(
        header.contains(
            "KOVEN_API int32_t c_scan_rows(int32_t (*arg0_fn)(const Row *, size_t, void *user_data), void *arg0_data);"
        ),
        "{header}"
    );
}

#[test]
fn classifier_accepts_string_buffer_callback_return() {
    let mut program = Program::default();
    let module_id = program.add_module("v06_cb_str_ret");
    let module = program.module_mut(module_id).expect("module");
    let str_ty = module.add_string_owner_type();
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let cb_ty = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![EntityType::Value(i32_ty)],
            returns: vec![str_ty],
            never_returns: false,
        },
    });
    let fn_id = module
        .add_function("fetch_label", vec![i32_ty], dummy_origin())
        .expect("fetch_label");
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

    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        let plan = plan_c_library_exports(
            target,
            module,
            &[CExportSpec::renamed("fetch_label", "c_fetch_label")],
        )
        .expect("callback String return should be accepted");
        assert!(plan.uses_stddef());
        assert_eq!(plan.callbacks[0].ret, None);
        assert_eq!(plan.callbacks[0].ret_string, Some(str_ty));
        let header = plan.render_c_header("KOVEN_V06_CB_STR_RET_H");
        assert!(header.contains("#include <stddef.h>"), "{header}");
        assert!(
            header.contains(
                "KOVEN_API int32_t c_fetch_label(int32_t arg0, int32_t (*arg1_fn)(int32_t, uint8_t *out_ptr, size_t out_cap, size_t *out_len, void *user_data), void *arg1_data);"
            ),
            "{header}"
        );
        assert!(
            header.contains("2-stage UTF-8 out buffer, 0=ok/1=buffer_too_small"),
            "{header}"
        );
    }
}

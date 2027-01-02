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

    let fn_by_value = module
        .add_function("by_value_opt_str", vec![i32_ty], dummy_origin())
        .expect("by_value_opt_str");
    {
        let f = module.function_mut(fn_by_value).expect("f");
        let entry = f
            .add_block(vec![EntityType::Value(opt_str_ty)], dummy_origin())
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
        &[CExportSpec::same_name("by_value_opt_str")],
    )
    .expect_err("by-value String? param must be rejected");
    assert!(
        err.to_string()
            .contains("by-value consuming nullable String parameters"),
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

#[test]
fn classifier_accepts_nullable_slice_view_params_and_rejects_inout() {
    use crate::ssa::model::{Ownership, SequentialContainerKind};

    let mut program = Program::default();
    let module_id = program.add_module("v08_opt_slice_param");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let f64_ty = module.intern_type(SsaTypeKind::Float64);
    let list_i32_ty = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: i32_ty,
    });
    let opt_list_i32_ty = module.intern_type(SsaTypeKind::InlineNullable {
        inner: list_i32_ty,
        niche: true,
    });
    let point_ty = module.intern_type(SsaTypeKind::Aggregate {
        name: "Point".to_owned(),
        fields: vec![f64_ty, f64_ty],
        ownership: Ownership::Copyable,
    });
    let list_point_ty = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: point_ty,
    });
    let opt_list_point_ty = module.intern_type(SsaTypeKind::InlineNullable {
        inner: list_point_ty,
        niche: true,
    });

    let fn_scalar = module
        .add_function("opt_sum_i32", vec![i32_ty], dummy_origin())
        .expect("opt_sum_i32");
    {
        let f = module.function_mut(fn_scalar).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: opt_list_i32_ty,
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

    let fn_pod = module
        .add_function("opt_point_count", vec![i32_ty], dummy_origin())
        .expect("opt_point_count");
    {
        let f = module.function_mut(fn_pod).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: opt_list_point_ty,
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
        &[
            CExportSpec::renamed("opt_sum_i32", "c_opt_sum_i32"),
            CExportSpec::renamed("opt_point_count", "c_opt_point_count"),
        ],
    )
    .expect("nullable slice view params should be accepted");
    assert!(plan.has_nullable_scalar_slice_view());
    assert!(plan.has_nullable_pod_slice_view());
    assert!(plan.uses_stddef());
    assert!(plan.uses_bool());
    assert!(plan.needs_runtime_abort());
    assert!(plan.needs_empty_string_sentinel());
    assert_eq!(plan.min_sentinel_alignment(), 8);
    assert_eq!(
        plan.exports[0].parameters[0].passing,
        CParamPassing::NullableScalarSliceView
    );
    assert_eq!(
        plan.exports[1].parameters[0].passing,
        CParamPassing::NullablePodStructSliceView(0)
    );
    let header = plan.render_c_header("KOVEN_V08_OPT_SLICE_H");
    assert!(
        header.contains(
            "KOVEN_API int32_t c_opt_sum_i32(const int32_t *arg0_ptr, size_t arg0_len, bool arg0_present);"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "KOVEN_API int32_t c_opt_point_count(const Point *arg0_ptr, size_t arg0_len, bool arg0_present);"
        ),
        "{header}"
    );

    let fn_bad = module
        .add_function("inout_opt_slice", vec![i32_ty], dummy_origin())
        .expect("inout_opt_slice");
    {
        let f = module.function_mut(fn_bad).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target: opt_list_i32_ty,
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
        &[CExportSpec::same_name("inout_opt_slice")],
    )
    .expect_err("inout nullable slice param must be rejected");
    assert!(
        err.to_string()
            .contains("inout nullable sequence parameters"),
        "{err}"
    );
}

#[test]
fn classifier_accepts_nullable_slice_view_callback_params_and_rejects_by_value() {
    use crate::ssa::model::SequentialContainerKind;

    let mut program = Program::default();
    let module_id = program.add_module("v08_cb_opt_slice");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let char_ty = module.intern_type(SsaTypeKind::Char);
    let list_char_ty = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::Array,
        element: char_ty,
    });
    let opt_list_char_ty = module.intern_type(SsaTypeKind::InlineNullable {
        inner: list_char_ty,
        niche: true,
    });

    let cb_ok = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![EntityType::Loan {
                kind: LoanKind::Shared,
                target: opt_list_char_ty,
            }],
            returns: vec![i32_ty],
            never_returns: false,
        },
    });
    let fn_ok = module
        .add_function("with_opt_char_slice_cb", vec![i32_ty], dummy_origin())
        .expect("with_opt_char_slice_cb");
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
        &[CExportSpec::same_name("with_opt_char_slice_cb")],
    )
    .expect("callback nullable slice param should be accepted");
    assert_eq!(
        plan.callbacks[0].params[0].kind,
        CCallbackParamKind::NullableScalarSliceView(CScalarType::Char)
    );
    assert!(plan.callbacks[0].needs_stddef());
    assert!(plan.callbacks[0].needs_stdbool());
    assert!(plan.callbacks[0].needs_unicode_check());
    let header = plan.render_c_header("KOVEN_V08_CB_OPT_SLICE_H");
    assert!(
        header.contains("int32_t (*arg0_fn)(const uint32_t *, size_t, bool, void *user_data)"),
        "{header}"
    );

    let cb_bad = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![EntityType::Value(opt_list_char_ty)],
            returns: vec![i32_ty],
            never_returns: false,
        },
    });
    let fn_bad = module
        .add_function("with_bad_opt_slice_cb", vec![i32_ty], dummy_origin())
        .expect("with_bad_opt_slice_cb");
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
        &[CExportSpec::same_name("with_bad_opt_slice_cb")],
    )
    .expect_err("by-value nullable slice callback param must be rejected");
    assert!(
        err.to_string()
            .contains("nullable callback sequence parameters"),
        "{err}"
    );
}

#[test]
fn nullable_slice_contract_notes_cover_char_and_bool_constraints() {
    use crate::ssa::model::{Ownership, SequentialContainerKind};

    let mut program = Program::default();
    let module_id = program.add_module("v08_opt_slice_contracts");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);
    let char_ty = module.intern_type(SsaTypeKind::Char);
    let flag_char_ty = module.intern_type(SsaTypeKind::Aggregate {
        name: "FlagChar".to_owned(),
        fields: vec![bool_ty, char_ty],
        ownership: Ownership::Copyable,
    });
    let bools_ty = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: bool_ty,
    });
    let opt_bools = module.intern_type(SsaTypeKind::InlineNullable {
        inner: bools_ty,
        niche: true,
    });
    let chars_ty = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: char_ty,
    });
    let opt_chars = module.intern_type(SsaTypeKind::InlineNullable {
        inner: chars_ty,
        niche: true,
    });
    let flag_chars_ty = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: flag_char_ty,
    });
    let opt_flag_chars = module.intern_type(SsaTypeKind::InlineNullable {
        inner: flag_chars_ty,
        niche: true,
    });

    for (name, ty) in [
        ("f_bools", opt_bools),
        ("f_chars", opt_chars),
        ("f_flag_chars", opt_flag_chars),
    ] {
        let f_id = module
            .add_function(name, vec![i32_ty], dummy_origin())
            .expect("fn");
        let f = module.function_mut(f_id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: ty,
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
        &[
            CExportSpec::same_name("f_bools"),
            CExportSpec::same_name("f_chars"),
            CExportSpec::same_name("f_flag_chars"),
        ],
    )
    .expect("plan");
    assert!(plan.has_char_input());
    let header = plan.render_c_header("KOVEN_V08_OPT_SLICE_CONTRACTS_H");
    assert!(
        header.contains(
            "arg0 nullable aligned bool slice (present=false => null; present=true allows NULL+0; bytes must be 0/1)"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "arg0 nullable aligned Unicode scalar slice (present=false => null; present=true allows NULL+0)"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "arg0 nullable aligned FlagChar slice (present=false => null; present=true allows NULL+0, Unicode, bool bytes must be 0/1)"
        ),
        "{header}"
    );
}

#[test]
fn combined_v08_plan_renders_clean_headers_and_symbol_scripts_across_targets() {
    use crate::ssa::model::{Ownership, SequentialContainerKind};

    let mut program = Program::default();
    let module_id = program.add_module("v08_combined_targets");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let f64_ty = module.intern_type(SsaTypeKind::Float64);
    let str_ty = module.add_string_owner_type();
    let opt_str_ty = module.intern_type(SsaTypeKind::InlineNullable {
        inner: str_ty,
        niche: true,
    });
    let list_i32 = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: i32_ty,
    });
    let opt_list_i32 = module.intern_type(SsaTypeKind::InlineNullable {
        inner: list_i32,
        niche: true,
    });
    let vec2_ty = module.intern_type(SsaTypeKind::Aggregate {
        name: "Vec2".to_owned(),
        fields: vec![f64_ty, f64_ty],
        ownership: Ownership::Copyable,
    });
    let list_vec2 = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: vec2_ty,
    });
    let opt_list_vec2 = module.intern_type(SsaTypeKind::InlineNullable {
        inner: list_vec2,
        niche: true,
    });
    let cb_ty = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: opt_str_ty,
                },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: opt_list_i32,
                },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: opt_list_vec2,
                },
            ],
            returns: vec![i32_ty],
            never_returns: false,
        },
    });

    let f_id = module
        .add_function("eval_all", vec![i32_ty], dummy_origin())
        .expect("eval_all");
    let f = module.function_mut(f_id).expect("f");
    let entry = f
        .add_block(
            vec![
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: opt_str_ty,
                },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: opt_list_i32,
                },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: opt_list_vec2,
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

    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        let plan = plan_c_library_exports(
            target,
            module,
            &[CExportSpec::renamed("eval_all", "c_eval_all")],
        )
        .expect("combined v0.8 plan");
        assert!(plan.has_nullable_string_view());
        assert!(plan.has_nullable_scalar_slice_view());
        assert!(plan.has_nullable_pod_slice_view());
        assert!(plan.uses_stddef());
        assert!(plan.uses_bool());
        assert!(plan.needs_runtime_abort());
        assert!(plan.needs_empty_string_sentinel());
        assert_eq!(plan.min_sentinel_alignment(), 8);

        let header = plan.render_c_header("KOVEN_V08_COMBINED_H");
        assert!(header.contains("const uint8_t *arg0_ptr, size_t arg0_len, bool arg0_present"));
        assert!(header.contains("const int32_t *arg1_ptr, size_t arg1_len, bool arg1_present"));
        assert!(header.contains("const Vec2 *arg2_ptr, size_t arg2_len, bool arg2_present"));
        assert!(
            header.contains(
                "int32_t (*arg3_fn)(const uint8_t *, size_t, bool, const int32_t *, size_t, bool, const Vec2 *, size_t, bool, void *user_data)"
            ),
            "{header}"
        );
        let script = match target {
            CTarget::X86_64LinuxGnu => plan.render_elf_version_script("KOVEN_V08"),
            CTarget::Aarch64AppleDarwin => plan.render_macho_exported_symbols_list(),
        };
        assert!(script.contains("c_eval_all"), "{script}");
    }
}

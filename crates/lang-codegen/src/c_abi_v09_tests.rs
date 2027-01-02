//! Unit tests for C ABI v0.9 refinements:
//! - Enriched callback nullable slice contract notes (`Char` Unicode, `Bool` `0/1`, POD field combinations)
//! - Deduplicated `finalize_export_plan` collision checks for POD structs and opaque handles

use super::*;
use crate::ssa::model::{
    CallableSignature, EntityType, LoanKind, Origin, Ownership, Program, SequentialContainerKind,
    TerminatorKind,
};
use lang_frontend::source::SourceMap;

fn dummy_origin() -> Origin {
    let mut sources = SourceMap::default();
    let source = sources
        .add_source("c-abi-v09-test.ko", "fun demo() {}")
        .expect("source");
    Origin::Source(sources.span(source, 0, 3).expect("span"))
}

#[test]
fn callback_nullable_slice_contract_notes_include_char_bool_and_pod_constraints() {
    let mut program = Program::default();
    let module_id = program.add_module("v09_cb_slice_notes");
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
    let list_bool = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: bool_ty,
    });
    let opt_list_bool = module.intern_type(SsaTypeKind::InlineNullable {
        inner: list_bool,
        niche: true,
    });
    let list_char = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::Array,
        element: char_ty,
    });
    let opt_list_char = module.intern_type(SsaTypeKind::InlineNullable {
        inner: list_char,
        niche: true,
    });
    let list_flag_char = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: flag_char_ty,
    });
    let opt_list_flag_char = module.intern_type(SsaTypeKind::InlineNullable {
        inner: list_flag_char,
        niche: true,
    });

    let cb_ty = module.intern_type(SsaTypeKind::CallableView {
        signature: CallableSignature {
            parameters: vec![
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: opt_list_bool,
                },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: opt_list_char,
                },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: opt_list_flag_char,
                },
            ],
            returns: vec![i32_ty],
            never_returns: false,
        },
    });
    let f_id = module
        .add_function("visit_slices", vec![i32_ty], dummy_origin())
        .expect("visit_slices");
    let f = module.function_mut(f_id).expect("f");
    let entry = f
        .add_block(vec![EntityType::Value(cb_ty)], dummy_origin())
        .expect("entry");
    f.set_terminator(
        entry,
        TerminatorKind::Return { values: vec![] },
        dummy_origin(),
    )
    .expect("term");

    let plan = plan_c_library_exports(
        CTarget::Aarch64AppleDarwin,
        module,
        &[CExportSpec::renamed("visit_slices", "c_visit_slices")],
    )
    .expect("plan should succeed");
    let header = plan.render_c_header("KOVEN_V09_CB_NOTES_H");
    assert!(
        header.contains("arg0 nullable slice view (present=false => null, bool bytes must be 0/1)"),
        "{header}"
    );
    assert!(
        header.contains("arg3 nullable slice view (present=false => null, Unicode)"),
        "{header}"
    );
    assert!(
        header.contains(
            "arg6 nullable FlagChar slice view (present=false => null, Unicode, bool bytes must be 0/1)"
        ),
        "{header}"
    );
}

#[test]
fn finalize_export_plan_detects_pod_and_export_name_collision() {
    let mut program = Program::default();
    let module_id = program.add_module("v09_collision");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let point_ty = module.intern_type(SsaTypeKind::Aggregate {
        name: "MyPoint".to_owned(),
        fields: vec![i32_ty, i32_ty],
        ownership: Ownership::Copyable,
    });

    let f_id = module
        .add_function("make_point", vec![point_ty], dummy_origin())
        .expect("make_point");
    let f = module.function_mut(f_id).expect("f");
    let entry = f.add_block(vec![], dummy_origin()).expect("entry");
    f.set_terminator(
        entry,
        TerminatorKind::Return { values: vec![] },
        dummy_origin(),
    )
    .expect("term");

    let err = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::renamed("make_point", "MyPoint")],
    )
    .expect_err("export colliding with POD typedef must fail");
    assert!(
        matches!(err, CAbiError::DuplicateExportSymbol(ref name) if name == "MyPoint"),
        "{err:?}"
    );
}

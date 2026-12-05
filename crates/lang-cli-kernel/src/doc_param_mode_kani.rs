use crate::doc_param_mode::{DOC_API_SCHEMA_VERSION, DocParameterMode, doc_parameter_mode_label};

#[kani::proof]
#[kani::unwind(10)]
fn verify_cli_doc_param_mode_bijection_exhaustive() {
    let modes = [
        DocParameterMode::Default,
        DocParameterMode::Borrow,
        DocParameterMode::Own,
        DocParameterMode::Inout,
    ];
    let i: usize = kani::any();
    let j: usize = kani::any();
    kani::assume(i < 4 && j < 4);
    assert_eq!(
        doc_parameter_mode_label(modes[i]).as_bytes()
            == doc_parameter_mode_label(modes[j]).as_bytes(),
        i == j
    );
}

#[kani::proof]
fn verify_cli_doc_param_mode_labels_nonempty_exhaustive() {
    let modes = [
        DocParameterMode::Default,
        DocParameterMode::Borrow,
        DocParameterMode::Own,
        DocParameterMode::Inout,
    ];
    let i: usize = kani::any();
    kani::assume(i < 4);
    assert!(!doc_parameter_mode_label(modes[i]).is_empty());
}

#[kani::proof]
fn verify_cli_doc_schema_version_constant() {
    assert_eq!(DOC_API_SCHEMA_VERSION, 1);
}

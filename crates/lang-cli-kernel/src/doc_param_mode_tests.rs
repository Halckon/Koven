use crate::doc_param_mode::{DOC_API_SCHEMA_VERSION, DocParameterMode, doc_parameter_mode_label};

#[test]
fn doc_param_mode_labels_and_version() {
    assert_eq!(DOC_API_SCHEMA_VERSION, 1);
    assert_eq!(
        doc_parameter_mode_label(DocParameterMode::Default),
        "default"
    );
    assert_eq!(doc_parameter_mode_label(DocParameterMode::Borrow), "borrow");
    assert_eq!(doc_parameter_mode_label(DocParameterMode::Own), "own");
    assert_eq!(doc_parameter_mode_label(DocParameterMode::Inout), "inout");
}

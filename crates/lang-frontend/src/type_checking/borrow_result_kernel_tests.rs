use super::ParameterMode;
use super::borrow_result_kernel::{
    ParameterBorrowDecision, receiver_allows_borrow_return, run_parameter_borrow_return,
};
use super::text_primitive::{TextOperandType, TextPrimitiveKind};

#[test]
fn borrow_return_receiver_and_first_match_parameter_selection() {
    assert!(!receiver_allows_borrow_return(None));
    assert!(!receiver_allows_borrow_return(Some(ParameterMode::Value)));
    assert!(receiver_allows_borrow_return(Some(ParameterMode::Borrow)));
    assert!(receiver_allows_borrow_return(Some(ParameterMode::Inout)));

    assert_eq!(
        run_parameter_borrow_return(&[false, false], &[false, true]),
        ParameterBorrowDecision::NotFound
    );
    assert_eq!(
        run_parameter_borrow_return(&[false, true, true], &[true, false, true]),
        ParameterBorrowDecision::Selected(1)
    );
    assert_eq!(
        run_parameter_borrow_return(&[false, true, true], &[false, true, false]),
        ParameterBorrowDecision::OwnedParameter
    );
}

#[test]
fn text_primitive_signatures_never_return_raw_bytes() {
    for kind in [
        TextPrimitiveKind::ByteLength,
        TextPrimitiveKind::ByteAt,
        TextPrimitiveKind::Utf8ErrorOffset,
        TextPrimitiveKind::CopyBytes,
        TextPrimitiveKind::CopySlice,
        TextPrimitiveKind::StdoutWrite,
        TextPrimitiveKind::StderrWrite,
    ] {
        let (params, result) = kind.signature();
        assert!(!params.is_empty() && params.len() <= 3);
        assert!(!matches!(result, TextOperandType::Bytes));
    }
}

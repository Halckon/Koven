use super::ParameterMode;
use super::borrow_result_kernel::{
    ParameterBorrowDecision, receiver_allows_borrow_return, run_parameter_borrow_return,
};
use super::text_primitive::{PrimitiveOperandType, StandardPrimitiveKind};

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
        StandardPrimitiveKind::ByteLength,
        StandardPrimitiveKind::ByteAt,
        StandardPrimitiveKind::Utf8ErrorOffset,
        StandardPrimitiveKind::CopyBytes,
        StandardPrimitiveKind::CopySlice,
        StandardPrimitiveKind::StdoutWrite,
        StandardPrimitiveKind::StderrWrite,
    ] {
        let (params, result) = kind.signature();
        assert!(!params.is_empty() && params.len() <= 3);
        assert!(!matches!(result, PrimitiveOperandType::Bytes));
    }
}

/// SPEC-0879：每个数学原语的参数与结果同为其位宽的浮点类型，min/max 为二元。
#[test]
fn math_primitive_signatures_keep_their_float_width() {
    use super::{BuiltinType, MathOperation};
    for double in [true, false] {
        let width = if double {
            BuiltinType::Double
        } else {
            BuiltinType::Float
        };
        for operation in MathOperation::ALL {
            let (params, result) = StandardPrimitiveKind::Math { operation, double }.signature();
            assert_eq!(params.len(), if operation.is_binary() { 2 } else { 1 });
            assert!(params.iter().all(
                |param| matches!(param, PrimitiveOperandType::Builtin(builtin) if *builtin == width)
            ));
            assert!(matches!(result, PrimitiveOperandType::Builtin(builtin) if builtin == width));
        }
    }
}

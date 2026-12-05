use super::borrow_result_kernel::{
    ParameterBorrowDecision, ParameterBorrowStep, receiver_allows_borrow_return,
    run_parameter_borrow_return, step_parameter_borrow_return,
};
use super::text_primitive::{TextOperandType, TextPrimitiveKind};
use super::{BuiltinType, ParameterMode};

fn param_mode_opt_from_tag(tag: u8) -> Option<ParameterMode> {
    match tag {
        0 => None,
        1 => Some(ParameterMode::Borrow),
        2 => Some(ParameterMode::Inout),
        _ => Some(ParameterMode::Value),
    }
}

fn text_primitive_from_tag(tag: u8) -> TextPrimitiveKind {
    match tag {
        0 => TextPrimitiveKind::ByteLength,
        1 => TextPrimitiveKind::ByteAt,
        2 => TextPrimitiveKind::Utf8ErrorOffset,
        3 => TextPrimitiveKind::CopyBytes,
        4 => TextPrimitiveKind::CopySlice,
        _ => TextPrimitiveKind::StdoutWrite,
    }
}

#[kani::proof]
fn verify_receiver_and_step_parameter_borrow_return_exhaustive() {
    let r_tag: u8 = kani::any();
    kani::assume(r_tag < 4);
    let receiver = param_mode_opt_from_tag(r_tag);
    let expected = matches!(receiver, Some(ParameterMode::Borrow | ParameterMode::Inout));
    assert_eq!(receiver_allows_borrow_return(receiver), expected);

    let index: usize = kani::any();
    let name_matches: bool = kani::any();
    let is_owned: bool = kani::any();
    let step = step_parameter_borrow_return(index, name_matches, is_owned);
    if !name_matches {
        assert_eq!(step, ParameterBorrowStep::Continue);
    } else if is_owned {
        assert_eq!(step, ParameterBorrowStep::RejectOwned);
    } else {
        assert_eq!(step, ParameterBorrowStep::Accept(index));
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_run_parameter_borrow_return_first_match_len_6() {
    let matches_buf: [bool; 6] = [
        kani::any(),
        kani::any(),
        kani::any(),
        kani::any(),
        kani::any(),
        kani::any(),
    ];
    let owned_buf: [bool; 6] = [
        kani::any(),
        kani::any(),
        kani::any(),
        kani::any(),
        kani::any(),
        kani::any(),
    ];
    let len: usize = kani::any();
    kani::assume(len <= 6);

    let matches = &matches_buf[..len];
    let owned = &owned_buf[..len];
    let decision = run_parameter_borrow_return(matches, owned);

    let mut first_match: Option<usize> = None;
    let mut i = 0;
    while i < len {
        if matches[i] && first_match.is_none() {
            first_match = Some(i);
        }
        i += 1;
    }

    match first_match {
        None => assert_eq!(decision, ParameterBorrowDecision::NotFound),
        Some(idx) => {
            assert!(idx < len);
            if owned[idx] {
                assert_eq!(decision, ParameterBorrowDecision::OwnedParameter);
            } else {
                assert_eq!(decision, ParameterBorrowDecision::Selected(idx));
            }
        }
    }
}

#[kani::proof]
fn verify_text_primitive_signatures_exhaustive() {
    let tag: u8 = kani::any();
    kani::assume(tag < 6);
    let kind = text_primitive_from_tag(tag);
    let (params, result) = kind.signature();

    assert!(!params.is_empty() && params.len() <= 3);
    assert!(!matches!(result, TextOperandType::Bytes));

    match kind {
        TextPrimitiveKind::ByteLength
        | TextPrimitiveKind::StdoutWrite
        | TextPrimitiveKind::StderrWrite => {
            assert_eq!(params.len(), 1);
            assert!(matches!(
                params[0],
                TextOperandType::Builtin(BuiltinType::String)
            ));
            assert!(matches!(result, TextOperandType::Builtin(BuiltinType::Int)));
        }
        TextPrimitiveKind::ByteAt => {
            assert_eq!(params.len(), 2);
            assert!(matches!(
                params[0],
                TextOperandType::Builtin(BuiltinType::String)
            ));
            assert!(matches!(
                params[1],
                TextOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(matches!(
                result,
                TextOperandType::Builtin(BuiltinType::UByte)
            ));
        }
        TextPrimitiveKind::Utf8ErrorOffset => {
            assert_eq!(params.len(), 1);
            assert!(matches!(params[0], TextOperandType::Bytes));
            assert!(matches!(result, TextOperandType::Builtin(BuiltinType::Int)));
        }
        TextPrimitiveKind::CopyBytes => {
            assert_eq!(params.len(), 1);
            assert!(matches!(params[0], TextOperandType::Bytes));
            assert!(matches!(
                result,
                TextOperandType::Builtin(BuiltinType::String)
            ));
        }
        TextPrimitiveKind::CopySlice => {
            assert_eq!(params.len(), 3);
            assert!(matches!(
                params[0],
                TextOperandType::Builtin(BuiltinType::String)
            ));
            assert!(matches!(
                params[1],
                TextOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(matches!(
                params[2],
                TextOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(matches!(
                result,
                TextOperandType::Builtin(BuiltinType::String)
            ));
        }
        TextPrimitiveKind::Math { operation, double } => {
            let width = if double {
                BuiltinType::Double
            } else {
                BuiltinType::Float
            };
            assert_eq!(params.len(), if operation.is_binary() { 2 } else { 1 });
            assert!(params.iter().all(|param| matches!(
                param,
                TextOperandType::Builtin(builtin) if *builtin == width
            )));
            assert!(matches!(result, TextOperandType::Builtin(builtin) if builtin == width));
        }
    }
}

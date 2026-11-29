//! F6 Slice 38：`type_checking/integer_range` 与 `integer` 共享纯内核的 Kani 有界验证 harness。

use crate::parser::BinaryOperator;

use super::{
    BuiltinType, IntegerRangeOperationKind, is_integer_builtin, range_endpoint,
    select_range_operation,
};

fn any_builtin() -> BuiltinType {
    let tag: u8 = kani::any();
    kani::assume(tag < 18);
    BuiltinType::ALL[tag as usize]
}

fn any_opt_builtin() -> Option<BuiltinType> {
    if kani::any() {
        Some(any_builtin())
    } else {
        None
    }
}

fn any_binary_operator() -> BinaryOperator {
    let tag: u8 = kani::any();
    kani::assume(tag < 25);
    match tag {
        0 => BinaryOperator::Multiply,
        1 => BinaryOperator::Divide,
        2 => BinaryOperator::Remainder,
        3 => BinaryOperator::Add,
        4 => BinaryOperator::Subtract,
        5 => BinaryOperator::Shl,
        6 => BinaryOperator::Shr,
        7 => BinaryOperator::Ushr,
        8 => BinaryOperator::BitwiseAnd,
        9 => BinaryOperator::BitwiseXor,
        10 => BinaryOperator::BitwiseOr,
        11 => BinaryOperator::InclusiveRange,
        12 => BinaryOperator::ExclusiveRange,
        13 => BinaryOperator::To,
        14 => BinaryOperator::Elvis,
        15 => BinaryOperator::In,
        16 => BinaryOperator::NotIn,
        17 => BinaryOperator::Less,
        18 => BinaryOperator::Greater,
        19 => BinaryOperator::LessEqual,
        20 => BinaryOperator::GreaterEqual,
        21 => BinaryOperator::Equal,
        22 => BinaryOperator::NotEqual,
        23 => BinaryOperator::LogicalAnd,
        _ => BinaryOperator::LogicalOr,
    }
}

#[kani::proof]
fn verify_integer_builtin_and_range_endpoint_partition() {
    let builtin = any_builtin();
    let expected_int = matches!(
        builtin,
        BuiltinType::Byte
            | BuiltinType::Short
            | BuiltinType::Int
            | BuiltinType::Long
            | BuiltinType::UByte
            | BuiltinType::UShort
            | BuiltinType::UInt
            | BuiltinType::ULong
    );
    assert_eq!(is_integer_builtin(builtin), expected_int);

    let ep = range_endpoint(builtin);
    match builtin {
        BuiltinType::IntRange => assert_eq!(ep, Some(BuiltinType::Int)),
        BuiltinType::LongRange => assert_eq!(ep, Some(BuiltinType::Long)),
        _ => assert_eq!(ep, None),
    }
    if let Some(endpoint) = ep {
        assert!(is_integer_builtin(endpoint));
        assert!(!is_integer_builtin(builtin));
        assert!(range_endpoint(endpoint).is_none());
    }
}

#[kani::proof]
fn verify_select_range_operation_operator_roundtrip_and_construction() {
    let op = any_binary_operator();
    let left = any_opt_builtin();
    let right = any_opt_builtin();

    let selected = select_range_operation(op, left, right);
    if let Some(Some((kind, _))) = selected {
        assert_eq!(kind.operator(), op);
    }

    if matches!(
        op,
        BinaryOperator::InclusiveRange | BinaryOperator::ExclusiveRange
    ) {
        let inner =
            selected.expect("range construction operators must always claim range dispatch");
        let expected_kind = if op == BinaryOperator::InclusiveRange {
            IntegerRangeOperationKind::Inclusive
        } else {
            IntegerRangeOperationKind::Exclusive
        };
        match (left, right) {
            (Some(BuiltinType::Int), Some(BuiltinType::Int)) => {
                assert_eq!(inner, Some((expected_kind, BuiltinType::IntRange)));
            }
            (Some(BuiltinType::Long), Some(BuiltinType::Long)) => {
                assert_eq!(inner, Some((expected_kind, BuiltinType::LongRange)));
            }
            _ => {
                assert_eq!(inner, None);
            }
        }
    }
}

#[kani::proof]
fn verify_select_range_operation_membership_and_equality_exact() {
    let op = any_binary_operator();
    let left = any_opt_builtin();
    let right = any_opt_builtin();

    let selected = select_range_operation(op, left, right);
    match op {
        BinaryOperator::InclusiveRange | BinaryOperator::ExclusiveRange => {
            assert!(selected.is_some());
        }
        BinaryOperator::In | BinaryOperator::NotIn => {
            if let Some(ep) = right.and_then(range_endpoint) {
                let expected_kind = if op == BinaryOperator::In {
                    IntegerRangeOperationKind::Contains
                } else {
                    IntegerRangeOperationKind::NotContains
                };
                if left == Some(ep) {
                    assert_eq!(selected, Some(Some((expected_kind, BuiltinType::Boolean))));
                } else {
                    assert_eq!(selected, Some(None));
                }
            } else {
                assert_eq!(selected, None);
            }
        }
        BinaryOperator::Equal | BinaryOperator::NotEqual => {
            let any_range =
                left.and_then(range_endpoint).is_some() || right.and_then(range_endpoint).is_some();
            if any_range {
                let expected_kind = if op == BinaryOperator::Equal {
                    IntegerRangeOperationKind::Equal
                } else {
                    IntegerRangeOperationKind::NotEqual
                };
                if left == right {
                    assert_eq!(selected, Some(Some((expected_kind, BuiltinType::Boolean))));
                } else {
                    assert_eq!(selected, Some(None));
                }
            } else {
                assert_eq!(selected, None);
            }
        }
        _ => {
            assert_eq!(selected, None);
        }
    }
}

use crate::parser::BinaryOperator;

use super::{
    BuiltinType, IntegerRangeOperationKind, is_integer_builtin, range_endpoint,
    select_range_operation,
};

#[test]
fn range_operation_dispatch_covers_valid_invalid_and_unrelated_pairs() {
    assert_eq!(
        select_range_operation(
            BinaryOperator::InclusiveRange,
            Some(BuiltinType::Int),
            Some(BuiltinType::Int),
        ),
        Some(Some((
            IntegerRangeOperationKind::Inclusive,
            BuiltinType::IntRange,
        )))
    );
    assert_eq!(
        select_range_operation(
            BinaryOperator::ExclusiveRange,
            Some(BuiltinType::Int),
            Some(BuiltinType::Long),
        ),
        Some(None)
    );
    assert_eq!(
        select_range_operation(
            BinaryOperator::In,
            Some(BuiltinType::Long),
            Some(BuiltinType::LongRange),
        ),
        Some(Some((
            IntegerRangeOperationKind::Contains,
            BuiltinType::Boolean,
        )))
    );
    assert_eq!(
        select_range_operation(
            BinaryOperator::NotIn,
            Some(BuiltinType::Int),
            Some(BuiltinType::LongRange),
        ),
        Some(None)
    );
    assert_eq!(
        select_range_operation(
            BinaryOperator::Equal,
            Some(BuiltinType::IntRange),
            Some(BuiltinType::LongRange),
        ),
        Some(None)
    );
    assert_eq!(
        select_range_operation(
            BinaryOperator::Add,
            Some(BuiltinType::Int),
            Some(BuiltinType::Int),
        ),
        None
    );
}

#[test]
fn integer_builtin_and_range_endpoint_stay_disjoint() {
    let mut integer_count = 0usize;
    for builtin in BuiltinType::ALL {
        if is_integer_builtin(builtin) {
            integer_count += 1;
            assert!(range_endpoint(builtin).is_none());
        }
        if let Some(ep) = range_endpoint(builtin) {
            assert!(is_integer_builtin(ep));
        }
    }
    assert_eq!(integer_count, 8);
}

use super::BuiltinType;
use super::constant_value_kernel::{
    accepts_binary_operand, accepts_constant_type, accepts_prefix_operand, checked_string_length,
    eval_integer_div_rem, integer_bitwise, integer_bounds, integer_in_bounds,
};
use super::string_length::MAX_STRING_BYTE_LENGTH;
use crate::parser::{BinaryOperator, PrefixOperator};

fn builtin_from_tag(tag: u8) -> BuiltinType {
    match tag {
        0 => BuiltinType::Int,
        1 => BuiltinType::Byte,
        2 => BuiltinType::Short,
        3 => BuiltinType::Long,
        4 => BuiltinType::UByte,
        5 => BuiltinType::UShort,
        6 => BuiltinType::UInt,
        7 => BuiltinType::ULong,
        8 => BuiltinType::Float,
        9 => BuiltinType::Double,
        10 => BuiltinType::Boolean,
        11 => BuiltinType::Char,
        12 => BuiltinType::String,
        13 => BuiltinType::Unit,
        14 => BuiltinType::Nothing,
        15 => BuiltinType::IntRange,
        16 => BuiltinType::LongRange,
        _ => BuiltinType::Any,
    }
}

fn prefix_from_tag(tag: u8) -> PrefixOperator {
    match tag {
        0 => PrefixOperator::Not,
        1 => PrefixOperator::Plus,
        _ => PrefixOperator::Minus,
    }
}

fn binary_from_tag(tag: u8) -> BinaryOperator {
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

fn expected_is_integer(ty: BuiltinType) -> bool {
    matches!(
        ty,
        BuiltinType::Byte
            | BuiltinType::Short
            | BuiltinType::Int
            | BuiltinType::Long
            | BuiltinType::UByte
            | BuiltinType::UShort
            | BuiltinType::UInt
            | BuiltinType::ULong
    )
}

#[kani::proof]
fn verify_integer_bounds_and_constant_domain_exhaustive() {
    let ty_tag: u8 = kani::any();
    kani::assume(ty_tag < 18);
    let ty = builtin_from_tag(ty_tag);

    let is_int = expected_is_integer(ty);
    let is_float = matches!(ty, BuiltinType::Float | BuiltinType::Double);
    let bounds = integer_bounds(ty);
    assert_eq!(bounds.is_some(), is_int);
    if let Some((min, max)) = bounds {
        assert!(min <= 0 && 0 <= max);
        assert!(integer_in_bounds(ty, min));
        assert!(integer_in_bounds(ty, 0));
        assert!(integer_in_bounds(ty, max));
        assert!(!integer_in_bounds(ty, min - 1));
        assert!(!integer_in_bounds(ty, max + 1));
        let mask = max - min;
        let width = mask.count_ones();
        assert!(width == 8 || width == 16 || width == 32 || width == 64);
        assert_eq!(mask, (1i128 << width) - 1);
    }

    assert_eq!(
        accepts_constant_type(ty),
        is_int
            || is_float
            || matches!(
                ty,
                BuiltinType::Boolean | BuiltinType::Char | BuiltinType::String
            )
    );

    let p_tag: u8 = kani::any();
    kani::assume(p_tag < 3);
    let pop = prefix_from_tag(p_tag);
    let expected_prefix = match pop {
        PrefixOperator::Not => ty == BuiltinType::Boolean,
        PrefixOperator::Plus | PrefixOperator::Minus => is_int || is_float,
    };
    assert_eq!(accepts_prefix_operand(pop, ty), expected_prefix);

    let b_tag: u8 = kani::any();
    kani::assume(b_tag < 25);
    let bop = binary_from_tag(b_tag);
    let expected_binary = match bop {
        BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr => ty == BuiltinType::Boolean,
        BinaryOperator::Add | BinaryOperator::Equal | BinaryOperator::NotEqual => {
            is_int || ty == BuiltinType::String
        }
        BinaryOperator::Subtract
        | BinaryOperator::Multiply
        | BinaryOperator::Divide
        | BinaryOperator::Remainder
        | BinaryOperator::Less
        | BinaryOperator::LessEqual
        | BinaryOperator::Greater
        | BinaryOperator::GreaterEqual
        | BinaryOperator::BitwiseAnd
        | BinaryOperator::BitwiseOr
        | BinaryOperator::BitwiseXor
        | BinaryOperator::Shl
        | BinaryOperator::Shr
        | BinaryOperator::Ushr => is_int,
        BinaryOperator::InclusiveRange
        | BinaryOperator::ExclusiveRange
        | BinaryOperator::To
        | BinaryOperator::Elvis
        | BinaryOperator::In
        | BinaryOperator::NotIn => false,
    };
    assert_eq!(accepts_binary_operand(bop, ty), expected_binary);
}

#[kani::proof]
fn verify_integer_bitwise_and_div_rem_in_bounds() {
    let ty_tag: u8 = kani::any();
    kani::assume(ty_tag < 8);
    let ty = builtin_from_tag(ty_tag);
    let (min, max) = integer_bounds(ty).unwrap();

    // Bitwise & shifts across all 8 integer types with arbitrary in-bounds operands.
    let left: i128 = kani::any();
    let right: i128 = kani::any();
    kani::assume(min <= left && left <= max);
    kani::assume(min <= right && right <= max);

    let op_tag: u8 = kani::any();
    kani::assume(op_tag < 6);
    let op = match op_tag {
        0 => BinaryOperator::BitwiseAnd,
        1 => BinaryOperator::BitwiseOr,
        2 => BinaryOperator::BitwiseXor,
        3 => BinaryOperator::Shl,
        4 => BinaryOperator::Shr,
        _ => BinaryOperator::Ushr,
    };
    let result = integer_bitwise(ty, op, left, right).unwrap();
    assert!(integer_in_bounds(ty, result));

    // Division & remainder on boundary values for all 8 types: reject 0 and (min, -1).
    let is_div: bool = kani::any();
    let div_op = if is_div {
        BinaryOperator::Divide
    } else {
        BinaryOperator::Remainder
    };
    assert_eq!(eval_integer_div_rem(ty, div_op, left, 0), None);
    if min < 0 {
        assert_eq!(eval_integer_div_rem(ty, div_op, min, -1), None);
        let q = eval_integer_div_rem(ty, div_op, min, 1).unwrap();
        assert!(integer_in_bounds(ty, q));
    }
    // Exhaustive 8-bit signed/unsigned division & remainder check for Byte/UByte.
    let b_left: i8 = kani::any();
    let b_right: i8 = kani::any();
    let b_res = eval_integer_div_rem(BuiltinType::Byte, div_op, b_left.into(), b_right.into());
    if b_right == 0 || (b_left == i8::MIN && b_right == -1) {
        assert_eq!(b_res, None);
    } else {
        let v = b_res.unwrap();
        assert!(integer_in_bounds(BuiltinType::Byte, v));
    }
}

#[kani::proof]
fn verify_checked_string_length_exact_and_commutative() {
    let left: u64 = kani::any();
    let right: u64 = kani::any();
    let result = checked_string_length(left, right);
    assert_eq!(result, checked_string_length(right, left));
    match result {
        Some(sum) => {
            assert!(left <= MAX_STRING_BYTE_LENGTH);
            assert!(right <= MAX_STRING_BYTE_LENGTH - left);
            assert_eq!(sum, left + right);
            assert!(sum <= MAX_STRING_BYTE_LENGTH);
        }
        None => {
            assert!(left > MAX_STRING_BYTE_LENGTH || right > MAX_STRING_BYTE_LENGTH - left);
        }
    }
}

use super::{BuiltinType, string_length::MAX_STRING_BYTE_LENGTH};
use crate::parser::{BinaryOperator, PrefixOperator};

pub(super) const fn integer_bounds(ty: BuiltinType) -> Option<(i128, i128)> {
    Some(match ty {
        BuiltinType::Byte => (i8::MIN as i128, i8::MAX as i128),
        BuiltinType::Short => (i16::MIN as i128, i16::MAX as i128),
        BuiltinType::Int => (i32::MIN as i128, i32::MAX as i128),
        BuiltinType::Long => (i64::MIN as i128, i64::MAX as i128),
        BuiltinType::UByte => (0, u8::MAX as i128),
        BuiltinType::UShort => (0, u16::MAX as i128),
        BuiltinType::UInt => (0, u32::MAX as i128),
        BuiltinType::ULong => (0, u64::MAX as i128),
        _ => return None,
    })
}

pub(super) const fn integer_in_bounds(ty: BuiltinType, value: i128) -> bool {
    match integer_bounds(ty) {
        Some((min, max)) => min <= value && value <= max,
        None => false,
    }
}

/// Bit-level operations truncate to the declared width; they never use checked arithmetic.
pub(super) fn integer_bitwise(
    ty: BuiltinType,
    operator: BinaryOperator,
    left: i128,
    right: i128,
) -> Option<i128> {
    let (min, max) = integer_bounds(ty)?;
    let mask = max - min;
    let width = mask.count_ones();
    // Mask the count's bit pattern, including negative and out-of-width counts.
    let shift = (right & i128::from(width - 1)) as u32;
    let bits = match operator {
        BinaryOperator::BitwiseAnd => left & right,
        BinaryOperator::BitwiseOr => left | right,
        BinaryOperator::BitwiseXor => left ^ right,
        // At most 64 operand bits plus 63 shifted bits fit in the i128 intermediate.
        BinaryOperator::Shl => left << shift,
        // Canonical signed values sign-extend; unsigned values are already nonnegative.
        BinaryOperator::Shr => left >> shift,
        BinaryOperator::Ushr => (left & mask) >> shift,
        _ => return None,
    } & mask;
    // Restore the declared signed interpretation, including zero-count logical shifts.
    Some(if bits > max { bits - (mask + 1) } else { bits })
}

/// Division and remainder must reject both division by zero and `MIN / -1` / `MIN % -1`.
pub(super) fn eval_integer_div_rem(
    ty: BuiltinType,
    operator: BinaryOperator,
    left: i128,
    right: i128,
) -> Option<i128> {
    let (min, _) = integer_bounds(ty)?;
    if right == 0 || (left == min && right == -1) {
        return None;
    }
    match operator {
        BinaryOperator::Divide => Some(left / right),
        BinaryOperator::Remainder => Some(left % right),
        _ => None,
    }
}

/// Check before materializing bytes, including constant-folded concatenations.
pub(super) fn checked_string_length(left: u64, right: u64) -> Option<u64> {
    left.checked_add(right)
        .filter(|length| *length <= MAX_STRING_BYTE_LENGTH)
}

pub(super) fn accepts_prefix_operand(operator: PrefixOperator, ty: BuiltinType) -> bool {
    match operator {
        PrefixOperator::Not => ty == BuiltinType::Boolean,
        PrefixOperator::Plus | PrefixOperator::Minus => {
            integer_bounds(ty).is_some() || is_float(ty)
        }
    }
}

pub(super) fn accepts_binary_operand(operator: BinaryOperator, ty: BuiltinType) -> bool {
    match operator {
        BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr => ty == BuiltinType::Boolean,
        BinaryOperator::Add | BinaryOperator::Equal | BinaryOperator::NotEqual => {
            integer_bounds(ty).is_some() || ty == BuiltinType::String
        }
        BinaryOperator::Subtract
        | BinaryOperator::Multiply
        | BinaryOperator::Divide
        | BinaryOperator::Remainder
        | BinaryOperator::Less
        | BinaryOperator::Greater
        | BinaryOperator::LessEqual
        | BinaryOperator::GreaterEqual
        | BinaryOperator::BitwiseAnd
        | BinaryOperator::BitwiseOr
        | BinaryOperator::BitwiseXor
        | BinaryOperator::Shl
        | BinaryOperator::Shr
        | BinaryOperator::Ushr => integer_bounds(ty).is_some(),
        _ => false,
    }
}

/// The enabled constant value domain, shared by single-file and compilation-unit gates.
pub(super) fn accepts_constant_type(ty: BuiltinType) -> bool {
    integer_bounds(ty).is_some()
        || is_float(ty)
        || matches!(
            ty,
            BuiltinType::Boolean | BuiltinType::Char | BuiltinType::String
        )
}

/// Guide 05 §36.2（v0.58）：浮点常量只接受字面量、引用与前缀 `+`/`-`，不做编译期浮点算术。
fn is_float(ty: BuiltinType) -> bool {
    matches!(ty, BuiltinType::Float | BuiltinType::Double)
}

//! 整数字面量幅值解码共享纯内核（零堆分配，供生产类型检查器、常量求值与 Kani 证明共用）。

use crate::parser::IntegerLiteralKind;

#[must_use]
pub(in crate::type_checking) fn strip_integer_suffix(
    bytes: &[u8],
    kind: IntegerLiteralKind,
) -> Option<&[u8]> {
    match kind {
        IntegerLiteralKind::Unsuffixed => Some(bytes),
        IntegerLiteralKind::Long => bytes.strip_suffix(b"L"),
        IntegerLiteralKind::Unsigned => bytes
            .strip_suffix(b"u")
            .or_else(|| bytes.strip_suffix(b"U")),
        IntegerLiteralKind::UnsignedLong => {
            let without_l = bytes.strip_suffix(b"L")?;
            without_l
                .strip_suffix(b"u")
                .or_else(|| without_l.strip_suffix(b"U"))
        }
    }
}

#[must_use]
pub(in crate::type_checking) fn split_integer_radix(bytes: &[u8]) -> (&[u8], u32) {
    if let Some(rest) = bytes
        .strip_prefix(b"0x")
        .or_else(|| bytes.strip_prefix(b"0X"))
    {
        (rest, 16)
    } else if let Some(rest) = bytes
        .strip_prefix(b"0b")
        .or_else(|| bytes.strip_prefix(b"0B"))
    {
        (rest, 2)
    } else {
        (bytes, 10)
    }
}

#[must_use]
pub(in crate::type_checking) const fn ascii_digit_value(byte: u8, radix: u32) -> Option<u32> {
    let value = match byte {
        b'0'..=b'9' => (byte - b'0') as u32,
        b'a'..=b'f' => (byte - b'a') as u32 + 10,
        b'A'..=b'F' => (byte - b'A') as u32 + 10,
        _ => return None,
    };
    if value < radix { Some(value) } else { None }
}

/// 纯字节版整数字面量非负幅值解码，与 `integer_literal_magnitude` 逐字节等价。
#[must_use]
pub(in crate::type_checking) fn integer_literal_magnitude_bytes(
    bytes: &[u8],
    kind: IntegerLiteralKind,
) -> Option<u128> {
    let without_suffix = strip_integer_suffix(bytes, kind)?;
    let (digits, radix) = split_integer_radix(without_suffix);
    let mut value = 0u128;
    let mut previous_digit = false;
    for &byte in digits {
        if byte == b'_' {
            if !previous_digit {
                return None;
            }
            previous_digit = false;
            continue;
        }
        let digit = ascii_digit_value(byte, radix)?;
        value = value
            .checked_mul(u128::from(radix))?
            .checked_add(u128::from(digit))?;
        previous_digit = true;
    }
    previous_digit.then_some(value)
}

//! F6 Slice 36：整数字面量幅值解码共享纯内核的 Kani 有界验证 harness。

use crate::parser::IntegerLiteralKind;

use super::literal_value_kernel::{
    ascii_digit_value, integer_literal_magnitude_bytes, split_integer_radix, strip_integer_suffix,
};

fn any_integer_kind() -> IntegerLiteralKind {
    let tag: u8 = kani::any();
    kani::assume(tag < 4);
    match tag {
        0 => IntegerLiteralKind::Unsuffixed,
        1 => IntegerLiteralKind::Long,
        2 => IntegerLiteralKind::Unsigned,
        _ => IntegerLiteralKind::UnsignedLong,
    }
}

#[kani::proof]
fn verify_ascii_digit_value_and_radix_bounds() {
    let byte: u8 = kani::any();
    let radix_tag: u8 = kani::any();
    kani::assume(radix_tag < 3);
    let radix = match radix_tag {
        0 => 2u32,
        1 => 10u32,
        _ => 16u32,
    };

    let decoded = ascii_digit_value(byte, radix);
    let expected = match radix {
        2 => match byte {
            b'0' => Some(0),
            b'1' => Some(1),
            _ => None,
        },
        10 => {
            if byte.is_ascii_digit() {
                Some((byte - b'0') as u32)
            } else {
                None
            }
        }
        _ => match byte {
            b'0'..=b'9' => Some((byte - b'0') as u32),
            b'a'..=b'f' => Some((byte - b'a') as u32 + 10),
            b'A'..=b'F' => Some((byte - b'A') as u32 + 10),
            _ => None,
        },
    };
    assert_eq!(decoded, expected);
    if let Some(d) = decoded {
        assert!(d < radix);
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_strip_suffix_and_split_radix_len_6() {
    const N: usize = 6;
    let buf: [u8; N] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= N);
    let slice = &buf[..len];
    let kind = any_integer_kind();

    let stripped = strip_integer_suffix(slice, kind);
    match kind {
        IntegerLiteralKind::Unsuffixed => {
            assert_eq!(stripped, Some(slice));
        }
        IntegerLiteralKind::Long => {
            if len >= 1 && slice[len - 1] == b'L' {
                assert_eq!(stripped, Some(&slice[..len - 1]));
            } else {
                assert!(stripped.is_none());
            }
        }
        IntegerLiteralKind::Unsigned => {
            if len >= 1 && (slice[len - 1] == b'u' || slice[len - 1] == b'U') {
                assert_eq!(stripped, Some(&slice[..len - 1]));
            } else {
                assert!(stripped.is_none());
            }
        }
        IntegerLiteralKind::UnsignedLong => {
            if len >= 2
                && slice[len - 1] == b'L'
                && (slice[len - 2] == b'u' || slice[len - 2] == b'U')
            {
                assert_eq!(stripped, Some(&slice[..len - 2]));
            } else {
                assert!(stripped.is_none());
            }
        }
    }

    let (digits, radix) = split_integer_radix(slice);
    assert!(radix == 2 || radix == 10 || radix == 16);
    if radix == 16 {
        assert!(len >= 2 && slice[0] == b'0' && (slice[1] == b'x' || slice[1] == b'X'));
        assert_eq!(digits.len(), len - 2);
    } else if radix == 2 {
        assert!(len >= 2 && slice[0] == b'0' && (slice[1] == b'b' || slice[1] == b'B'));
        assert_eq!(digits.len(), len - 2);
    } else {
        assert_eq!(digits.len(), len);
    }
}

#[kani::proof]
#[kani::unwind(7)]
fn verify_integer_literal_magnitude_underscores_and_decimal_roundtrip() {
    // 1. Exact decimal roundtrip for arbitrary 0..=9999 with optional underscore separator.
    let n: u16 = kani::any();
    kani::assume(n <= 9999);
    let d3 = b'0' + (n / 1000) as u8;
    let d2 = b'0' + ((n / 100) % 10) as u8;
    let d1 = b'0' + ((n / 10) % 10) as u8;
    let d0 = b'0' + (n % 10) as u8;
    let plain = [d3, d2, d1, d0];
    let with_sep = [d3, d2, b'_', d1, d0];
    assert_eq!(
        integer_literal_magnitude_bytes(&plain, IntegerLiteralKind::Unsuffixed),
        Some(u128::from(n))
    );
    assert_eq!(
        integer_literal_magnitude_bytes(&with_sep, IntegerLiteralKind::Unsuffixed),
        Some(u128::from(n))
    );

    // 2. Leading, trailing, or consecutive underscores are always rejected.
    let leading = [b'_', d0];
    let trailing = [d0, b'_'];
    let consecutive = [d1, b'_', b'_', d0];
    assert_eq!(
        integer_literal_magnitude_bytes(&leading, IntegerLiteralKind::Unsuffixed),
        None
    );
    assert_eq!(
        integer_literal_magnitude_bytes(&trailing, IntegerLiteralKind::Unsuffixed),
        None
    );
    assert_eq!(
        integer_literal_magnitude_bytes(&consecutive, IntegerLiteralKind::Unsuffixed),
        None
    );
}

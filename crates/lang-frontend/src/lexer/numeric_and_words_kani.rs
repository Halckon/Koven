use super::numeric_and_words::{
    DigitScanState, classify_decimal_numeric_kind, classify_radix_integer_suffix,
    compound_word_boundary_allows, is_identifier_continue, is_identifier_start,
};
use super::{FloatLiteralSuffix, IntegerLiteralSuffix, TokenKind};

#[kani::proof]
#[kani::unwind(8)]
fn verify_digit_scan_state_equivalence_len_6() {
    let mut chars = [false; 6]; // true = digit, false = underscore
    let len: usize = kani::any();
    kani::assume(len <= 6);

    let mut state = DigitScanState::INITIAL;
    let mut i = 0usize;
    while i < len {
        let is_digit: bool = kani::any();
        chars[i] = is_digit;
        state = if is_digit {
            state.step_digit()
        } else {
            state.step_underscore()
        };
        i += 1;
    }

    // Independent specification: nonempty, starts with digit, ends with digit, no adjacent `__`.
    let mut no_double_underscore = true;
    let mut j = 1usize;
    while j < len {
        if !chars[j - 1] && !chars[j] {
            no_double_underscore = false;
        }
        j += 1;
    }
    let expected_valid = len > 0 && chars[0] && chars[len - 1] && no_double_underscore;
    assert_eq!(state.finish_valid(), expected_valid);
}

#[kani::proof]
fn verify_numeric_suffix_and_identifier_bytes_exhaustive() {
    let byte: u8 = kani::any();
    let expected_start = byte.is_ascii_alphabetic() || byte == b'_';
    let expected_continue = expected_start || byte.is_ascii_digit();
    assert_eq!(is_identifier_start(byte), expected_start);
    assert_eq!(is_identifier_continue(byte), expected_continue);
    if is_identifier_start(byte) {
        assert!(is_identifier_continue(byte));
    }
    if is_identifier_continue(byte) && !is_identifier_start(byte) {
        assert!(byte.is_ascii_digit());
    }

    let next_opt: Option<u8> = if kani::any() { Some(byte) } else { None };
    assert_eq!(
        compound_word_boundary_allows(next_opt),
        next_opt.is_none_or(|b| !expected_continue)
    );

    let has_fraction: bool = kani::any();
    let first: Option<u8> = if kani::any() { Some(kani::any()) } else { None };
    let second: Option<u8> = if kani::any() { Some(kani::any()) } else { None };

    let (radix_suffix, radix_len) = classify_radix_integer_suffix(first, second);
    assert!(radix_len <= 2);
    match first {
        Some(b'L') => assert_eq!((radix_suffix, radix_len), (IntegerLiteralSuffix::Long, 1)),
        Some(b'u' | b'U') => match second {
            Some(b'L') => assert_eq!(
                (radix_suffix, radix_len),
                (IntegerLiteralSuffix::UnsignedLong, 2)
            ),
            _ => assert_eq!(
                (radix_suffix, radix_len),
                (IntegerLiteralSuffix::Unsigned, 1)
            ),
        },
        _ => assert_eq!((radix_suffix, radix_len), (IntegerLiteralSuffix::None, 0)),
    }

    let (dec_kind, dec_len) = classify_decimal_numeric_kind(has_fraction, first, second);
    assert!(dec_len <= 2);
    if has_fraction {
        match first {
            Some(b'f' | b'F') => assert_eq!(
                (dec_kind, dec_len),
                (TokenKind::FloatLiteral(FloatLiteralSuffix::Float), 1)
            ),
            _ => assert_eq!(
                (dec_kind, dec_len),
                (TokenKind::FloatLiteral(FloatLiteralSuffix::None), 0)
            ),
        }
    } else if matches!(first, Some(b'f' | b'F')) {
        assert_eq!(
            (dec_kind, dec_len),
            (TokenKind::FloatLiteral(FloatLiteralSuffix::Float), 1)
        );
    } else {
        assert_eq!(
            (dec_kind, dec_len),
            (TokenKind::IntegerLiteral(radix_suffix), radix_len)
        );
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_digit_scan_state_monotonicity_and_digits_only_len_6() {
    // 1. Once `invalid_underscore` is set, no subsequent steps can clear it or make `finish_valid` true.
    let mut bad = DigitScanState {
        has_digits: kani::any(),
        last_was_digit: kani::any(),
        invalid_underscore: true,
    };
    let steps: usize = kani::any();
    kani::assume(steps <= 6);
    let mut step = 0usize;
    while step < steps {
        bad = if kani::any() {
            bad.step_digit()
        } else {
            bad.step_underscore()
        };
        assert!(bad.invalid_underscore);
        assert!(!bad.finish_valid());
        step += 1;
    }

    // 2. Any non-empty run of 1..=6 consecutive digits always finishes valid.
    let digits_len: usize = kani::any();
    kani::assume((1..=6).contains(&digits_len));
    let mut good = DigitScanState::INITIAL;
    let mut k = 0usize;
    while k < digits_len {
        good = good.step_digit();
        k += 1;
    }
    assert!(good.finish_valid());
}

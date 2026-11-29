use super::Severity;
use super::kernel::{
    TextValidation, first_duplicate_in_sorted, parse_code_bytes, severity_sort_rank,
    validate_text_bytes,
};

#[kani::proof]
fn verify_parse_code_bytes_bijection_and_rejection() {
    // 1. Any 5-byte buffer parses iff b[0] == b'L' and b[1..5] are ASCII digits, yielding <= 9999.
    let buf: [u8; 5] = [
        kani::any(),
        kani::any(),
        kani::any(),
        kani::any(),
        kani::any(),
    ];
    let expected_ok = buf[0] == b'L'
        && buf[1].is_ascii_digit()
        && buf[2].is_ascii_digit()
        && buf[3].is_ascii_digit()
        && buf[4].is_ascii_digit();
    match parse_code_bytes(&buf) {
        Some(n) => {
            assert!(expected_ok);
            assert!(n <= 9999);
            // Roundtrip digits back to exact ASCII bytes.
            assert_eq!(b'0' + (n / 1000) as u8, buf[1]);
            assert_eq!(b'0' + ((n / 100) % 10) as u8, buf[2]);
            assert_eq!(b'0' + ((n / 10) % 10) as u8, buf[3]);
            assert_eq!(b'0' + (n % 10) as u8, buf[4]);
        }
        None => {
            assert!(!expected_ok);
        }
    }

    // 2. Non-5-byte slices (0..=4 or 6 bytes) are always rejected.
    let buf6: [u8; 6] = [b'L', b'0', b'0', b'0', b'1', kani::any()];
    let len: usize = kani::any();
    kani::assume(len <= 6 && len != 5);
    assert!(parse_code_bytes(&buf6[..len]).is_none());
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_validate_text_bytes_and_severity_rank_len_6() {
    let len: usize = kani::any();
    kani::assume(len <= 6);
    let buf: [u8; 6] = [
        kani::any(),
        kani::any(),
        kani::any(),
        kani::any(),
        kani::any(),
        kani::any(),
    ];
    let slice = &buf[..len];
    let mut has_lb = false;
    let mut i = 0usize;
    while i < len {
        if buf[i] == b'\r' || buf[i] == b'\n' {
            has_lb = true;
        }
        i += 1;
    }
    let expected = if len == 0 {
        TextValidation::Empty
    } else if has_lb {
        TextValidation::Multiline
    } else {
        TextValidation::Valid
    };
    assert_eq!(validate_text_bytes(slice), expected);

    // Severity sort rank: Error strictly precedes Warning.
    assert!(severity_sort_rank(Severity::Error) < severity_sort_rank(Severity::Warning));
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_first_duplicate_in_sorted_len_6() {
    let len: usize = kani::any();
    kani::assume(len <= 6);
    let mut arr = [0u16; 6];
    let mut i = 0usize;
    while i < len {
        let v: u16 = kani::any();
        if i > 0 {
            kani::assume(arr[i - 1] <= v);
        }
        arr[i] = v;
        i += 1;
    }
    let slice = &arr[..len];

    // Independent pairwise duplicate specification.
    let mut any_dup = false;
    let mut a = 0usize;
    while a < len {
        let mut b = a + 1;
        while b < len {
            if arr[a] == arr[b] {
                any_dup = true;
            }
            b += 1;
        }
        a += 1;
    }

    let found = first_duplicate_in_sorted(slice);
    assert_eq!(found.is_some(), any_dup);
    if let Some(dup) = found {
        // Confirm `dup` appears at least twice in `slice`.
        let mut count = 0usize;
        let mut k = 0usize;
        while k < len {
            if arr[k] == dup {
                count += 1;
            }
            k += 1;
        }
        assert!(count >= 2);
    }
}

use super::target_layout_align::{align_up_u128, step_record_field, unsigned_max_u128};

#[kani::proof]
fn verify_codegen_align_up_bounds_u64() {
    let v: u64 = kani::any();
    let idx: u8 = kani::any();
    kani::assume(idx < 7);
    let a: u64 = match idx {
        0 => 0,
        1 => 1,
        2 => 2,
        3 => 4,
        4 => 8,
        5 => 16,
        _ => 32,
    };
    let res = align_up_u128(u128::from(v), u128::from(a));
    if a == 0 {
        assert!(res.is_none());
    } else {
        let out = res.unwrap();
        assert!(out >= u128::from(v));
        assert_eq!(out % u128::from(a), 0);
        assert!(out - u128::from(v) < u128::from(a));
    }
}

#[kani::proof]
fn verify_codegen_align_up_idempotent_u64() {
    let v: u64 = kani::any();
    let idx: u8 = kani::any();
    kani::assume(idx < 7);
    let a: u64 = 1_u64 << idx;
    let once = align_up_u128(u128::from(v), u128::from(a)).unwrap();
    let twice = align_up_u128(once, u128::from(a)).unwrap();
    assert_eq!(once, twice);
}

#[kani::proof]
fn verify_codegen_unsigned_max_bits_full_u32() {
    let bits: u32 = kani::any();
    let max_val = unsigned_max_u128(bits);
    if bits == 0 {
        assert_eq!(max_val, 0);
    } else if bits >= 128 {
        assert_eq!(max_val, u128::MAX);
    } else {
        assert_eq!(max_val, (1_u128 << bits) - 1);
    }
    let _ = step_record_field(0, 1, 0, 0, max_val);
}

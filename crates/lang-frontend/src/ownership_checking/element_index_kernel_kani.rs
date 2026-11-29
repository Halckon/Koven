//! Kani 有界模型检验 harness：验证 `element_index_kernel` 在全 128 位符号域上的幅值边界、溢出拒绝与对合律。

use super::{
    ElementIndexIdentity,
    element_index_kernel::{
        fold_integer_magnitude, fold_prefix_identity, fold_prefix_minus, fold_prefix_plus,
        index_identity_from_value,
    },
};

#[kani::proof]
fn verify_fold_integer_magnitude_full_u128_domain() {
    assert_eq!(fold_integer_magnitude(None), None);
    let m: u128 = kani::any();
    let res = fold_integer_magnitude(Some(m));
    if m <= i128::MAX as u128 {
        assert_eq!(res, Some(m as i128));
        assert_eq!(
            index_identity_from_value(res),
            ElementIndexIdentity::Known(m as i128)
        );
    } else {
        assert_eq!(res, None);
        assert_eq!(
            index_identity_from_value(res),
            ElementIndexIdentity::Unknown
        );
    }
}

#[kani::proof]
fn verify_fold_prefix_minus_overflow_and_involution_full_i128_domain() {
    assert_eq!(fold_prefix_minus(None), None);
    let x: i128 = kani::any();
    assert_eq!(fold_prefix_plus(Some(x)), Some(x));
    let neg = fold_prefix_minus(Some(x));
    if x == i128::MIN {
        assert_eq!(neg, None);
    } else {
        let Some(nv) = neg else {
            panic!("non-MIN i128 must negate without overflow");
        };
        assert_eq!(nv, -x);
        // 非 MIN 上两次取反构成对合律
        assert_eq!(fold_prefix_minus(Some(nv)), Some(x));
    }
}

#[kani::proof]
fn verify_fold_prefix_identity_unknown_absorbing_and_exact_full_i128_domain() {
    let is_minus: bool = kani::any();
    assert_eq!(
        fold_prefix_identity(is_minus, ElementIndexIdentity::Unknown),
        ElementIndexIdentity::Unknown
    );

    let x: i128 = kani::any();
    let folded = fold_prefix_identity(is_minus, ElementIndexIdentity::Known(x));
    if !is_minus {
        assert_eq!(folded, ElementIndexIdentity::Known(x));
    } else if x == i128::MIN {
        assert_eq!(folded, ElementIndexIdentity::Unknown);
    } else {
        assert_eq!(folded, ElementIndexIdentity::Known(-x));
    }
}

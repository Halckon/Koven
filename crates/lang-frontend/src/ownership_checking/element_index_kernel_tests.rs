use super::{
    ElementIndexIdentity,
    element_index_kernel::{
        fold_integer_magnitude, fold_prefix_identity, fold_prefix_minus, fold_prefix_plus,
    },
};

#[test]
fn fold_integer_magnitude_boundaries() {
    assert_eq!(fold_integer_magnitude(None), None);
    assert_eq!(fold_integer_magnitude(Some(0)), Some(0));
    assert_eq!(
        fold_integer_magnitude(Some(i128::MAX as u128)),
        Some(i128::MAX)
    );
    assert_eq!(fold_integer_magnitude(Some((i128::MAX as u128) + 1)), None);
    assert_eq!(fold_integer_magnitude(Some(u128::MAX)), None);
}

#[test]
fn fold_prefix_sign_and_unknown_absorption() {
    assert_eq!(fold_prefix_plus(Some(42)), Some(42));
    assert_eq!(fold_prefix_minus(Some(42)), Some(-42));
    assert_eq!(fold_prefix_minus(Some(i128::MIN)), None);
    assert_eq!(
        fold_prefix_identity(true, ElementIndexIdentity::Known(i128::MIN)),
        ElementIndexIdentity::Unknown
    );
    assert_eq!(
        fold_prefix_identity(false, ElementIndexIdentity::Known(i128::MIN)),
        ElementIndexIdentity::Known(i128::MIN)
    );
    assert_eq!(
        fold_prefix_identity(true, ElementIndexIdentity::Unknown),
        ElementIndexIdentity::Unknown
    );
}

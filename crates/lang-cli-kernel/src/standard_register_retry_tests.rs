use crate::standard_register_retry::{
    should_retry_standard_register, standard_register_max_attempts,
};

#[test]
fn standard_register_retry_bounds() {
    assert_eq!(standard_register_max_attempts(0), 1);
    assert_eq!(standard_register_max_attempts(4), 5);
    assert!(!should_retry_standard_register(false, 1, 4));
    assert!(!should_retry_standard_register(true, 0, 4));
    assert!(should_retry_standard_register(true, 1, 4));
    assert!(should_retry_standard_register(true, 4, 4));
    assert!(!should_retry_standard_register(true, 5, 4));
}

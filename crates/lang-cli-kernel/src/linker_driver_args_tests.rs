use crate::linker_driver_args::{
    DARWIN_LINK_DRIVER, LINUX_LINK_DRIVER, linker_arg_count, native_link_driver_path,
    needs_libm_flag,
};

#[test]
fn host_linker_driver_and_libm_contract() {
    assert_eq!(native_link_driver_path(true), LINUX_LINK_DRIVER);
    assert_eq!(native_link_driver_path(false), DARWIN_LINK_DRIVER);
    assert!(needs_libm_flag(true));
    assert!(!needs_libm_flag(false));
    assert_eq!(linker_arg_count(true), 4);
    assert_eq!(linker_arg_count(false), 3);
}

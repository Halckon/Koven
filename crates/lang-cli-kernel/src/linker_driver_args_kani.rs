use crate::linker_driver_args::{
    DARWIN_LINK_DRIVER, LINUX_LINK_DRIVER, linker_arg_count, native_link_driver_path,
    needs_libm_flag,
};

#[kani::proof]
#[kani::unwind(20)]
fn verify_cli_linker_driver_path_exhaustive() {
    let is_linux: bool = kani::any();
    let driver = native_link_driver_path(is_linux);
    if is_linux {
        assert!(driver == LINUX_LINK_DRIVER);
    } else {
        assert!(driver == DARWIN_LINK_DRIVER);
    }
    assert!(driver.as_bytes()[0] == b'/');
}

#[kani::proof]
fn verify_cli_linker_arg_count_bounds_exhaustive() {
    let is_linux: bool = kani::any();
    let count = linker_arg_count(is_linux);
    assert!(count == 3 + usize::from(needs_libm_flag(is_linux)));
    assert!(count >= 3 && count <= 4);
}

#[kani::proof]
fn verify_cli_linker_libm_iff_linux_exhaustive() {
    let is_linux: bool = kani::any();
    assert!(needs_libm_flag(is_linux) == is_linux);
}

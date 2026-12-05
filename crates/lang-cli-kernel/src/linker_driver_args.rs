//! Host-native linker driver path and `-lm` flag selection kernel.

/// Fixed system linker driver path on Linux hosts.
pub const LINUX_LINK_DRIVER: &str = "/usr/bin/cc";

/// Fixed system linker driver path on non-Linux (macOS) hosts.
pub const DARWIN_LINK_DRIVER: &str = "/usr/bin/clang";

/// Selects the host-native linker driver path.
#[must_use]
pub const fn native_link_driver_path(is_linux: bool) -> &'static str {
    if is_linux {
        LINUX_LINK_DRIVER
    } else {
        DARWIN_LINK_DRIVER
    }
}

/// Returns `true` iff `-lm` must be appended for dynamic floating-point remainder.
#[must_use]
pub const fn needs_libm_flag(is_linux: bool) -> bool {
    is_linux
}

/// Returns the exact linker argument count: `[object, "-o", executable]` (+ `"-lm"` on Linux).
#[must_use]
pub const fn linker_arg_count(is_linux: bool) -> usize {
    if needs_libm_flag(is_linux) { 4 } else { 3 }
}

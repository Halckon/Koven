//! Single-file `kovenc run` compiler-argument shape classification kernel.

/// Classification of single-file `kovenc run` compiler arguments (before `--`, excluding `--project`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeSingleRunShape {
    /// `<source> --source-root <root> --entry <entry>` (len 5).
    WithRootAndEntry,
    /// `<source> --source-root <root>` (len 3).
    WithRoot,
    /// `<source> --entry <entry>` (len 3).
    WithEntry,
    /// `<source>` (len 1).
    Minimal,
    /// Leading argument is an unrecognized `-*` option flag.
    UnknownOption,
    /// Malformed arity, missing required flags, or option-like positional values.
    InvalidUsage,
}

/// Classifies single-file `kovenc run` compiler arguments from structural flags.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub const fn classify_native_single_run_shape(
    len: usize,
    arg0_opt: bool,
    arg0_known_opt: bool,
    arg1_is_root: bool,
    arg1_is_entry: bool,
    arg2_opt: bool,
    arg3_is_entry: bool,
    arg4_opt: bool,
) -> NativeSingleRunShape {
    if len == 5 && !arg0_opt && arg1_is_root && !arg2_opt && arg3_is_entry && !arg4_opt {
        NativeSingleRunShape::WithRootAndEntry
    } else if len == 3 && !arg0_opt && arg1_is_root && !arg2_opt {
        NativeSingleRunShape::WithRoot
    } else if len == 3 && !arg0_opt && arg1_is_entry && !arg2_opt {
        NativeSingleRunShape::WithEntry
    } else if len == 1 && !arg0_opt {
        NativeSingleRunShape::Minimal
    } else if len >= 1 && arg0_opt && !arg0_known_opt {
        NativeSingleRunShape::UnknownOption
    } else {
        NativeSingleRunShape::InvalidUsage
    }
}

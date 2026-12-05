//! Single-file `kovenc build` argument shape classification kernel.

/// Classification of single-file `kovenc build` CLI arguments (excluding `--project`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeSingleBuildShape {
    /// `<source> --source-root <root> --entry <entry> -o <exe>` (len 7).
    WithRootAndEntry,
    /// `<source> --source-root <root> -o <exe>` (len 5).
    WithRoot,
    /// `<source> --entry <entry> -o <exe>` (len 5).
    WithEntry,
    /// `<source> -o <exe>` (len 3).
    Minimal,
    /// Leading argument is an unrecognized `-*` option flag.
    UnknownOption,
    /// Malformed arity, missing required flags, or option-like positional values.
    InvalidUsage,
}

/// Classifies single-file `kovenc build` arguments from structural flags.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub const fn classify_native_single_build_shape(
    len: usize,
    arg0_opt: bool,
    arg0_known_opt: bool,
    arg1_is_root: bool,
    arg1_is_entry: bool,
    arg1_is_o: bool,
    _arg1_opt: bool,
    arg2_opt: bool,
    arg3_is_entry: bool,
    arg3_is_o: bool,
    _arg3_opt: bool,
    arg4_opt: bool,
    arg5_is_o: bool,
    arg6_opt: bool,
) -> NativeSingleBuildShape {
    if len == 7
        && !arg0_opt
        && arg1_is_root
        && !arg2_opt
        && arg3_is_entry
        && !arg4_opt
        && arg5_is_o
        && !arg6_opt
    {
        NativeSingleBuildShape::WithRootAndEntry
    } else if len == 5 && !arg0_opt && arg1_is_root && !arg2_opt && arg3_is_o && !arg4_opt {
        NativeSingleBuildShape::WithRoot
    } else if len == 5 && !arg0_opt && arg1_is_entry && !arg2_opt && arg3_is_o && !arg4_opt {
        NativeSingleBuildShape::WithEntry
    } else if len == 3 && !arg0_opt && arg1_is_o && !arg2_opt {
        NativeSingleBuildShape::Minimal
    } else if len >= 1 && arg0_opt && !arg0_known_opt {
        NativeSingleBuildShape::UnknownOption
    } else {
        NativeSingleBuildShape::InvalidUsage
    }
}

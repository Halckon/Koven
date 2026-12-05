//! Output path preflight and resolved-locator validation for experimental D10 objects.

/// Initial preflight classification on the raw output path before canonicalizing its parent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum D10OutputInitialCheck {
    /// Target already exists on disk (including dangling symlinks).
    AlreadyExists,
    /// Metadata inspection failed with a non-`NotFound` error.
    InspectError,
    /// Output path does not end in a normal filename component.
    MissingNormalFilename,
    /// Raw output is absent and has a normal filename; proceed to canonicalize parent.
    ProceedToParent,
}

/// Resolved-locator classification after canonicalizing parent and checking source overlap.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum D10OutputResolvedCheck {
    /// Canonical parent is not a directory.
    ParentNotDir,
    /// Canonical source path equals normalized output path.
    OverlapsSource,
    /// Normalized output already exists on disk.
    AlreadyExists,
    /// Metadata inspection on normalized output failed with a non-`NotFound` error.
    InspectError,
    /// Normalized output is absent and valid for emission.
    Ok,
}

/// Classifies the initial output check with precedence:
/// `AlreadyExists` > `InspectError` > `MissingNormalFilename` > `ProceedToParent`.
#[must_use]
pub const fn classify_d10_output_initial(
    exists: bool,
    not_found: bool,
    has_normal_filename: bool,
) -> D10OutputInitialCheck {
    if exists {
        D10OutputInitialCheck::AlreadyExists
    } else if !not_found {
        D10OutputInitialCheck::InspectError
    } else if !has_normal_filename {
        D10OutputInitialCheck::MissingNormalFilename
    } else {
        D10OutputInitialCheck::ProceedToParent
    }
}

/// Classifies the resolved output locator with precedence:
/// `ParentNotDir` > `OverlapsSource` > `AlreadyExists` > `InspectError` > `Ok`.
#[must_use]
pub const fn classify_d10_output_resolved(
    parent_is_dir: bool,
    overlaps_source: bool,
    final_exists: bool,
    final_not_found: bool,
) -> D10OutputResolvedCheck {
    if !parent_is_dir {
        D10OutputResolvedCheck::ParentNotDir
    } else if overlaps_source {
        D10OutputResolvedCheck::OverlapsSource
    } else if final_exists {
        D10OutputResolvedCheck::AlreadyExists
    } else if !final_not_found {
        D10OutputResolvedCheck::InspectError
    } else {
        D10OutputResolvedCheck::Ok
    }
}

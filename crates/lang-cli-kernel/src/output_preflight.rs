//! Output path preflight check kernel for `kovenc build --project`.

/// Decision for preflighting an executable output path before reserving temporaries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputPreflightDecision {
    /// Output path overlaps the project manifest path.
    ManifestOverlap,
    /// Output path already exists (including a dangling symlink).
    AlreadyExists,
    /// Output path is absent (`NotFound`) and available for publication.
    Available,
    /// Metadata inspection failed with an unexpected I/O error.
    InspectError,
}

/// Classifies output-path preflight with precedence:
/// `ManifestOverlap` > `AlreadyExists` > `Available` > `InspectError`.
#[must_use]
pub const fn classify_output_preflight(
    manifest_overlaps_output: bool,
    metadata_exists: bool,
    metadata_not_found: bool,
) -> OutputPreflightDecision {
    if manifest_overlaps_output {
        OutputPreflightDecision::ManifestOverlap
    } else if metadata_exists {
        OutputPreflightDecision::AlreadyExists
    } else if metadata_not_found {
        OutputPreflightDecision::Available
    } else {
        OutputPreflightDecision::InspectError
    }
}

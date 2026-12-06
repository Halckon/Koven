//! Pure validation rules for `ConcreteClosure` capture lists and environment slots.

/// Environment aggregate validation outcome for a concrete closure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClosureEnvStatus {
    /// Environment is a local aggregate whose field count matches the capture count.
    Valid,
    /// Environment type is not a local aggregate.
    MissingEnvironment,
    /// Environment aggregate field count differs from the capture count.
    SlotCountMismatch,
}

/// Header validation report for a `ConcreteClosure` type definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClosureCaptureHeaderReport {
    /// True when the concrete closure has zero captures.
    pub empty_captures: bool,
    /// Environment aggregate field count verification status.
    pub env_status: ClosureEnvStatus,
}

/// Validates a concrete closure's capture count against its optional environment field count.
pub const fn check_closure_capture_header(
    capture_count: usize,
    env_field_count: Option<usize>,
) -> ClosureCaptureHeaderReport {
    let env_status = match env_field_count {
        None => ClosureEnvStatus::MissingEnvironment,
        Some(field_count) if field_count == capture_count => ClosureEnvStatus::Valid,
        Some(_) => ClosureEnvStatus::SlotCountMismatch,
    };
    ClosureCaptureHeaderReport {
        empty_captures: capture_count == 0,
        env_status,
    }
}

/// Returns `true` iff a closure environment field type matches the expected capture slot type.
pub const fn is_closure_slot_aligned(expected_matches_field: bool) -> bool {
    expected_matches_field
}

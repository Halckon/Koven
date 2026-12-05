//! Experimental D10 ownership admission failure routing kernel.

/// Classification for `PrepareNamedEntryError::OwnershipAdmission` when diagnostics may be empty.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OwnershipAdmissionRoute {
    /// Emit frontend diagnostics (human or JSON Lines).
    Diagnostics,
    /// No diagnostics were produced; report deferred ownership operationally.
    OperationalDeferred,
}

/// Routes ownership admission failure based on whether diagnostics are non-empty.
#[must_use]
pub const fn classify_ownership_admission_failure(
    diagnostics_empty: bool,
) -> OwnershipAdmissionRoute {
    if diagnostics_empty {
        OwnershipAdmissionRoute::OperationalDeferred
    } else {
        OwnershipAdmissionRoute::Diagnostics
    }
}

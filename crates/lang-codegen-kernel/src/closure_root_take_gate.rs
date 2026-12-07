//! Pure closure `RootPlaceTake` readiness and shared-capture operand admission gates.

/// Verdict for checking whether a closure `RootPlaceTake` has unambiguous active captures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootTakeVerdict {
    /// Captures are unambiguous, active, and unheld by another live owner.
    Ready,
    /// Replaced and stored owners share overlapping capture loans.
    AmbiguousCaptures,
    /// At least one capture loan is inactive.
    LoanInactive,
    /// Another live owner currently holds one of the capture loans.
    OwnerLoanConflict,
}

/// Checks `RootPlaceTake` capture readiness in exact priority order.
pub const fn check_root_take_ready(
    source_differs_from_owner: bool,
    captures_overlap_owner: bool,
    has_inactive_capture: bool,
    has_live_holder: bool,
) -> RootTakeVerdict {
    if source_differs_from_owner && captures_overlap_owner {
        RootTakeVerdict::AmbiguousCaptures
    } else if has_inactive_capture {
        RootTakeVerdict::LoanInactive
    } else if source_differs_from_owner && has_live_holder {
        RootTakeVerdict::OwnerLoanConflict
    } else {
        RootTakeVerdict::Ready
    }
}

/// Verdict for checking a shared capture loan during `ClosureConstruct`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedCaptureVerdict {
    /// Shared capture loan is active and not held by another live owner.
    Valid,
    /// Shared capture loan is inactive.
    LoanInactive,
    /// Shared capture loan is already held by a live owner.
    OwnerLoanConflict,
}

/// Checks a shared capture operand during `ClosureConstruct`.
pub const fn check_shared_capture_operand(
    loan_active: bool,
    has_live_holder: bool,
) -> SharedCaptureVerdict {
    if !loan_active {
        SharedCaptureVerdict::LoanInactive
    } else if has_live_holder {
        SharedCaptureVerdict::OwnerLoanConflict
    } else {
        SharedCaptureVerdict::Valid
    }
}

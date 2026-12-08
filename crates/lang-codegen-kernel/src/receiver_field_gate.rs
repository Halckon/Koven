//! Pure receiver field read, heap-field loan precheck, and exchange provenance gates.

/// Verdict for checking receiver loan liveness and field dependency on `HeapFieldRead`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiverReadVerdict {
    /// Receiver loan is active and has no conflicting field dependent.
    Valid,
    /// Receiver loan is inactive.
    LoanInactive,
    /// Exclusive receiver has an active dependent on the read field.
    LoanDependencyActive,
}

/// Checks receiver state for `HeapFieldRead`.
pub const fn check_receiver_field_read(
    receiver_active: bool,
    receiver_exclusive: bool,
    has_field_dependent: bool,
) -> ReceiverReadVerdict {
    if !receiver_active {
        ReceiverReadVerdict::LoanInactive
    } else if receiver_exclusive && has_field_dependent {
        ReceiverReadVerdict::LoanDependencyActive
    } else {
        ReceiverReadVerdict::Valid
    }
}

/// Precheck route for `ExclusiveHeapFieldLoan` and `SharedHeapFieldLoan`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeapFieldLoanPrecheck {
    /// Base loan is inactive.
    LoanInactive,
    /// Base loan is shared; no further exclusivity checks needed.
    SharedPassthrough,
    /// Exclusive base is not an exact Inout receiver or parameter.
    InvalidInoutBase,
    /// Exclusive base is valid; proceed to check overlapping active loans.
    CheckDependents,
}

/// Decides the precheck route for deriving a heap-field loan.
pub const fn check_heap_field_loan_precheck(
    base_active: bool,
    base_is_shared: bool,
    is_inout_base: bool,
) -> HeapFieldLoanPrecheck {
    if !base_active {
        HeapFieldLoanPrecheck::LoanInactive
    } else if base_is_shared {
        HeapFieldLoanPrecheck::SharedPassthrough
    } else if !is_inout_base {
        HeapFieldLoanPrecheck::InvalidInoutBase
    } else {
        HeapFieldLoanPrecheck::CheckDependents
    }
}

/// Provenance verdict for `HeapReceiverFieldExchange`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiverExchangeProvenance {
    /// All origins are exclusive direct field projections of the current Inout receiver.
    Valid,
    /// Origins do not form a non-empty set of exclusive direct field projections.
    MissingFieldProjection,
    /// At least one parent base is not the current Inout receiver.
    NotCurrentReceiver,
}

/// Checks provenance for `HeapReceiverFieldExchange`.
pub const fn check_receiver_exchange_provenance(
    has_exclusive_field_parents: bool,
    all_current_receiver: bool,
) -> ReceiverExchangeProvenance {
    if !has_exclusive_field_parents {
        ReceiverExchangeProvenance::MissingFieldProjection
    } else if !all_current_receiver {
        ReceiverExchangeProvenance::NotCurrentReceiver
    } else {
        ReceiverExchangeProvenance::Valid
    }
}

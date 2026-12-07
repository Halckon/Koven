//! Pure KovenNative ABI return-terminator and call-argument role binding gates.
//!
//! Extracted from `crates/lang-codegen/src/abi.rs` (SPEC-0667).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Classification enum `ReturnAbiKind` for `abi_boundary_binding`.
pub enum ReturnAbiKind {
    /// Variant `Void`.
    Void,
    /// Variant `Value`.
    Value,
    /// Variant `BorrowAddress`.
    BorrowAddress,
    /// Variant `RangeCarrier`.
    RangeCarrier,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Classification enum `TerminatorReturnKind` for `abi_boundary_binding`.
pub enum TerminatorReturnKind {
    /// Variant `ReturnEmpty`.
    ReturnEmpty,
    /// Variant `ReturnSingle`.
    ReturnSingle,
    /// Variant `ReturnMultiple`.
    ReturnMultiple,
    /// Variant `RangeReturn`.
    RangeReturn,
    /// Variant `BorrowReturn`.
    BorrowReturn,
    /// Variant `Other`.
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Classification enum `BoundReturnKind` for `abi_boundary_binding`.
pub enum BoundReturnKind {
    /// Variant `Void`.
    Void,
    /// Variant `Value`.
    Value,
    /// Variant `BorrowAddress`.
    BorrowAddress,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Classification enum `ParamRoleKind` for `abi_boundary_binding`.
pub enum ParamRoleKind {
    /// Variant `Value`.
    Value,
    /// Variant `LoanAddress`.
    LoanAddress,
    /// Variant `ScopedOwner`.
    ScopedOwner,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Classification enum `ArgEntityKind` for `abi_boundary_binding`.
pub enum ArgEntityKind {
    /// Variant `Value`.
    Value,
    /// Variant `Loan`.
    Loan,
    /// Variant `Place`.
    Place,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Classification enum `BoundArgKind` for `abi_boundary_binding`.
pub enum BoundArgKind {
    /// Variant `Value`.
    Value,
    /// Variant `LoanAddress`.
    LoanAddress,
    /// Variant `ScopedOwner`.
    ScopedOwner,
}

/// Pure decision predicate `bind_return_role`.
#[must_use]
pub const fn bind_return_role(
    abi: ReturnAbiKind,
    term: TerminatorReturnKind,
) -> Option<BoundReturnKind> {
    match (abi, term) {
        (ReturnAbiKind::Void, TerminatorReturnKind::ReturnEmpty) => Some(BoundReturnKind::Void),
        (ReturnAbiKind::Value, TerminatorReturnKind::ReturnSingle) => Some(BoundReturnKind::Value),
        (ReturnAbiKind::RangeCarrier, TerminatorReturnKind::RangeReturn) => {
            Some(BoundReturnKind::Value)
        }
        (ReturnAbiKind::BorrowAddress, TerminatorReturnKind::BorrowReturn) => {
            Some(BoundReturnKind::BorrowAddress)
        }
        _ => None,
    }
}

/// Pure decision predicate `bind_argument_role`.
#[must_use]
pub const fn bind_argument_role(param: ParamRoleKind, arg: ArgEntityKind) -> Option<BoundArgKind> {
    match (param, arg) {
        (ParamRoleKind::Value, ArgEntityKind::Value) => Some(BoundArgKind::Value),
        (ParamRoleKind::LoanAddress, ArgEntityKind::Loan) => Some(BoundArgKind::LoanAddress),
        (ParamRoleKind::ScopedOwner, ArgEntityKind::Value) => Some(BoundArgKind::ScopedOwner),
        _ => None,
    }
}

#[cfg(test)]
#[path = "abi_boundary_binding_tests.rs"]
mod tests;

#[cfg(kani)]
#[path = "abi_boundary_binding_kani.rs"]
mod kani_proofs;

use super::*;

#[kani::proof]
fn verify_bind_return_role_exhaustiveness() {
    let a: u8 = kani::any();
    let t: u8 = kani::any();
    kani::assume(a < 4 && t < 6);
    let abi = match a {
        0 => ReturnAbiKind::Void,
        1 => ReturnAbiKind::Value,
        2 => ReturnAbiKind::BorrowAddress,
        _ => ReturnAbiKind::RangeCarrier,
    };
    let term = match t {
        0 => TerminatorReturnKind::ReturnEmpty,
        1 => TerminatorReturnKind::ReturnSingle,
        2 => TerminatorReturnKind::ReturnMultiple,
        3 => TerminatorReturnKind::RangeReturn,
        4 => TerminatorReturnKind::BorrowReturn,
        _ => TerminatorReturnKind::Other,
    };
    let bound = bind_return_role(abi, term);
    if matches!(
        term,
        TerminatorReturnKind::ReturnMultiple | TerminatorReturnKind::Other
    ) {
        assert!(bound.is_none());
    }
    if matches!(abi, ReturnAbiKind::BorrowAddress) {
        assert_eq!(
            bound == Some(BoundReturnKind::BorrowAddress),
            matches!(term, TerminatorReturnKind::BorrowReturn)
        );
    }
}

#[kani::proof]
fn verify_bind_argument_role_rejects_place() {
    let p: u8 = kani::any();
    kani::assume(p < 3);
    let param = match p {
        0 => ParamRoleKind::Value,
        1 => ParamRoleKind::LoanAddress,
        _ => ParamRoleKind::ScopedOwner,
    };
    assert!(bind_argument_role(param, ArgEntityKind::Place).is_none());
}

#[kani::proof]
fn verify_bind_argument_role_exact_match() {
    let p: u8 = kani::any();
    let a: u8 = kani::any();
    kani::assume(p < 3 && a < 3);
    let param = match p {
        0 => ParamRoleKind::Value,
        1 => ParamRoleKind::LoanAddress,
        _ => ParamRoleKind::ScopedOwner,
    };
    let arg = match a {
        0 => ArgEntityKind::Value,
        1 => ArgEntityKind::Loan,
        _ => ArgEntityKind::Place,
    };
    let bound = bind_argument_role(param, arg);
    assert_eq!(
        bound == Some(BoundArgKind::LoanAddress),
        matches!(
            (param, arg),
            (ParamRoleKind::LoanAddress, ArgEntityKind::Loan)
        )
    );
}

use super::*;

#[test]
fn abi_boundary_bindings_match_exact_roles() {
    assert_eq!(
        bind_return_role(ReturnAbiKind::Void, TerminatorReturnKind::ReturnEmpty),
        Some(BoundReturnKind::Void)
    );
    assert_eq!(
        bind_return_role(ReturnAbiKind::Value, TerminatorReturnKind::ReturnSingle),
        Some(BoundReturnKind::Value)
    );
    assert_eq!(
        bind_return_role(
            ReturnAbiKind::RangeCarrier,
            TerminatorReturnKind::RangeReturn
        ),
        Some(BoundReturnKind::Value)
    );
    assert_eq!(
        bind_return_role(
            ReturnAbiKind::BorrowAddress,
            TerminatorReturnKind::BorrowReturn
        ),
        Some(BoundReturnKind::BorrowAddress)
    );
    assert_eq!(
        bind_return_role(ReturnAbiKind::Value, TerminatorReturnKind::ReturnMultiple),
        None
    );
    assert_eq!(
        bind_argument_role(ParamRoleKind::ScopedOwner, ArgEntityKind::Value),
        Some(BoundArgKind::ScopedOwner)
    );
    assert_eq!(
        bind_argument_role(ParamRoleKind::LoanAddress, ArgEntityKind::Loan),
        Some(BoundArgKind::LoanAddress)
    );
    assert_eq!(
        bind_argument_role(ParamRoleKind::Value, ArgEntityKind::Place),
        None
    );
}

use super::unit_recovery_kernel::{
    dispatch_basic_ownership_by, run_recovery_display_completion_by, select_recovery_stage_by,
};

#[test]
fn recovery_completion_and_stage_selection_short_circuit_strictly() {
    let skipped: Result<Option<u8>, u8> = run_recovery_display_completion_by(false, || {
        panic!("complete_display_types must not run when basic types are invalid");
    });
    assert_eq!(skipped, Ok(None));
    assert_eq!(
        run_recovery_display_completion_by::<u8, u8>(true, || Ok(Some(7))),
        Ok(Some(7))
    );
    assert_eq!(
        run_recovery_display_completion_by::<u8, u8>(true, || Err(9)),
        Err(9)
    );

    let kept: Result<(u8, u8), u8> = select_recovery_stage_by(1, 2, None, |_| {
        panic!("ownership recheck must not run when display completion returns None");
    });
    assert_eq!(kept, Ok((1, 2)));
    assert_eq!(
        select_recovery_stage_by::<u8, u8, u8>(1, 2, Some(3), |c| Ok(*c + 10)),
        Ok((3, 13))
    );
    assert_eq!(
        select_recovery_stage_by::<u8, u8, u8>(1, 2, Some(3), |_| Err(99)),
        Err(99)
    );
}

#[test]
fn basic_ownership_dispatch_short_circuits_not_basic_and_propagates_errors() {
    let not_basic: Result<Result<(u8, u8), u8>, u8> = dispatch_basic_ownership_by(Err(42), |_| {
        panic!("ownership check must not run on NotBasic recovery");
    });
    assert_eq!(not_basic, Ok(Err(42)));

    assert_eq!(
        dispatch_basic_ownership_by::<u8, u8, u8, u8>(Ok(5), |v| Ok(*v * 2)),
        Ok(Ok((5, 10)))
    );
    assert_eq!(
        dispatch_basic_ownership_by::<u8, u8, u8, u8>(Ok(5), |_| Err(77)),
        Err(77)
    );
}

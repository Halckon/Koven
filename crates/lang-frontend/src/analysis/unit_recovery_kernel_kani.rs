//! Kani 有界模型检验 harness：验证 `unit_recovery_kernel` 的三道恢复/分流短路门禁。

use super::unit_recovery_kernel::{
    dispatch_basic_ownership_by, run_recovery_display_completion_by, select_recovery_stage_by,
};

#[kani::proof]
fn verify_run_recovery_display_completion_short_circuit_exhaustive() {
    let has_valid_basic: bool = kani::any();
    let outcome_tag: u8 = kani::any::<u8>() % 3;
    let payload: u8 = kani::any();
    let mut called = false;

    let res: Result<Option<u8>, u8> = run_recovery_display_completion_by(has_valid_basic, || {
        called = true;
        match outcome_tag {
            0 => Err(payload),
            1 => Ok(None),
            _ => Ok(Some(payload)),
        }
    });

    assert_eq!(called, has_valid_basic);
    if !has_valid_basic {
        assert_eq!(res, Ok(None));
    } else {
        match outcome_tag {
            0 => assert_eq!(res, Err(payload)),
            1 => assert_eq!(res, Ok(None)),
            _ => assert_eq!(res, Ok(Some(payload))),
        }
    }
}

#[kani::proof]
fn verify_select_recovery_stage_short_circuit_exhaustive() {
    let typed: u8 = kani::any();
    let owned: u8 = kani::any();
    let has_completed: bool = kani::any();
    let completed_val: u8 = kani::any();
    let recheck_ok: bool = kani::any();
    let rechecked_owned: u8 = kani::any();
    let err_code: u8 = kani::any();

    let completed = if has_completed {
        Some(completed_val)
    } else {
        None
    };
    let mut recheck_called = false;

    let res: Result<(u8, u8), u8> = select_recovery_stage_by(typed, owned, completed, |c| {
        recheck_called = true;
        assert_eq!(*c, completed_val);
        if recheck_ok {
            Ok(rechecked_owned)
        } else {
            Err(err_code)
        }
    });

    assert_eq!(recheck_called, has_completed);
    if !has_completed {
        assert_eq!(res, Ok((typed, owned)));
    } else if recheck_ok {
        assert_eq!(res, Ok((completed_val, rechecked_owned)));
    } else {
        assert_eq!(res, Err(err_code));
    }
}

#[kani::proof]
fn verify_dispatch_basic_ownership_short_circuit_exhaustive() {
    let is_basic: bool = kani::any();
    let val: u8 = kani::any();
    let own_ok: bool = kani::any();
    let owned_val: u8 = kani::any();
    let err_code: u8 = kani::any();

    let validated: Result<u8, u8> = if is_basic { Ok(val) } else { Err(val) };
    let mut check_called = false;

    let res: Result<Result<(u8, u8), u8>, u8> = dispatch_basic_ownership_by(validated, |v| {
        check_called = true;
        assert_eq!(*v, val);
        if own_ok { Ok(owned_val) } else { Err(err_code) }
    });

    assert_eq!(check_called, is_basic);
    if !is_basic {
        assert_eq!(res, Ok(Err(val)));
    } else if own_ok {
        assert_eq!(res, Ok(Ok((val, owned_val))));
    } else {
        assert_eq!(res, Err(err_code));
    }
}

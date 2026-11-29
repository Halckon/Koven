//! Kani 有界模型检验 harness：验证 `final_admission_kernel` 的短路身份门、错误扫描同态律与入口优先级。

use super::final_admission_kernel::{
    OwnershipEntryIdentity, classify_ownership_entry_identity_by, complete_file_identity_valid_by,
    has_blocking_error_by,
};

#[kani::proof]
fn verify_complete_file_identity_gate_and_short_circuit_exhaustive() {
    let s1: bool = kani::any();
    let s2: bool = kani::any();
    let s3: bool = kani::any();
    let s4: bool = kani::any();

    let mut c2 = false;
    let mut c3 = false;
    let mut c4 = false;
    let valid = complete_file_identity_valid_by(
        || s1,
        || {
            c2 = true;
            s2
        },
        || {
            c3 = true;
            s3
        },
        || {
            c4 = true;
            s4
        },
    );

    assert_eq!(valid, s1 && s2 && s3 && s4);
    assert_eq!(c2, s1);
    assert_eq!(c3, s1 && s2);
    assert_eq!(c4, s1 && s2 && s3);
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_has_blocking_error_short_circuit_and_append_len_6() {
    let left_len: usize = kani::any();
    let right_len: usize = kani::any();
    kani::assume(left_len <= 3 && right_len <= 3);
    let total = left_len + right_len;

    let mut buf = [false; 6];
    let mut i = 0;
    while i < total {
        buf[i] = kani::any();
        i += 1;
    }

    let mut visited = 0usize;
    let all_err = has_blocking_error_by(&buf[..total], |&b| {
        visited += 1;
        b
    });
    let left_err = has_blocking_error_by(&buf[..left_len], |&b| b);
    let right_err = has_blocking_error_by(&buf[left_len..total], |&b| b);

    // 拼接同态律
    assert_eq!(all_err, left_err || right_err);
    // 严格短路：若首位即为 Error，最多访问 1 次；无 Error 则访问 total 次
    if !all_err {
        assert_eq!(visited, total);
    } else if total > 0 && buf[0] {
        assert_eq!(visited, 1);
    }
}

#[kani::proof]
fn verify_ownership_entry_identity_precedence_and_short_circuit_exhaustive() {
    let name_ok: bool = kani::any();
    let typed_ok: bool = kani::any();
    let compat_ok: bool = kani::any();
    let mut compat_called = false;

    let res = classify_ownership_entry_identity_by(name_ok, typed_ok, || {
        compat_called = true;
        compat_ok
    });

    assert_eq!(compat_called, name_ok && typed_ok);
    if !name_ok {
        assert_eq!(res, OwnershipEntryIdentity::MismatchedNameSource);
    } else if !typed_ok {
        assert_eq!(res, OwnershipEntryIdentity::MismatchedTypedSource);
    } else if !compat_ok {
        assert_eq!(res, OwnershipEntryIdentity::MismatchedAnalysisIdentity);
    } else {
        assert_eq!(res, OwnershipEntryIdentity::Valid);
    }
}

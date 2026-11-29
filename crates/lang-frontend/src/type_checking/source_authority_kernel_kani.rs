//! Kani 有界模型检验 harness：验证 `source_authority_kernel` 幂等性、通道正交性与模式映射。

use super::{
    ParameterMode, RcOperationKind, StringOperationKind,
    source_authority_kernel::{
        decide_source_grant, is_source_authorized, rc_result_mode, string_operation_receiver_mode,
        string_operation_result_mode,
    },
};

fn reference_contains(slice: &[u32], target: u32) -> bool {
    let mut found = false;
    let mut idx = 0;
    while idx < slice.len() {
        if slice[idx] == target {
            found = true;
        }
        idx += 1;
    }
    found
}

#[kani::proof]
#[kani::unwind(10)]
fn verify_source_grant_idempotence_and_snapshot_lockstep_len_6() {
    let initial_len: usize = kani::any();
    kani::assume(initial_len <= 6);
    let mut buf = [0u32; 7];
    let mut i = 0;
    while i < initial_len {
        buf[i] = kani::any();
        i += 1;
    }
    let candidate: u32 = kani::any();

    let already = is_source_authorized(&buf[..initial_len], &candidate);
    assert_eq!(already, reference_contains(&buf[..initial_len], candidate));

    let first = decide_source_grant(already);
    assert_eq!(first.should_insert, !already);
    assert_eq!(first.should_advance_snapshot, first.should_insert);

    let mut len = initial_len;
    let mut snapshot: u64 = 0;
    if first.should_insert {
        buf[len] = candidate;
        len += 1;
    }
    if first.should_advance_snapshot {
        snapshot += 1;
    }

    // 授权后必处于已授权状态
    assert!(is_source_authorized(&buf[..len], &candidate));
    assert_eq!(snapshot, u64::from(!already));

    // 二次授权同一来源必须严格幂等且不再推进快照
    let second = decide_source_grant(is_source_authorized(&buf[..len], &candidate));
    assert!(!second.should_insert);
    assert!(!second.should_advance_snapshot);
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_three_capability_channels_orthogonal_len_4() {
    let text_len: usize = kani::any();
    let ext_len: usize = kani::any();
    let range_len: usize = kani::any();
    kani::assume(text_len <= 4 && ext_len <= 4 && range_len <= 4);

    let mut text = [0u32; 5];
    let mut ext = [0u32; 5];
    let mut range = [0u32; 5];

    let mut i = 0;
    while i < text_len {
        text[i] = kani::any();
        i += 1;
    }
    i = 0;
    while i < ext_len {
        ext[i] = kani::any();
        i += 1;
    }
    i = 0;
    while i < range_len {
        range[i] = kani::any();
        i += 1;
    }

    let grant_target: u32 = kani::any();
    let query: u32 = kani::any();

    let ext_before = is_source_authorized(&ext[..ext_len], &query);
    let range_before = is_source_authorized(&range[..range_len], &query);

    // 仅向 text 通道授权
    let decision = decide_source_grant(is_source_authorized(&text[..text_len], &grant_target));
    let mut new_text_len = text_len;
    if decision.should_insert {
        text[new_text_len] = grant_target;
        new_text_len += 1;
    }

    // text 通道对目标已授权，且其余两个独立通道对任意 query 完全不变
    assert!(is_source_authorized(&text[..new_text_len], &grant_target));
    assert_eq!(is_source_authorized(&ext[..ext_len], &query), ext_before);
    assert_eq!(
        is_source_authorized(&range[..range_len], &query),
        range_before
    );
}

#[kani::proof]
fn verify_rc_and_string_operation_modes_exhaustive() {
    let rc_kind = if kani::any::<bool>() {
        RcOperationKind::Share
    } else {
        RcOperationKind::Value
    };
    let rc_mode = rc_result_mode(rc_kind);
    let expected_rc = match rc_kind {
        RcOperationKind::Share => ParameterMode::Value,
        RcOperationKind::Value => ParameterMode::Borrow,
    };
    assert_eq!(rc_mode, expected_rc);
    assert_ne!(rc_mode, ParameterMode::Inout);

    let str_kind = StringOperationKind::Clone;
    let str_recv = string_operation_receiver_mode(str_kind);
    let str_res = string_operation_result_mode(str_kind);
    assert_eq!(str_recv, ParameterMode::Borrow);
    assert_eq!(str_res, ParameterMode::Value);
    assert_ne!(str_recv, str_res);
    assert_ne!(str_recv, ParameterMode::Inout);
    assert_ne!(str_res, ParameterMode::Inout);
}

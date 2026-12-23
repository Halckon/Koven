//! Kani 有界模型检验 harness：验证 `when_prefix_jumps_kernel` 的单调性、必停规则与序列同态。

use super::when_prefix_jumps_kernel::{
    CallCalleeShape, CallEvalScope, call_callee_eval_scope, if_stops, sequence_stops_by,
    when_condition_outcome, when_condition_step, when_stops,
};

#[kani::proof]
#[kani::unwind(10)]
fn verify_when_condition_step_and_prefix_monotonicity_len_6() {
    let subjectful: bool = kani::any();
    let is_expr: bool = kani::any();
    let raw_outcome: (bool, bool) = (kani::any(), kani::any());
    let eff = when_condition_outcome(subjectful, is_expr, raw_outcome);
    if !subjectful && is_expr {
        assert_eq!(eff, raw_outcome);
    } else {
        assert_eq!(eff, (true, true));
    }

    let len: usize = kani::any();
    kani::assume(len <= 6);
    let mut stops_arr = [false; 6];
    let mut yes_arr = [false; 6];
    let mut no_arr = [false; 6];
    let mut i = 0;
    while i < len {
        stops_arr[i] = kani::any();
        yes_arr[i] = kani::any();
        no_arr[i] = kani::any();
        i += 1;
    }

    let init_may_match: bool = kani::any();
    let mut cur_match = init_may_match;
    let mut terminated = false;
    let mut idx = 0;
    while idx < len {
        let prev_match = cur_match;
        let step = when_condition_step(cur_match, stops_arr[idx], (yes_arr[idx], no_arr[idx]));
        // 单调性：may_match 一旦为 true 永不退回 false
        if prev_match {
            assert!(step.may_match);
        }
        // operand_stops 为 true 时不修改 may_match 且必终止
        if stops_arr[idx] {
            assert_eq!(step.may_match, prev_match);
            assert!(step.terminates_when);
        } else {
            assert_eq!(step.may_match, prev_match || yes_arr[idx]);
            assert_eq!(step.terminates_when, !no_arr[idx]);
        }
        cur_match = step.may_match;
        if step.terminates_when {
            terminated = true;
            break;
        }
        idx += 1;
    }

    if init_may_match {
        assert!(cur_match);
    }
    if len == 0 {
        assert!(!terminated);
        assert_eq!(cur_match, init_may_match);
    }
}

#[kani::proof]
fn verify_if_when_and_call_callee_stop_rules_exhaustive() {
    let cond_stops: bool = kani::any();
    let then_stops: bool = kani::any();
    let has_else: bool = kani::any();
    let else_val: bool = kani::any();
    let else_stops = if has_else { Some(else_val) } else { None };

    let actual_if = if_stops(cond_stops, then_stops, else_stops);
    // 无 else 分支时，if 必停当且仅当条件必停
    if else_stops.is_none() {
        assert_eq!(actual_if, cond_stops);
    }
    if cond_stops {
        assert!(actual_if);
    }

    let subj_stops: bool = kani::any();
    let may_miss: bool = kani::any();
    let may_complete: bool = kani::any();
    let actual_when = when_stops(subj_stops, may_miss, may_complete);
    // 可漏过所有分支时，when 必停当且仅当 subject 必停
    if may_miss {
        assert_eq!(actual_when, subj_stops);
    }
    // 有分支体可正常完成时，when 必停当且仅当 subject 必停
    if may_complete {
        assert_eq!(actual_when, subj_stops);
    }

    let shape = match kani::any::<u8>() {
        0 => CallCalleeShape::NameOrSuper,
        1 => CallCalleeShape::DirectMember,
        2 => CallCalleeShape::SafeMember,
        _ => CallCalleeShape::Other,
    };
    let scope = call_callee_eval_scope(shape);
    // 安全成员调用绝不无条件求值实参
    if shape == CallCalleeShape::SafeMember {
        assert_eq!(scope, CallEvalScope::ReceiverOnly);
    }
    // 其余 callee 形态都无条件求值全部实参
    assert_eq!(
        matches!(
            scope,
            CallEvalScope::ArgumentsOnly
                | CallEvalScope::ReceiverAndArguments
                | CallEvalScope::CalleeAndArguments
        ),
        shape != CallCalleeShape::SafeMember
    );
    assert_eq!(
        scope == CallEvalScope::CalleeAndArguments,
        shape == CallCalleeShape::Other
    );
}

#[kani::proof]
#[kani::unwind(10)]
fn verify_sequence_stops_homomorphism_len_6() {
    let left_len: usize = kani::any();
    let right_len: usize = kani::any();
    kani::assume(left_len <= 3 && right_len <= 3);

    let mut combined = [false; 6];
    let total = left_len + right_len;
    let mut i = 0;
    while i < total {
        combined[i] = kani::any();
        i += 1;
    }

    let left_stop = sequence_stops_by(&combined[..left_len], |&b| b);
    let right_stop = sequence_stops_by(&combined[left_len..total], |&b| b);
    let mut visited = 0usize;
    let all_stop = sequence_stops_by(&combined[..total], |&b| {
        visited += 1;
        b
    });
    assert_eq!(all_stop, left_stop || right_stop);

    let mut first_true: Option<usize> = None;
    let mut j = 0;
    while j < total {
        if combined[j] && first_true.is_none() {
            first_true = Some(j);
        }
        j += 1;
    }
    assert_eq!(all_stop, first_true.is_some());
    // 严格短路：遇首个 true 立即停止，不再访问后续节点
    match first_true {
        Some(pos) => assert_eq!(visited, pos + 1),
        None => assert_eq!(visited, total),
    }
}

//! Kani bounded verification harnesses for `receiver` two-phase reservation,
//! activation conflict, and immediate-return availability invariants (ADR-0050 Phase A).
use super::{Effect, Input, SharedEnd, check, check_then_return};
use crate::Failure;
use crate::input::{Argument, ElementIndex, Span};

const fn arg(local: usize, start: usize, end: usize, has_element: bool) -> Argument {
    Argument {
        local,
        span: Span { start, end },
        field: None,
        element: if has_element {
            Some(ElementIndex::Unknown)
        } else {
            None
        },
        receiver: false,
        name: None,
    }
}

fn any_effect(inner_span: Span) -> Effect {
    match kani::any::<u8>() % 3 {
        0 => Effect::Move,
        1 => Effect::Shared(SharedEnd::CallReturn),
        _ => Effect::Shared(SharedEnd::InnerReturn(inner_span)),
    }
}

#[kani::proof]
fn receiver_check_two_phase_conflict_and_span_contract() {
    let mutability = [kani::any::<bool>(), kani::any::<bool>()];
    let rec_local: usize = kani::any();
    kani::assume(rec_local <= 2);
    let op_local: usize = kani::any();
    kani::assume(op_local <= 2);

    let inner_ok: bool = kani::any();
    let inner_span = if inner_ok {
        Span { start: 10, end: 11 }
    } else {
        Span { start: 9, end: 10 }
    };
    let effect = any_effect(inner_span);
    let rec_elem: bool = kani::any();
    let op_elem: bool = kani::any();

    let input = Input {
        source_len: 12,
        root_mutability: &mutability,
        receiver: arg(rec_local, 1, 4, rec_elem),
        operand: arg(op_local, 7, 10, op_elem),
        effect,
        activation: Span { start: 11, end: 12 },
    };

    let res = check(&input);
    let invalid_inner = matches!(effect, Effect::Shared(SharedEnd::InnerReturn(_))) && !inner_ok;
    if rec_elem || op_elem || rec_local >= 2 || op_local >= 2 || invalid_inner {
        assert!(matches!(res, Err(Failure::Invalid(_))));
    } else if !mutability[rec_local] {
        assert!(matches!(res, Err(Failure::Unsupported(_))));
    } else if rec_local != op_local {
        assert!(res.is_ok());
    } else {
        match effect {
            Effect::Move | Effect::Shared(SharedEnd::CallReturn) => {
                assert!(matches!(
                    res,
                    Err(Failure::Reject {
                        local,
                        span,
                        conflict: Some(conflict),
                        ..
                    }) if local == rec_local && span == input.operand.span && conflict == input.receiver.span
                ));
            }
            Effect::Shared(SharedEnd::InnerReturn(_)) => {
                assert!(res.is_ok());
            }
        }
    }
}

#[kani::proof]
fn receiver_check_then_return_precedence_and_move_contract() {
    let mutability = [true, kani::any::<bool>(), kani::any::<bool>()];
    let op_local: usize = kani::any();
    kani::assume(op_local < 3);
    let ret_local: usize = kani::any();
    kani::assume(ret_local <= 3);
    let ret_span_ok: bool = kani::any();
    let ret_elem: bool = kani::any();
    let effect = any_effect(Span { start: 10, end: 11 });

    let input = Input {
        source_len: 15,
        root_mutability: &mutability,
        receiver: arg(0, 1, 4, false),
        operand: arg(op_local, 7, 10, false),
        effect,
        activation: Span { start: 11, end: 12 },
    };
    let returned = arg(ret_local, if ret_span_ok { 12 } else { 11 }, 14, ret_elem);

    let res = check_then_return(&input, returned);
    if ret_elem || ret_local >= 3 || !ret_span_ok {
        assert!(matches!(res, Err(Failure::Invalid(_))));
    } else if check(&input).is_err() {
        assert!(matches!(res, Err(Failure::Reject { .. })));
    } else if matches!(effect, Effect::Move) && op_local == ret_local {
        assert!(matches!(
            res,
            Err(Failure::Reject {
                local,
                span,
                conflict: None,
                ..
            }) if local == ret_local && span == returned.span
        ));
    } else {
        assert!(res.is_ok());
    }
}

#[kani::proof]
fn receiver_valid_span_step_monotonicity_and_rollback_on_error() {
    let prev: usize = kani::any();
    let start: usize = kani::any();
    let end: usize = kani::any();
    let source_len: usize = kani::any();

    let mut cursor = prev;
    let res = super::valid_span_step(Span { start, end }, &mut cursor, source_len);
    let expected_ok = start >= prev && start < end && end <= source_len;

    assert_eq!(res.is_ok(), expected_ok);
    if expected_ok {
        assert_eq!(cursor, end);
        assert!(cursor > prev);
    } else {
        assert!(matches!(res, Err(Failure::Invalid(_))));
        assert_eq!(cursor, prev);
    }
}

#[kani::proof]
fn receiver_check_span_order_precedes_immutability_and_exact_reject_codes() {
    let source_len: usize = kani::any();
    let rec_start: usize = kani::any();
    let rec_end: usize = kani::any();
    let op_start: usize = kani::any();
    let op_end: usize = kani::any();
    let act_start: usize = kani::any();
    let act_end: usize = kani::any();

    let mutable: bool = kani::any();
    let same_local: bool = kani::any();
    let effect_tag: u8 = kani::any();
    kani::assume(effect_tag < 3);

    let effect = match effect_tag {
        0 => Effect::Move,
        1 => Effect::Shared(SharedEnd::CallReturn),
        _ => Effect::Shared(SharedEnd::InnerReturn(Span {
            start: op_end,
            end: act_start,
        })),
    };

    let mutability = [mutable, true];
    let op_local = if same_local { 0 } else { 1 };
    let input = Input {
        source_len,
        root_mutability: &mutability,
        receiver: arg(0, rec_start, rec_end, false),
        operand: arg(op_local, op_start, op_end, false),
        effect,
        activation: Span {
            start: act_start,
            end: act_end,
        },
    };

    let rec_ok = rec_start < rec_end && rec_end <= source_len;
    let op_ok = op_start >= rec_end && op_start < op_end && op_end <= source_len;
    let inner_ok = match effect {
        Effect::Shared(SharedEnd::InnerReturn(s)) => {
            s.start >= op_end && s.start < s.end && s.end <= source_len
        }
        _ => true,
    };
    let prev_before_act = match effect {
        Effect::Shared(SharedEnd::InnerReturn(s)) => s.end,
        _ => op_end,
    };
    let act_ok = act_start >= prev_before_act && act_start < act_end && act_end <= source_len;
    let spans_ok = rec_ok && op_ok && inner_ok && act_ok;

    let res = check(&input);
    if !spans_ok {
        assert!(matches!(res, Err(Failure::Invalid(_))));
    } else if !mutable {
        assert!(matches!(res, Err(Failure::Unsupported(_))));
    } else if !same_local {
        assert!(res.is_ok());
    } else {
        match effect {
            Effect::Move => {
                assert!(matches!(
                    res,
                    Err(Failure::Reject { code, .. }) if code.len() == b"LOAN_CONFLICT".len()
                ));
            }
            Effect::Shared(SharedEnd::CallReturn) => {
                assert!(matches!(
                    res,
                    Err(Failure::Reject { code, .. }) if code.len() == b"LOAN_ACTIVATION_CONFLICT".len()
                ));
            }
            Effect::Shared(SharedEnd::InnerReturn(_)) => {
                assert!(res.is_ok());
            }
        }
    }
}

/// 当 `InnerReturn` 在激活前释放共享借用时，即使操作数与 receiver 同根，
/// 后续 `check_then_return` 返回 receiver 或任意有效局部均必成功。
#[kani::proof]
fn receiver_check_then_return_inner_return_allows_returning_any_local() {
    let mutability = [true, kani::any::<bool>()];
    let ret_local: usize = usize::from(kani::any::<bool>());
    let input = Input {
        source_len: 15,
        root_mutability: &mutability,
        receiver: arg(0, 1, 4, false),
        operand: arg(0, 5, 8, false),
        effect: Effect::Shared(SharedEnd::InnerReturn(Span { start: 8, end: 9 })),
        activation: Span { start: 10, end: 11 },
    };
    let returned = arg(ret_local, 12, 14, false);
    assert!(check_then_return(&input, returned).is_ok());
}

/// 可变 receiver 与不同局部操作数在合法有序区间下，无论 `Effect` 为 `Move`、`CallReturn` 或 `InnerReturn` 均必通过。
#[kani::proof]
fn receiver_check_distinct_mutable_receiver_and_operand_always_ok() {
    let mutability = [true, kani::any::<bool>()];
    let effect = any_effect(Span { start: 8, end: 9 });
    let input = Input {
        source_len: 12,
        root_mutability: &mutability,
        receiver: arg(0, 1, 4, false),
        operand: arg(1, 5, 8, false),
        effect,
        activation: Span { start: 10, end: 11 },
    };
    assert!(check(&input).is_ok());
}

/// 即使全部根均不可变，越界局部索引或元素投影仍优先返回 `Failure::Invalid` 而非 `Unsupported` 或 `Reject`。
#[kani::proof]
fn receiver_check_out_of_bounds_local_or_element_always_invalid_even_when_immutable() {
    let mutability = [false, false];
    let rec_local: usize = (kani::any::<u8>() % 3) as usize;
    let op_local: usize = (kani::any::<u8>() % 3) as usize;
    let rec_elem: bool = kani::any();
    let op_elem: bool = kani::any();
    kani::assume(rec_local >= 2 || op_local >= 2 || rec_elem || op_elem);

    let input = Input {
        source_len: 12,
        root_mutability: &mutability,
        receiver: arg(rec_local, 1, 4, rec_elem),
        operand: arg(op_local, 5, 8, op_elem),
        effect: any_effect(Span { start: 8, end: 9 }),
        activation: Span { start: 10, end: 11 },
    };
    assert!(matches!(check(&input), Err(Failure::Invalid(_))));
}

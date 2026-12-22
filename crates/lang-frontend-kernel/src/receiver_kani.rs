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
    let returned = arg(
        ret_local,
        if ret_span_ok { 12 } else { 11 },
        14,
        ret_elem,
    );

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

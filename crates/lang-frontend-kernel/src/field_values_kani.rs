//! Kani bounded verification harnesses for `field_values` partial-move rejection,
//! Copyable field idempotence, and first-transfer origin preservation (ADR-0050 Phase A).
use super::{FieldValueConflict, step_field_value_use};
use crate::input::{Span, TypeClass};

fn any_resolved_type_class() -> TypeClass {
    match kani::any::<u8>() % 3 {
        0 => TypeClass::Copyable,
        1 => TypeClass::PureMoveOnly,
        _ => TypeClass::LexicalResource,
    }
}

fn any_use_kind(field_span: Span) -> Option<(TypeClass, Span)> {
    if kani::any::<bool>() {
        None
    } else {
        Some((any_resolved_type_class(), field_span))
    }
}

#[kani::proof]
fn field_values_l0132_recovery_and_copyable_field_idempotence() {
    let f1_span = Span { start: 2, end: 4 };
    let f2_span = Span { start: 5, end: 7 };
    let f3_span = Span { start: 8, end: 10 };

    let u1_span = Span { start: 20, end: 22 };
    let u2_span = Span { start: 30, end: 32 };
    let u3_span = Span { start: 40, end: 42 };

    let u1 = any_use_kind(f1_span);
    let u2 = any_use_kind(f2_span);
    let u3 = any_use_kind(f3_span);

    let mut transferred = None;

    let r1 = step_field_value_use(u1, u1_span, &mut transferred);
    match u1 {
        None => {
            assert!(r1.is_none());
            assert!(transferred == Some(u1_span));
        }
        Some((TypeClass::Copyable, _)) => {
            assert!(r1.is_none());
            assert!(transferred.is_none());
        }
        Some((_, f_span)) => {
            // 非法部分移出返回 L0132，且不消费根。
            assert!(r1 == Some(FieldValueConflict::PartialMove(f_span)));
            assert!(transferred.is_none());
        }
    }

    let before_u2 = transferred;
    let r2 = step_field_value_use(u2, u2_span, &mut transferred);
    if let Some(origin) = before_u2 {
        assert!(r2 == Some(FieldValueConflict::AlreadyTransferred(origin)));
        assert!(transferred == Some(origin));
    } else {
        match u2 {
            None => {
                assert!(r2.is_none());
                assert!(transferred == Some(u2_span));
            }
            Some((TypeClass::Copyable, _)) => {
                assert!(r2.is_none());
                assert!(transferred.is_none());
            }
            Some((_, f_span)) => {
                assert!(r2 == Some(FieldValueConflict::PartialMove(f_span)));
                assert!(transferred.is_none());
            }
        }
    }

    let before_u3 = transferred;
    let r3 = step_field_value_use(u3, u3_span, &mut transferred);
    if let Some(origin) = before_u3 {
        assert!(r3 == Some(FieldValueConflict::AlreadyTransferred(origin)));
        assert!(transferred == Some(origin));
    } else {
        match u3 {
            None => {
                assert!(r3.is_none());
                assert!(transferred == Some(u3_span));
            }
            Some((TypeClass::Copyable, _)) => {
                assert!(r3.is_none());
                assert!(transferred.is_none());
            }
            Some((_, f_span)) => {
                assert!(r3 == Some(FieldValueConflict::PartialMove(f_span)));
                assert!(transferred.is_none());
            }
        }
    }
}

#[kani::proof]
fn field_values_outcome_conservation_over_three_uses() {
    let uses = [
        (
            any_use_kind(Span { start: 1, end: 2 }),
            Span { start: 10, end: 12 },
        ),
        (
            any_use_kind(Span { start: 3, end: 4 }),
            Span { start: 20, end: 22 },
        ),
        (
            any_use_kind(Span { start: 5, end: 6 }),
            Span { start: 30, end: 32 },
        ),
    ];

    let mut transferred = None;
    let mut rejected_count: usize = 0;
    let mut whole_moves: usize = 0;

    let mut i = 0;
    while i < 3 {
        let (kind, span) = uses[i];
        if kind.is_none() {
            whole_moves += 1;
        }
        if step_field_value_use(kind, span, &mut transferred).is_some() {
            rejected_count += 1;
        }
        i += 1;
    }

    if rejected_count == 0 {
        // 无拒绝时，整值交付至多一次，且 transferred 状态与整值交付严格等价。
        assert!(whole_moves <= 1);
        assert!(transferred.is_some() == (whole_moves == 1));
    }
    if whole_moves >= 2 {
        // 同一 MoveOnly 根在直线流中不可能被无错整值交付两次。
        assert!(rejected_count >= 1);
    }
}

#[kani::proof]
fn field_values_first_transfer_origin_is_sticky_across_all_subsequent_uses() {
    let origin = Span { start: 1, end: 3 };
    let next_span = Span { start: 10, end: 12 };
    let field_span = Span { start: 4, end: 6 };
    let use_kind = any_use_kind(field_span);

    let mut transferred = Some(origin);
    let res = step_field_value_use(use_kind, next_span, &mut transferred);
    assert_eq!(res, Some(FieldValueConflict::AlreadyTransferred(origin)));
    assert_eq!(transferred, Some(origin));
}

/// 连续非 Copyable 字段部分移出拒绝（L0132）绝不消费根，后续整值移出仍可成功并锁定转移源区间。
#[kani::proof]
fn field_values_partial_moves_preserve_root_for_subsequent_whole_move() {
    let c0 = if kani::any() {
        TypeClass::PureMoveOnly
    } else {
        TypeClass::LexicalResource
    };
    let c1 = if kani::any() {
        TypeClass::PureMoveOnly
    } else {
        TypeClass::LexicalResource
    };
    let f0 = Span { start: 1, end: 2 };
    let f1 = Span { start: 3, end: 4 };
    let u0 = Span { start: 10, end: 12 };
    let u1 = Span { start: 20, end: 22 };
    let whole = Span { start: 30, end: 32 };

    let mut transferred = None;
    assert_eq!(
        step_field_value_use(Some((c0, f0)), u0, &mut transferred),
        Some(FieldValueConflict::PartialMove(f0))
    );
    assert!(transferred.is_none());
    assert_eq!(
        step_field_value_use(Some((c1, f1)), u1, &mut transferred),
        Some(FieldValueConflict::PartialMove(f1))
    );
    assert!(transferred.is_none());
    assert_eq!(step_field_value_use(None, whole, &mut transferred), None);
    assert_eq!(transferred, Some(whole));
}

/// 连续四次 `Copyable` 字段读取绝不拒绝也不消费根，随后整值交付仍可成功并锁定转移源区间。
#[kani::proof]
#[kani::unwind(6)]
fn field_values_copyable_reads_arbitrary_count_never_consume_or_reject() {
    let mut transferred = None;
    let spans = [
        (Span { start: 1, end: 2 }, Span { start: 10, end: 12 }),
        (Span { start: 3, end: 4 }, Span { start: 14, end: 16 }),
        (Span { start: 5, end: 6 }, Span { start: 18, end: 20 }),
        (Span { start: 7, end: 8 }, Span { start: 22, end: 24 }),
    ];
    for (f_span, u_span) in spans {
        assert_eq!(
            step_field_value_use(
                Some((TypeClass::Copyable, f_span)),
                u_span,
                &mut transferred
            ),
            None
        );
        assert!(transferred.is_none());
    }
    let whole = Span { start: 30, end: 32 };
    assert_eq!(step_field_value_use(None, whole, &mut transferred), None);
    assert_eq!(transferred, Some(whole));
}

/// 任意非 `Copyable` 字段使用在未转移根上必返回 `PartialMove(field_span)` 且保持 `transferred == None`。
#[kani::proof]
fn field_values_non_copyable_field_never_sets_transferred_and_preserves_exact_field_span() {
    let class = if kani::any() {
        TypeClass::PureMoveOnly
    } else {
        TypeClass::LexicalResource
    };
    let field_span = Span {
        start: kani::any(),
        end: kani::any(),
    };
    let use_span = Span {
        start: kani::any(),
        end: kani::any(),
    };
    let mut transferred = None;
    let res = step_field_value_use(Some((class, field_span)), use_span, &mut transferred);
    assert_eq!(res, Some(FieldValueConflict::PartialMove(field_span)));
    assert!(transferred.is_none());
}

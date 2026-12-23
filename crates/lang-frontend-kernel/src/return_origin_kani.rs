//! Kani bounded verification harnesses for `return_origin` parameter checking
//! and `return_origin::caller` borrow-conflict / prior-move state transitions (ADR-0050 Phase A).
use super::caller::{CallerConflict, step_caller_consume};
use super::check_parameter;
use crate::Failure;
use crate::input::{Argument, Span};

const fn arg(local: usize, start: usize, end: usize) -> Argument {
    Argument {
        local,
        span: Span { start, end },
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

#[kani::proof]
fn return_origin_check_parameter_exactness() {
    let source: usize = kani::any();
    let actual: usize = kani::any();
    let declared = Span {
        start: kani::any(),
        end: kani::any(),
    };
    let span = Span {
        start: kani::any(),
        end: kani::any(),
    };

    let res = check_parameter((source, declared), (actual, span));
    if source == actual {
        assert!(res.is_ok());
    } else {
        assert!(matches!(
            res,
            Err(Failure::Reject {
                local,
                span: at,
                conflict: Some(decl),
                ..
            }) if local == actual && at == span && decl == declared
        ));
    }
}

#[kani::proof]
fn return_origin_caller_consume_l0135_recovery_and_l0131_soundness() {
    let source_local: usize = kani::any();
    kani::assume(source_local < 2);
    let source = arg(source_local, 10, 12);

    let c1_local: usize = kani::any();
    kani::assume(c1_local < 2);
    let c2_local: usize = kani::any();
    kani::assume(c2_local < 2);

    let live1: bool = kani::any();
    let live2: bool = if live1 { kani::any() } else { false };

    let c1 = arg(c1_local, 20, 22);
    let c2 = arg(c2_local, 30, 32);
    let mut moved: [Option<Span>; 2] = [None, None];

    let r1 = step_caller_consume(live1, source, c1, &mut moved);
    if live1 && c1_local == source_local {
        assert!(r1 == Some(CallerConflict::BorrowedSource(source.span)));
        // L0135 拒绝不能污染 moved 槽位：借用结束后该来源仍可成功移交。
        assert!(moved[source_local].is_none());
    } else {
        assert!(r1.is_none());
        assert!(moved[c1_local] == Some(c1.span));
    }

    let r2 = step_caller_consume(live2, source, c2, &mut moved);
    if live2 && c2_local == source_local {
        assert!(r2 == Some(CallerConflict::BorrowedSource(source.span)));
    } else if r1.is_none() && c2_local == c1_local {
        assert!(r2 == Some(CallerConflict::PriorMove(c1.span)));
    } else {
        assert!(r2.is_none());
        assert!(moved[c2_local] == Some(c2.span));
    }
}

#[kani::proof]
fn return_origin_check_unit_parameter_exactness() {
    let unit = if kani::any() {
        super::OriginUnit::Leaf
    } else {
        super::OriginUnit::Wrapper
    };
    let from: usize = kani::any();
    kani::assume(from < 2);
    let actual: usize = kani::any();
    kani::assume(actual < 2);

    let s0 = Span {
        start: kani::any(),
        end: kani::any(),
    };
    let s1 = Span {
        start: kani::any(),
        end: kani::any(),
    };
    let ret_span = Span {
        start: kani::any(),
        end: kani::any(),
    };

    let sig = super::Signature {
        parameters: [
            super::Formal {
                ty: 0,
                mode: crate::input::Mode::Shared,
                span: s0,
            },
            super::Formal {
                ty: 0,
                mode: crate::input::Mode::Shared,
                span: s1,
            },
        ],
        from,
        result: 1,
    };

    let res = super::check_unit_parameter(unit, &sig, actual, ret_span);
    if actual == from {
        assert!(res.is_ok());
    } else {
        let expected_decl = if from == 0 { s0 } else { s1 };
        assert!(matches!(
            res,
            Err(super::UnitFailure::Mismatch {
                unit: u,
                local,
                span,
                declared,
            }) if u == unit && local == actual && span == ret_span && declared == expected_decl
        ));
    }
}

#[kani::proof]
fn return_origin_reject_and_two_exit_mismatch_order_independence() {
    let local: usize = kani::any();
    let span = Span {
        start: kani::any(),
        end: kani::any(),
    };
    let declared = Span {
        start: kani::any(),
        end: kani::any(),
    };
    assert!(matches!(
        super::reject(local, span, declared),
        Failure::Reject {
            code,
            local: l,
            span: s,
            conflict: Some(c),
        } if code.len() == b"L0162".len() && code.as_bytes()[0] == b'L' && l == local && s == span && c == declared
    ));

    // 双出口检查：无论出口在切片中的排列顺序如何，按 (span, actual) 选出的最早 Mismatch 必须一致。
    let wrapper_from: usize = kani::any();
    kani::assume(wrapper_from < 2);
    let a0: usize = kani::any();
    kani::assume(a0 < 2);
    let a1: usize = kani::any();
    kani::assume(a1 < 2);
    let s0 = Span {
        start: kani::any(),
        end: kani::any(),
    };
    let s1 = Span {
        start: kani::any(),
        end: kani::any(),
    };
    let sig = super::Signature {
        parameters: [
            super::Formal {
                ty: 0,
                mode: crate::input::Mode::Shared,
                span: Span { start: 1, end: 2 },
            },
            super::Formal {
                ty: 0,
                mode: crate::input::Mode::Shared,
                span: Span { start: 3, end: 4 },
            },
        ],
        from: wrapper_from,
        result: 1,
    };

    let eval = |actual: usize, sp: Span| match super::check_unit_parameter(
        super::OriginUnit::Wrapper,
        &sig,
        actual,
        sp,
    ) {
        Err(super::UnitFailure::Mismatch {
            unit,
            local,
            span,
            declared,
        }) => Some(((sp, actual), (unit, local, span, declared))),
        _ => None,
    };

    let pick = |first: (usize, Span), second: (usize, Span)| match (
        eval(first.0, first.1),
        eval(second.0, second.1),
    ) {
        (None, None) => None,
        (Some((_, f)), None) | (None, Some((_, f))) => Some(f),
        (Some((k0, f0)), Some((k1, f1))) => Some(if k0 <= k1 { f0 } else { f1 }),
    };

    let forward = pick((a0, s0), (a1, s1));
    let reversed = pick((a1, s1), (a0, s0));
    assert_eq!(forward, reversed);
    assert_eq!(forward.is_none(), a0 == wrapper_from && a1 == wrapper_from);
}

/// 消费与 `source` 不同的局部时不受 `live` 借用阻塞且绝不修改 `moved[source]`，
/// 借用结束后消费 `source` 必成功并精确记录其消费区间。
#[kani::proof]
fn return_origin_caller_consume_distinct_local_never_blocks_or_pollutes_source() {
    let live: bool = kani::any();
    let source = arg(0, 10, 12);
    let other = arg(1, 20, 22);
    let consume_src = arg(0, 30, 32);
    let mut moved: [Option<Span>; 2] = [None, None];

    assert_eq!(step_caller_consume(live, source, other, &mut moved), None);
    assert_eq!(moved[0], None);
    assert_eq!(moved[1], Some(other.span));

    assert_eq!(
        step_caller_consume(false, source, consume_src, &mut moved),
        None
    );
    assert_eq!(moved[0], Some(consume_src.span));
}

/// 无活跃借用时对同一局部连续消费两次，首次必成功，二次必报 `PriorMove(first.span)` 且保留首次消费区间。
#[kani::proof]
fn return_origin_caller_consume_twice_same_local_always_reports_first_move() {
    let target: usize = usize::from(kani::any::<bool>());
    let source = arg(0, 10, 12);
    let first = arg(target, 20, 22);
    let second = arg(target, 30, 32);
    let mut moved: [Option<Span>; 2] = [None, None];

    assert_eq!(step_caller_consume(false, source, first, &mut moved), None);
    assert_eq!(moved[target], Some(first.span));

    assert_eq!(
        step_caller_consume(false, source, second, &mut moved),
        Some(CallerConflict::PriorMove(first.span))
    );
    assert_eq!(moved[target], Some(first.span));
}

/// 当来源借用仍活跃（`live == true`）时，尝试消费来源局部必报 `BorrowedSource(source.span)` 且绝不修改 `moved[source]`。
#[kani::proof]
fn return_origin_caller_consume_live_source_always_rejects_and_never_marks_moved() {
    let source_local = usize::from(kani::any::<bool>());
    let source = arg(source_local, 10, 12);
    let attempt = arg(source_local, 20, 22);
    let prior = kani::any::<bool>().then_some(Span { start: 5, end: 7 });
    let mut moved: [Option<Span>; 2] = [None, None];
    moved[source_local] = prior;

    let res = step_caller_consume(true, source, attempt, &mut moved);
    assert_eq!(res, Some(CallerConflict::BorrowedSource(source.span)));
    assert_eq!(moved[source_local], prior);
}

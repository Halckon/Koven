use super::{CallerConflict, contains, step_caller_consume};
use crate::input::{Argument, Span};

fn make_arg(local: usize, start: usize, end: usize) -> Argument {
    Argument {
        local,
        span: Span { start, end },
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

/// 证明 `step_caller_consume` 的精确优先级与槽位不变式：
/// 1. 借用存活且消费源局部时，始终优先报 `BorrowedSource`（L0135），即使该槽已有历史移动记录；
/// 2. 任一拒绝分支都不修改 `moved` 数组（失败不污染后续事件检查）；
/// 3. 仅当不与存活借用冲突且目标槽未移动时返回 `None`，并只将 `Some(arg.span)` 写入目标槽，其余槽不变。
#[kani::proof]
fn caller_step_consume_priority_and_slot_preservation() {
    let live: bool = kani::any();
    let source_local: usize = usize::from(kani::any::<bool>());
    let arg_local: usize = usize::from(kani::any::<bool>());

    let src_span = Span { start: 1, end: 2 };
    let arg_span = Span { start: 5, end: 6 };
    let prior0 = if kani::any::<bool>() {
        Some(Span { start: 3, end: 4 })
    } else {
        None
    };
    let prior1 = if kani::any::<bool>() {
        Some(Span { start: 4, end: 5 })
    } else {
        None
    };

    let source = make_arg(source_local, src_span.start, src_span.end);
    let argument = make_arg(arg_local, arg_span.start, arg_span.end);
    let initial = [prior0, prior1];
    let mut moved = initial;

    let result = step_caller_consume(live, source, argument, &mut moved);
    let other = 1 - arg_local;

    // 另一槽位在所有路径下均不被修改。
    assert_eq!(moved[other], initial[other]);

    if live && arg_local == source_local {
        assert_eq!(result, Some(CallerConflict::BorrowedSource(src_span)));
        assert_eq!(moved, initial);
    } else if let Some(prior) = initial[arg_local] {
        assert_eq!(result, Some(CallerConflict::PriorMove(prior)));
        assert_eq!(moved, initial);
    } else {
        assert_eq!(result, None);
        assert_eq!(moved[arg_local], Some(arg_span));
    }
}

/// 证明两步消费序列配合 `End`（结束借用）的精确生命周期语义：
/// - `End` 之前消费 `source` 必报 `BorrowedSource` 且不标为已移动，因此 `End` 之后消费 `source` 仍可成功；
/// - 非 `source` 局部在 `End` 之前消费成功后，`End` 之后再次消费必报 `PriorMove`（绝不误报 `BorrowedSource`）。
#[kani::proof]
fn caller_two_consume_sequence_end_releases_source_and_preserves_prior_move() {
    let source_local: usize = usize::from(kani::any::<bool>());
    let first_local: usize = usize::from(kani::any::<bool>());
    let second_local: usize = usize::from(kani::any::<bool>());
    let end_between: bool = kani::any();

    let source = make_arg(source_local, 1, 2);
    let first = make_arg(first_local, 3, 4);
    let second = make_arg(second_local, 5, 6);
    let mut moved: [Option<Span>; 2] = [None, None];

    let r1 = step_caller_consume(true, source, first, &mut moved);
    if first_local == source_local {
        assert_eq!(r1, Some(CallerConflict::BorrowedSource(source.span)));
        assert_eq!(moved[source_local], None);
    } else {
        assert_eq!(r1, None);
        assert_eq!(moved[first_local], Some(first.span));
    }

    let live_after = !end_between;
    let r2 = step_caller_consume(live_after, source, second, &mut moved);

    if live_after && second_local == source_local {
        assert_eq!(r2, Some(CallerConflict::BorrowedSource(source.span)));
    } else if first_local != source_local && second_local == first_local {
        assert_eq!(r2, Some(CallerConflict::PriorMove(first.span)));
    } else {
        assert_eq!(r2, None);
        assert_eq!(moved[second_local], Some(second.span));
    }
}

/// 证明 `contains` 的非空自反性与传递性。
#[kani::proof]
fn caller_contains_reflexive_nonempty_and_transitive() {
    let a = Span {
        start: kani::any::<u8>() as usize,
        end: kani::any::<u8>() as usize,
    };
    let b = Span {
        start: kani::any::<u8>() as usize,
        end: kani::any::<u8>() as usize,
    };
    let c = Span {
        start: kani::any::<u8>() as usize,
        end: kani::any::<u8>() as usize,
    };

    // 自反当且仅当区间非空。
    assert_eq!(contains(a, a), a.start < a.end);

    // 包含关系隐含内区间非空且外区间非空。
    if contains(a, b) {
        assert!(b.start < b.end);
        assert!(a.start < a.end);
    }

    // 传递性：a 包含 b 且 b 包含 c => a 包含 c。
    if contains(a, b) && contains(b, c) {
        assert!(contains(a, c));
    }
}

/// 外区间或内区间为空/倒置（`start >= end`）时，`contains` 恒返回 `false`。
#[kani::proof]
fn caller_contains_empty_outer_or_inner_always_false() {
    let outer = Span {
        start: kani::any::<u8>() as usize,
        end: kani::any::<u8>() as usize,
    };
    let inner = Span {
        start: kani::any::<u8>() as usize,
        end: kani::any::<u8>() as usize,
    };
    kani::assume(outer.start >= outer.end || inner.start >= inner.end);
    assert!(!contains(outer, inner));
}

/// `contains` 满足反对称性：`contains(a, b) && contains(b, a)` 必蕴含 `a == b`。
#[kani::proof]
fn caller_contains_antisymmetric() {
    let a = Span {
        start: kani::any::<u8>() as usize,
        end: kani::any::<u8>() as usize,
    };
    let b = Span {
        start: kani::any::<u8>() as usize,
        end: kani::any::<u8>() as usize,
    };
    if contains(a, b) && contains(b, a) {
        assert_eq!(a, b);
    }
}

/// 借用存活期间，消费与借用源不同的未移动局部不会触发冲突，且仅标记该参数槽位。
#[kani::proof]
fn caller_step_consume_live_borrow_other_local_never_blocks() {
    let source_local: usize = usize::from(kani::any::<bool>());
    let arg_local = 1 - source_local;
    let source = make_arg(source_local, 1, 2);
    let arg = make_arg(arg_local, 5, 6);
    let mut moved: [Option<Span>; 2] = [None, None];

    let res = step_caller_consume(true, source, arg, &mut moved);
    assert_eq!(res, None);
    assert_eq!(moved[source_local], None);
    assert_eq!(moved[arg_local], Some(arg.span));
}

/// `contains` 对外区间扩张保持单调：`outer ⊆ outer2` 且 `contains(outer, inner)` 必蕴含 `contains(outer2, inner)`。
#[kani::proof]
fn caller_contains_monotonic_under_outer_expansion() {
    let outer = Span {
        start: kani::any::<u8>() as usize,
        end: kani::any::<u8>() as usize,
    };
    let outer2 = Span {
        start: kani::any::<u8>() as usize,
        end: kani::any::<u8>() as usize,
    };
    let inner = Span {
        start: kani::any::<u8>() as usize,
        end: kani::any::<u8>() as usize,
    };
    kani::assume(outer2.start <= outer.start && outer.end <= outer2.end);
    if contains(outer, inner) {
        assert!(contains(outer2, inner));
    }
}

/// 借用已结束（`live == false`）但目标槽位已有移动记录时，`step_caller_consume`
/// 必报 `PriorMove(prior)` 且不修改 `moved` 数组。
#[kani::proof]
fn caller_step_consume_prior_move_blocks_even_when_borrow_ended() {
    let source_local: usize = usize::from(kani::any::<bool>());
    let arg_local: usize = usize::from(kani::any::<bool>());
    let prior = Span { start: 3, end: 4 };
    let source = make_arg(source_local, 1, 2);
    let arg = make_arg(arg_local, 5, 6);
    let mut moved: [Option<Span>; 2] = [None, None];
    moved[arg_local] = Some(prior);
    let snapshot = moved;

    let res = step_caller_consume(false, source, arg, &mut moved);
    assert_eq!(res, Some(CallerConflict::PriorMove(prior)));
    assert_eq!(moved, snapshot);
}

/// `contains` 对非空内区间收缩保持单调：`inner2 ⊆ inner` 且 `contains(outer, inner)`
/// 必蕴含 `contains(outer, inner2)`。
#[kani::proof]
fn caller_contains_monotonic_under_inner_shrinking() {
    let outer = Span {
        start: kani::any::<u8>() as usize,
        end: kani::any::<u8>() as usize,
    };
    let inner = Span {
        start: kani::any::<u8>() as usize,
        end: kani::any::<u8>() as usize,
    };
    let inner2 = Span {
        start: kani::any::<u8>() as usize,
        end: kani::any::<u8>() as usize,
    };
    kani::assume(
        inner.start <= inner2.start && inner2.end <= inner.end && inner2.start < inner2.end,
    );
    if contains(outer, inner) {
        assert!(contains(outer, inner2));
    }
}

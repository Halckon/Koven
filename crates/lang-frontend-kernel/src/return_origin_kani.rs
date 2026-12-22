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

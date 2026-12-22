use super::{Hold, check_sequence, holder};
use crate::input::{Argument, BorrowKind, Field, FieldAccess, FieldPlace, Op, Span};
use crate::ownership::FlowState;
use crate::ownership::slots::Availability;
use std::rc::Rc;

fn any_availability() -> Availability {
    match kani::any::<u8>() % 3 {
        0 => Availability::Empty,
        1 => Availability::Present,
        _ => Availability::Maybe,
    }
}

fn any_borrow_kind() -> BorrowKind {
    match kani::any::<u8>() % 4 {
        0 => BorrowKind::Shared,
        1 => BorrowKind::Exclusive,
        2 => BorrowKind::Reserved,
        _ => BorrowKind::IterationSource,
    }
}

#[kani::proof]
fn borrows_check_sequence_exact_transitions() {
    let avail = any_availability();
    let held = [avail];

    let dummy_arg = Argument {
        local: 0,
        span: Span { start: 0, end: 1 },
        field: None,
        element: None,
        receiver: false,
        name: None,
    };

    let open = Op::BorrowOpen {
        borrow: 0,
        source: dummy_arg,
        tail: Box::new([]),
        kind: any_borrow_kind(),
    };
    assert_eq!(
        check_sequence(&open, &held).is_ok(),
        avail == Availability::Empty
    );
    assert_eq!(
        check_sequence(&Op::BorrowUse(0), &held).is_ok(),
        avail == Availability::Present
    );
    assert_eq!(
        check_sequence(&Op::BorrowClose(0), &held).is_ok(),
        avail == Availability::Present
    );
    assert!(check_sequence(&Op::Init(0), &held).is_ok());
}

#[kani::proof]
#[kani::unwind(3)]
fn borrows_holder_single_loan_exact_match_and_priority() {
    let loan_local: usize = usize::from(kani::any::<bool>());
    let query_local: usize = usize::from(kani::any::<bool>());
    let loan_kind = any_borrow_kind();
    let loan_held = any_availability();
    let only_exclusive: bool = kani::any();

    let loan_field = kani::any::<bool>().then_some(Span { start: 1, end: 2 });
    let query_field = kani::any::<bool>().then_some(Span {
        start: if kani::any::<bool>() { 1 } else { 3 },
        end: 4,
    });
    let open = Span { start: 5, end: 9 };

    let state = FlowState {
        values: Rc::new(Vec::new()),
        storage: Rc::new(Vec::new()),
        roots: Rc::from([Hold {
            local: loan_local,
            field: loan_field,
            tail: Box::new([]),
            open,
            kind: loan_kind,
        }]),
        held: Rc::new(vec![loan_held]),
    };

    let field_match = query_field.is_none() || loan_field.is_none() || loan_field == query_field;
    let should_hit = loan_local == query_local
        && (loan_kind == BorrowKind::Exclusive || !only_exclusive)
        && loan_held != Availability::Empty
        && field_match;

    let (first, priority) = holder(&state, query_local, query_field, &[], only_exclusive);
    if should_hit {
        assert_eq!(first, Some(open));
        assert_eq!(
            priority,
            matches!(
                loan_kind,
                BorrowKind::Reserved | BorrowKind::IterationSource
            )
        );
    } else {
        assert_eq!(first, None);
        assert!(!priority);
    }
}

#[kani::proof]
#[kani::unwind(3)]
fn borrows_holder_disjoint_tail_separates() {
    let loan_kind = any_borrow_kind();
    let only_exclusive: bool = kani::any();
    let field = Span { start: 1, end: 2 };
    let state = FlowState {
        values: Rc::new(Vec::new()),
        storage: Rc::new(Vec::new()),
        roots: Rc::from([Hold {
            local: 0,
            field: Some(field),
            tail: Box::new([Span { start: 10, end: 11 }]),
            open: Span { start: 5, end: 9 },
            kind: loan_kind,
        }]),
        held: Rc::new(vec![Availability::Present]),
    };
    let disjoint_tail = [FieldPlace {
        field: Field {
            owner: 0,
            span: Span { start: 20, end: 21 },
            ty: 0,
        },
        access: FieldAccess::Inline,
    }];
    let (first, priority) = holder(&state, 0, Some(field), &disjoint_tail, only_exclusive);
    assert_eq!(first, None);
    assert!(!priority);
}

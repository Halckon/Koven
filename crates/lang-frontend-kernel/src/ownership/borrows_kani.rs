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
    let rebind = Op::BorrowRebind {
        borrow: 0,
        source: dummy_arg,
    };
    assert_eq!(
        check_sequence(&rebind, &held).is_ok(),
        avail == Availability::Present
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

#[kani::proof]
fn borrows_transfer_open_close_precedence_and_slot_update() {
    use super::transfer;
    use crate::input::{Input, Local, Root, TypeClass};
    use crate::ownership::FlowEvent;

    let kind = any_borrow_kind();
    let root_kind = match kani::any::<u8>() % 4 {
        0 => Root::Owned,
        1 => Root::Exclusive,
        2 => Root::Shared,
        _ => Root::Captured,
    };
    let mutable: bool = kani::any();
    let source_avail = any_availability();
    let is_close: bool = kani::any();

    let input = Input {
        source_len: 10,
        types: vec![TypeClass::LexicalResource],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: root_kind,
            mutable,
        }],
        callees: vec![],
        entry: 0,
        blocks: vec![],
    };

    let span = Span { start: 1, end: 4 };
    let source = Argument {
        local: 0,
        span,
        field: None,
        element: None,
        receiver: false,
        name: None,
    };
    let op = if is_close {
        Op::BorrowClose(0)
    } else {
        Op::BorrowOpen {
            borrow: 0,
            source,
            tail: Box::new([]),
            kind,
        }
    };

    let values = Rc::new(vec![source_avail]);
    let mut held = Rc::new(vec![if is_close {
        Availability::Present
    } else {
        Availability::Empty
    }]);
    let mut emitted: Option<&'static str> = None;

    transfer(&input, &op, &values, &[], &mut held, &mut |event| {
        if let FlowEvent::Rejected((_, _, code, _)) = event {
            emitted = Some(code);
        }
    });

    if is_close {
        assert_eq!(held[0], Availability::Empty);
        assert!(emitted.is_none());
    } else {
        assert_eq!(held[0], Availability::Present);
        // 独占开启：不可写先于不可用。
        let write_err = if kind == BorrowKind::Exclusive {
            if !mutable || root_kind == Root::Shared {
                Some("LOAN_IMMUTABLE")
            } else if root_kind == Root::Captured {
                Some("IMMUTABLE_CAPTURE")
            } else {
                None
            }
        } else {
            None
        };
        if let Some(expected) = write_err {
            assert_eq!(emitted.map(str::len), Some(expected.len()));
            assert_eq!(
                emitted.map(|s| s.as_bytes()[0]),
                Some(expected.as_bytes()[0])
            );
        } else if source_avail != Availability::Present {
            assert_eq!(emitted.map(str::len), Some("LOAN_UNAVAILABLE".len()));
            assert_eq!(emitted.map(|s| s.as_bytes()[0]), Some(b'L'));
        } else {
            assert!(emitted.is_none());
        }
    }
}

#[kani::proof]
fn borrows_exclusive_vs_shared_accesses_partition_copyable_moves() {
    use super::{exclusive_accesses, shared_accesses};
    use crate::input::{Input, Local, Root, TypeClass};

    let is_copy: bool = kani::any();
    let is_owned: bool = kani::any();
    let op_kind = kani::any::<u8>() % 4;
    let at = Span { start: 2, end: 5 };

    let input = Input {
        source_len: 10,
        types: vec![if is_copy {
            TypeClass::Copyable
        } else {
            TypeClass::PureMoveOnly
        }],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: if is_owned { Root::Owned } else { Root::Shared },
                mutable: false,
            },
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: false,
            },
        ],
        callees: vec![],
        entry: 0,
        blocks: vec![],
    };

    let op = match op_kind {
        0 => Op::Move(0),
        1 => Op::MoveCapture(0),
        2 => Op::Transfer { from: 0, to: 1 },
        _ => Op::BindOwn { from: 0, to: 1 },
    };

    let excl = exclusive_accesses(&input, &op, at);
    let shar = shared_accesses(&input, &op, at);

    // 任意操作不会同时出现在排他与共享访问中。
    assert!(excl.is_empty() || shar.is_empty());

    if is_copy {
        assert!(excl.is_empty());
        assert_eq!(shar.len(), 1);
        assert_eq!(shar[0], (0, None, at));
    } else if op_kind == 1 && !is_owned {
        // 非 Owned 根上的 MoveCapture 留给 borrowed_move_source 先报 L0138。
        assert!(excl.is_empty());
        assert!(shar.is_empty());
    } else {
        assert_eq!(excl.len(), 1);
        assert_eq!(excl[0], (0, None, at));
        assert!(shar.is_empty());
    }
}

#[kani::proof]
#[kani::unwind(4)]
fn borrows_holder_two_loans_picks_earliest_open_and_combines_priority() {
    let k0 = any_borrow_kind();
    let k1 = any_borrow_kind();
    let h0 = any_availability();
    let h1 = any_availability();
    let only_exclusive: bool = kani::any();
    let s0 = Span {
        start: kani::any::<u8>() as usize,
        end: 10,
    };
    let s1 = Span {
        start: kani::any::<u8>() as usize,
        end: 10,
    };

    let state = FlowState {
        values: Rc::new(Vec::new()),
        storage: Rc::new(Vec::new()),
        roots: Rc::from([
            Hold {
                local: 0,
                field: None,
                tail: Box::new([]),
                open: s0,
                kind: k0,
            },
            Hold {
                local: 0,
                field: None,
                tail: Box::new([]),
                open: s1,
                kind: k1,
            },
        ]),
        held: Rc::new(vec![h0, h1]),
    };

    let m0 = h0 != Availability::Empty && (k0 == BorrowKind::Exclusive || !only_exclusive);
    let m1 = h1 != Availability::Empty && (k1 == BorrowKind::Exclusive || !only_exclusive);
    let p0 = m0 && matches!(k0, BorrowKind::Reserved | BorrowKind::IterationSource);
    let p1 = m1 && matches!(k1, BorrowKind::Reserved | BorrowKind::IterationSource);

    let (first, priority) = holder(&state, 0, None, &[], only_exclusive);
    let expected_first = match (m0, m1) {
        (true, true) => Some(s0.min(s1)),
        (true, false) => Some(s0),
        (false, true) => Some(s1),
        (false, false) => None,
    };
    assert_eq!(first, expected_first);
    assert_eq!(priority, p0 || p1);
}

#[kani::proof]
#[kani::unwind(4)]
fn borrows_holder_prefix_tail_overlaps_deeper_child() {
    let loan_kind = any_borrow_kind();
    let loan_held = any_availability();
    let only_exclusive: bool = kani::any();
    let loan_is_shorter: bool = kani::any();
    let field = Span { start: 1, end: 2 };
    let t1 = Span { start: 10, end: 11 };
    let t2 = Span { start: 20, end: 21 };
    let open = Span { start: 5, end: 9 };

    let state = FlowState {
        values: Rc::new(Vec::new()),
        storage: Rc::new(Vec::new()),
        roots: Rc::from([Hold {
            local: 0,
            field: Some(field),
            tail: if loan_is_shorter {
                Box::new([t1])
            } else {
                Box::new([t1, t2])
            },
            open,
            kind: loan_kind,
        }]),
        held: Rc::new(vec![loan_held]),
    };

    let fp1 = FieldPlace {
        field: Field {
            owner: 0,
            span: t1,
            ty: 0,
        },
        access: FieldAccess::Inline,
    };
    let fp2 = FieldPlace {
        field: Field {
            owner: 0,
            span: t2,
            ty: 0,
        },
        access: FieldAccess::Inline,
    };
    let query_tail: &[FieldPlace] = if loan_is_shorter { &[fp1, fp2] } else { &[fp1] };

    let should_hit =
        loan_held != Availability::Empty && (loan_kind == BorrowKind::Exclusive || !only_exclusive);
    let (first, priority) = holder(&state, 0, Some(field), query_tail, only_exclusive);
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
fn borrows_holder_whole_root_overlaps_any_field_chain() {
    let loan_kind = any_borrow_kind();
    let loan_held = any_availability();
    let only_exclusive: bool = kani::any();
    let open = Span { start: 5, end: 9 };

    let state = FlowState {
        values: Rc::new(Vec::new()),
        storage: Rc::new(Vec::new()),
        roots: Rc::from([Hold {
            local: 0,
            field: None,
            tail: Box::new([]),
            open,
            kind: loan_kind,
        }]),
        held: Rc::new(vec![loan_held]),
    };

    let fp = FieldPlace {
        field: Field {
            owner: 0,
            span: Span { start: 10, end: 11 },
            ty: 0,
        },
        access: FieldAccess::Inline,
    };
    let should_hit =
        loan_held != Availability::Empty && (loan_kind == BorrowKind::Exclusive || !only_exclusive);
    let (first, priority) = holder(
        &state,
        0,
        Some(Span { start: 1, end: 2 }),
        &[fp],
        only_exclusive,
    );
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
fn borrows_check_sequence_non_borrow_ops_always_ok_for_any_held_state() {
    let held = [any_availability()];
    let op = match kani::any::<u8>() % 6 {
        0 => Op::Init(0),
        1 => Op::Move(0),
        2 => Op::MoveCapture(0),
        3 => Op::StorageLive(0),
        4 => Op::StorageDead(0),
        _ => Op::ReplaceFresh(0),
    };
    assert!(check_sequence(&op, &held).is_ok());
}

#[kani::proof]
#[kani::unwind(3)]
fn borrows_rebind_keeps_the_hold_and_requires_the_same_available_root() {
    use super::transfer;
    use crate::input::Input;
    use crate::ownership::FlowEvent;

    let input = Input {
        source_len: 10,
        types: vec![],
        locals: vec![],
        callees: vec![],
        entry: 0,
        blocks: vec![],
    };
    let from = usize::from(kani::any::<bool>());
    let root = usize::from(kani::any::<bool>());
    let avail = any_availability();
    let open = Span { start: 1, end: 2 };
    let roots = [Hold {
        local: root,
        field: None,
        tail: Box::new([]),
        open,
        kind: BorrowKind::Shared,
    }];
    let op = Op::BorrowRebind {
        borrow: 0,
        source: Argument {
            local: from,
            span: Span { start: 4, end: 5 },
            field: None,
            element: None,
            receiver: false,
            name: None,
        },
    };
    let values = Rc::new(vec![avail; 2]);
    let mut held = Rc::new(vec![Availability::Present]);
    let mut rejected = None;
    transfer(&input, &op, &values, &roots, &mut held, &mut |event| {
        if let FlowEvent::Rejected((_, local, code, label)) = event {
            rejected = Some((local, code.len(), label));
        }
    });
    // 换绑不论是否被拒绝都不改变持有。
    assert_eq!(held[0], Availability::Present);
    let expected = if avail != Availability::Present {
        Some((from, "LOAN_UNAVAILABLE".len(), None))
    } else if from != root {
        Some((from, "BORROW_ROOT".len(), Some(open)))
    } else {
        None
    };
    assert_eq!(rejected, expected);
}

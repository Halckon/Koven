use std::cell::Cell;
use std::rc::Rc;

use crate::{
    ast::{AstFile, ExpressionId, StatementId},
    source::Span,
};

use super::{
    loop_no_carry::{Frame, Plan},
    loop_no_carry_kernel::{
        NoCarryPhase, NoCarryState, allows_acquire, can_finish_by, transition_acquired,
        transition_claim_by, transition_close_by, transition_complete_by,
        transition_prepare_return_by, transition_released_by, transition_removed_by,
        transition_removing_by,
    },
};

#[derive(Clone)]
struct CountingState {
    id: u32,
    comparisons: Rc<Cell<usize>>,
}

impl PartialEq for CountingState {
    fn eq(&self, other: &Self) -> bool {
        self.comparisons.set(self.comparisons.get() + 1);
        self.id == other.id
    }
}

struct SampleIds {
    plan: Plan<u8>,
    body: StatementId,
    other_stmt: StatementId,
    consumer_stmt: StatementId,
    consumer_call: ExpressionId,
    other_call: ExpressionId,
}

fn sample_ids() -> SampleIds {
    let span = Span::synthetic_range_for_verification(0, 1);
    let source = span.source_id();
    let mut ast: AstFile<(), (), (), ()> = AstFile::new(source);
    let callable = ast.add_item(span, ()).expect("item");
    let loop_statement = ast.add_statement(span, ()).expect("loop");
    let body = ast.add_statement(span, ()).expect("body");
    let consumer_stmt = ast.add_statement(span, ()).expect("consumer_stmt");
    let other_stmt = ast.add_statement(span, ()).expect("other_stmt");
    let initializer = ast.add_expression(span, ()).expect("init");
    let source_argument = ast.add_expression(span, ()).expect("arg");
    let consumer_call = ast.add_expression(span, ()).expect("call");
    let consumer_arg = ast.add_expression(span, ()).expect("carg");
    let other_call = ast.add_expression(span, ()).expect("other_call");
    let plan = Plan {
        source,
        loop_statement,
        body,
        callable,
        marker: span,
        binding: 1,
        root: 2,
        initializer,
        source_call: initializer,
        source_argument,
        consumers: vec![(consumer_stmt, consumer_call, consumer_arg)],
    };
    SampleIds {
        plan,
        body,
        other_stmt,
        consumer_stmt,
        consumer_call,
        other_call,
    }
}

#[test]
fn full_lifecycle_happy_path_and_consumer_loop() {
    let s0 = NoCarryState::new(true);
    let s1 = transition_claim_by(s0, true, || true);
    assert!(s1.valid && s1.phase == NoCarryPhase::Acquiring);
    assert!(allows_acquire(s1, true, true, true));

    let s2 = transition_acquired(s1, true, true);
    assert!(s2.valid && s2.phase == NoCarryPhase::Live && s2.next == 0);

    let s3 = transition_prepare_return_by(s2, true, || true, || true);
    assert!(s3.valid && s3.phase == NoCarryPhase::Returning);
    let s4 = transition_released_by(s3, true, true, || true);
    assert!(s4.valid && s4.phase == NoCarryPhase::Released);
    let s5 = transition_complete_by(s4, true, true, true, || true);
    assert!(s5.valid && s5.phase == NoCarryPhase::Live && s5.next == 1);

    let s6 = transition_removing_by(s5, 1, true, || true, || true);
    assert!(s6.valid && s6.phase == NoCarryPhase::Removing);
    let s7 = transition_removed_by(s6, true, true, || true);
    assert!(s7.valid && s7.phase == NoCarryPhase::Ended);
    let s8 = transition_close_by(s7, true, true, true, || true);
    assert!(s8.is_closed());
    assert!(can_finish_by(s8, true, true, || true));
}

#[test]
fn invalid_latch_and_next_overflow_rejection() {
    let invalid = transition_claim_by(NoCarryState::new(true), false, || {
        panic!("entry comparison must not run when scope mismatches");
    });
    assert!(!invalid.valid);
    assert!(!transition_acquired(invalid, true, true).valid);
    assert!(!can_finish_by(invalid, true, true, || {
        panic!("normal comparison must not run when state is invalid");
    }));

    let at_max = NoCarryState {
        phase: NoCarryPhase::Released,
        valid: true,
        next: usize::MAX,
    };
    let overflowed = transition_complete_by(at_max, true, true, true, || true);
    assert!(!overflowed.valid);
}

#[test]
fn frame_transitions_short_circuit_state_equality_when_gate_fails() {
    let ids = sample_ids();
    let comparisons = Rc::new(Cell::new(0));
    let mk = |id| CountingState {
        id,
        comparisons: Rc::clone(&comparisons),
    };

    // 1. claim: wrong scope must not compare CountingState
    let mut frame = Frame::new(ids.plan.clone(), mk(1));
    assert!(frame.claim(ids.other_stmt, &mk(1)).is_none());
    assert_eq!(comparisons.get(), 0);
    // Already invalid: subsequent claim/close/finish must not compare CountingState
    assert!(frame.claim(ids.body, &mk(1)).is_none());
    assert!(!frame.close(None, Some(&mk(1)), true, true));
    assert!(frame.finish(Some(&mk(1)), true, true).is_none());
    assert_eq!(comparisons.get(), 0);

    // 2. prepare_return / close: wrong phase must not compare state
    let mut frame = Frame::new(ids.plan.clone(), mk(1));
    let scope = frame.claim(ids.body, &mk(1)).expect("claim");
    assert_eq!(comparisons.get(), 1);
    comparisons.set(0);

    // Wrong phase (Acquiring != Live) -> prepare_return must not compare state
    assert!(
        frame
            .prepare_return(ids.consumer_call, &mk(2), &mk(2), true)
            .is_none()
    );
    assert_eq!(comparisons.get(), 0);
    // Already invalid -> close with scope must not compare state
    assert!(!frame.close(Some(scope), Some(&mk(1)), true, true));
    assert_eq!(comparisons.get(), 0);

    // 3. prepare_return with wrong call id must not compare live state
    let mut frame = Frame::new(ids.plan.clone(), mk(1));
    let _scope = frame.claim(ids.body, &mk(1)).expect("claim");
    frame.acquired(1, mk(2), true);
    comparisons.set(0);
    assert!(
        frame
            .prepare_return(ids.other_call, &mk(2), &mk(2), true)
            .is_none()
    );
    assert_eq!(comparisons.get(), 0);

    // 4. removing before consumer completes (next=0 != len=1) must not compare live state
    let mut frame = Frame::new(ids.plan, mk(1));
    let _scope = frame.claim(ids.body, &mk(1)).expect("claim");
    frame.acquired(1, mk(2), true);
    comparisons.set(0);
    assert!(frame.removing(1, ids.consumer_stmt, &mk(2)).is_none());
    assert_eq!(comparisons.get(), 0);
}

//! Kani bounded verification harnesses for `field_reborrow` span arithmetic
//! and two-argument borrow conflict/writability invariants (ADR-0050 Phase A).
use super::{Argument, step_field_access, valid_argument_spans};
use crate::input::{Mode, Span};

fn any_mode() -> Mode {
    if kani::any() {
        Mode::Shared
    } else {
        Mode::Inout
    }
}

fn any_valid_span(source_len: usize) -> Span {
    let start: usize = kani::any();
    let end: usize = kani::any();
    kani::assume(start < end && end <= source_len);
    Span { start, end }
}

#[kani::proof]
fn field_reborrow_validate_arithmetic_never_panics() {
    let source_len: usize = kani::any();
    let root_span = any_valid_span(source_len);
    let field_span = any_valid_span(source_len);
    let previous_end: usize = kani::any();
    let place = Span {
        start: kani::any(),
        end: kani::any(),
    };
    let ampersand = if kani::any() {
        Some(Span {
            start: kani::any(),
            end: kani::any(),
        })
    } else {
        None
    };
    let arg = Argument {
        field: 0,
        place,
        ampersand,
    };
    let mode = any_mode();

    let _ = valid_argument_spans(source_len, root_span, field_span, previous_end, &arg, mode);
}

#[kani::proof]
fn field_reborrow_two_arg_conflict_and_writability_contract() {
    let parent_mode = if kani::any() { Some(any_mode()) } else { None };
    let m0 = any_mode();
    let m1 = any_mode();
    let f0_mut: bool = kani::any();
    let f1_mut: bool = kani::any();
    let same_field: bool = kani::any();

    let root_span = Span { start: 2, end: 3 };
    let access0 = Span { start: 20, end: 23 };
    let access1 = Span { start: 28, end: 31 };

    let mut granted0 = None;
    let mut granted1 = None;

    let r0 = step_field_access(parent_mode, root_span, f0_mut, m0, access0, &mut granted0);
    let (r1, second_mut) = if same_field {
        (
            step_field_access(parent_mode, root_span, f0_mut, m1, access1, &mut granted0),
            f0_mut,
        )
    } else {
        (
            step_field_access(parent_mode, root_span, f1_mut, m1, access1, &mut granted1),
            f1_mut,
        )
    };

    let first_l0134 = m0 == Mode::Inout && (parent_mode == Some(Mode::Shared) || !f0_mut);
    let second_l0134 = m1 == Mode::Inout && (parent_mode == Some(Mode::Shared) || !second_mut);
    let overlap_conflict = same_field && !first_l0134 && (m0 == Mode::Inout || m1 == Mode::Inout);

    match r0.or(r1) {
        None => {
            assert!(!first_l0134 && !second_l0134 && !overlap_conflict);
        }
        Some(("L0134", origin)) => {
            assert!(first_l0134 || second_l0134);
            assert_eq!(origin, root_span);
        }
        Some(("L0135", origin)) => {
            assert!(!first_l0134 && !second_l0134 && overlap_conflict);
            assert_eq!(origin, access0);
        }
        Some(_) => unreachable!("unexpected diagnostic code"),
    }
}

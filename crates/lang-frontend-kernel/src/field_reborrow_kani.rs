//! Kani bounded verification harnesses for `field_reborrow` span arithmetic
//! and two-argument borrow conflict/writability invariants (ADR-0050 Phase A).
use super::{Argument, FieldDecl, Input, Outcome, Root, check_with_bindings};
use crate::input::{Field, Mode, Span, TypeClass, ValueParameter};

fn any_mode() -> Mode {
    if kani::any() {
        Mode::Shared
    } else {
        Mode::Inout
    }
}

fn any_span(max_len: usize) -> Span {
    let start: usize = kani::any();
    let end: usize = kani::any();
    kani::assume(start <= max_len && end <= max_len);
    Span { start, end }
}

#[kani::proof]
#[kani::unwind(6)]
fn field_reborrow_validate_arithmetic_never_panics() {
    let source_len = 24_usize;
    let root_span = any_span(source_len);
    let field_span = any_span(source_len);
    let place0 = any_span(source_len);
    let place1 = any_span(source_len);
    let m0 = any_mode();
    let m1 = any_mode();
    let mutable: bool = kani::any();

    let input = Input {
        source_len,
        types: vec![TypeClass::PureMoveOnly, TypeClass::PureMoveOnly],
        root: Root::ParentLoan(ValueParameter {
            ty: 0,
            mode: any_mode(),
            span: root_span,
        }),
        fields: vec![FieldDecl {
            field: Field {
                owner: 0,
                ty: 1,
                span: field_span,
            },
            mutable,
        }],
        parameters: [
            ValueParameter {
                ty: 1,
                mode: m0,
                span: Span { start: 1, end: 3 },
            },
            ValueParameter {
                ty: 1,
                mode: m1,
                span: Span { start: 4, end: 6 },
            },
        ],
        arguments: [
            Argument {
                field: 0,
                place: place0,
                ampersand: (m0 == Mode::Inout).then_some(Span {
                    start: place0.start.saturating_sub(1),
                    end: place0.start,
                }),
            },
            Argument {
                field: 0,
                place: place1,
                ampersand: (m1 == Mode::Inout).then_some(Span {
                    start: place1.start.saturating_sub(1),
                    end: place1.start,
                }),
            },
        ],
    };

    let _ = check_with_bindings(&input, [0, 1]);
}

#[kani::proof]
#[kani::unwind(6)]
fn field_reborrow_two_arg_conflict_and_writability_contract() {
    let parent_mode = any_mode();
    let m0 = any_mode();
    let m1 = any_mode();
    let f0_mut: bool = kani::any();
    let f1_mut: bool = kani::any();
    let same_field: bool = kani::any();

    let fields = vec![
        FieldDecl {
            field: Field {
                owner: 0,
                ty: 1,
                span: Span { start: 10, end: 11 },
            },
            mutable: f0_mut,
        },
        FieldDecl {
            field: Field {
                owner: 0,
                ty: 1,
                span: Span { start: 12, end: 13 },
            },
            mutable: f1_mut,
        },
    ];
    let arg1_field = usize::from(!same_field);

    let input = Input {
        source_len: 40,
        types: vec![TypeClass::PureMoveOnly, TypeClass::PureMoveOnly],
        root: Root::ParentLoan(ValueParameter {
            ty: 0,
            mode: parent_mode,
            span: Span { start: 2, end: 3 },
        }),
        fields,
        parameters: [
            ValueParameter {
                ty: 1,
                mode: m0,
                span: Span { start: 4, end: 6 },
            },
            ValueParameter {
                ty: 1,
                mode: m1,
                span: Span { start: 7, end: 9 },
            },
        ],
        arguments: [
            Argument {
                field: 0,
                place: Span { start: 20, end: 23 },
                ampersand: (m0 == Mode::Inout).then_some(Span { start: 19, end: 20 }),
            },
            Argument {
                field: arg1_field,
                place: Span { start: 28, end: 31 },
                ampersand: (m1 == Mode::Inout).then_some(Span { start: 27, end: 28 }),
            },
        ],
    };

    let outcome = check_with_bindings(&input, [0, 1]).expect("well-formed input");
    let first_l0134 =
        m0 == Mode::Inout && (parent_mode == Mode::Shared || !input.fields[0].mutable);
    let second_l0134 =
        m1 == Mode::Inout && (parent_mode == Mode::Shared || !input.fields[arg1_field].mutable);
    let overlap_conflict = same_field && (m0 == Mode::Inout || m1 == Mode::Inout);

    match outcome {
        Outcome::Accepted => {
            assert!(!first_l0134 && !second_l0134 && !overlap_conflict);
        }
        Outcome::Rejected { code: "L0134", .. } => {
            assert!(first_l0134 || second_l0134);
        }
        Outcome::Rejected { code: "L0135", .. } => {
            assert!(!first_l0134 && !second_l0134 && overlap_conflict);
        }
        Outcome::Rejected { .. } => unreachable!("unexpected diagnostic code"),
    }
}

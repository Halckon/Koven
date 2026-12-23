//! Kani bounded verification harnesses for `field_reborrow` span arithmetic
//! and two-argument borrow conflict/writability invariants (ADR-0050 Phase A).
use super::{Argument, ConflictKind, step_field_access, valid_argument_spans};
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
        Some((ConflictKind::UnwritableInout, origin)) => {
            assert!(first_l0134 || second_l0134);
            assert_eq!(origin, root_span);
        }
        Some((ConflictKind::ConflictingBorrow, origin)) => {
            assert!(!first_l0134 && !second_l0134 && overlap_conflict);
            assert_eq!(origin, access0);
        }
    }
}

#[kani::proof]
fn field_reborrow_step_field_access_rejection_never_mutates_granted() {
    let parent_mode = if kani::any() { Some(any_mode()) } else { None };
    let field_mut: bool = kani::any();
    let mode = any_mode();
    let root_span = Span { start: 1, end: 2 };
    let access = Span { start: 10, end: 13 };
    let prior_span = Span { start: 5, end: 8 };

    let initial = match kani::any::<u8>() % 3 {
        0 => None,
        1 => Some((Mode::Shared, prior_span)),
        _ => Some((Mode::Inout, prior_span)),
    };
    let mut granted = initial;

    let res = step_field_access(
        parent_mode,
        root_span,
        field_mut,
        mode,
        access,
        &mut granted,
    );
    if res.is_some() {
        // 任何拒绝都不破坏已有借用记录。
        assert_eq!(granted, initial);
    } else if initial.is_none() {
        assert_eq!(granted, Some((mode, access)));
    } else {
        // 已有 Shared 借用叠加 Shared 借用时保留首个借用起点。
        assert_eq!(initial, Some((Mode::Shared, prior_span)));
        assert_eq!(mode, Mode::Shared);
        assert_eq!(granted, initial);
    }
}

#[kani::proof]
fn field_reborrow_valid_argument_spans_requires_ampersand_iff_inout() {
    let mode = any_mode();
    let has_amp: bool = kani::any();
    let root_span = Span { start: 1, end: 2 };
    let field_span = Span { start: 3, end: 4 };
    let place = Span { start: 10, end: 13 };
    let ampersand = has_amp.then_some(Span { start: 9, end: 10 });
    let arg = Argument {
        field: 0,
        place,
        ampersand,
    };

    let res = valid_argument_spans(20, root_span, field_span, 8, &arg, mode);
    assert_eq!(res.is_ok(), has_amp == (mode == Mode::Inout));
}

/// 三实参访问互不相交的三个字段时永不产生 `ConflictingBorrow`，且成功当且仅当每个 `Inout` 字段本身可写且父级非 `Shared`。
#[kani::proof]
fn field_reborrow_three_disjoint_fields_never_conflict() {
    let parent_mode = if kani::any() { Some(any_mode()) } else { None };
    let root_span = Span { start: 1, end: 2 };

    let modes = [any_mode(), any_mode(), any_mode()];
    let muts = [
        kani::any::<bool>(),
        kani::any::<bool>(),
        kani::any::<bool>(),
    ];
    let spans = [
        Span { start: 10, end: 12 },
        Span { start: 14, end: 16 },
        Span { start: 18, end: 20 },
    ];
    let mut granted = [None, None, None];

    for i in 0..3 {
        let res = step_field_access(
            parent_mode,
            root_span,
            muts[i],
            modes[i],
            spans[i],
            &mut granted[i],
        );
        let expect_unwritable =
            modes[i] == Mode::Inout && (parent_mode == Some(Mode::Shared) || !muts[i]);
        match res {
            None => {
                assert!(!expect_unwritable);
                assert_eq!(granted[i], Some((modes[i], spans[i])));
            }
            Some((ConflictKind::UnwritableInout, origin)) => {
                assert!(expect_unwritable);
                assert_eq!(origin, root_span);
                assert!(granted[i].is_none());
            }
            Some((ConflictKind::ConflictingBorrow, _)) => {
                panic!("disjoint fields must never trigger ConflictingBorrow");
            }
        }
    }
}

/// 同字段连续三次 `Mode::Shared` 重借与父模式和字段可变性无关，恒成功且保留首个借用起点。
#[kani::proof]
fn field_reborrow_three_shared_same_field_always_succeeds_and_keeps_first_origin() {
    let parent_mode = if kani::any() { Some(any_mode()) } else { None };
    let field_mut: bool = kani::any();
    let root_span = Span { start: 1, end: 2 };
    let s0 = Span { start: 10, end: 12 };
    let s1 = Span { start: 14, end: 16 };
    let s2 = Span { start: 18, end: 20 };
    let mut granted = None;

    assert!(
        step_field_access(
            parent_mode,
            root_span,
            field_mut,
            Mode::Shared,
            s0,
            &mut granted
        )
        .is_none()
    );
    assert!(
        step_field_access(
            parent_mode,
            root_span,
            field_mut,
            Mode::Shared,
            s1,
            &mut granted
        )
        .is_none()
    );
    assert!(
        step_field_access(
            parent_mode,
            root_span,
            field_mut,
            Mode::Shared,
            s2,
            &mut granted
        )
        .is_none()
    );
    assert_eq!(granted, Some((Mode::Shared, s0)));
}

/// 当父模式为 `Some(Mode::Shared)` 时，任何 `Mode::Inout` 均必被拒绝为 `UnwritableInout(root_span)`，
/// 而任何无冲突的 `Mode::Shared` 均必通过，且与 `field_mut` 无关。
#[kani::proof]
fn field_reborrow_shared_parent_rejects_every_inout_and_accepts_every_shared() {
    let field_mut: bool = kani::any();
    let mode = any_mode();
    let root_span = Span { start: 1, end: 2 };
    let access = Span { start: 10, end: 13 };
    let mut granted = None;

    let res = step_field_access(
        Some(Mode::Shared),
        root_span,
        field_mut,
        mode,
        access,
        &mut granted,
    );
    match mode {
        Mode::Inout => {
            assert_eq!(res, Some((ConflictKind::UnwritableInout, root_span)));
            assert!(granted.is_none());
        }
        Mode::Shared => {
            assert!(res.is_none());
            assert_eq!(granted, Some((Mode::Shared, access)));
        }
        Mode::Own => unreachable!(),
    }
}

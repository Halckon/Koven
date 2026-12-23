use super::{Entry, Site, State};
use crate::input::Span;

fn any_site() -> Site {
    Site {
        block: kani::any(),
        statement: kani::any(),
        span: Span {
            start: kani::any(),
            end: kani::any(),
        },
    }
}

fn any_unavailable_state() -> State {
    if kani::any() {
        State::Moved(any_site())
    } else {
        State::Unknown
    }
}

#[kani::proof]
fn prior_move_entry_admit_available_is_idempotent_and_independent() {
    let mut entry = Entry::default();
    assert_eq!(entry.admit(State::Available), Some(State::Available));
    assert!(entry.available);
    assert_eq!(entry.unavailable, None);

    // 重复到达 Available 必须返回 None，不触发再次入队。
    assert_eq!(entry.admit(State::Available), None);
    assert!(entry.available);

    // Available 与 unavailable 彼此独立。
    let u = any_unavailable_state();
    assert_eq!(entry.admit(u), Some(u));
    assert!(entry.available);
    assert_eq!(entry.unavailable, Some(u));
}

#[kani::proof]
fn prior_move_entry_admit_unavailable_merges_distinct_sites_to_unknown() {
    let mut entry = Entry::default();
    let s1 = any_site();
    let s2 = any_site();

    assert_eq!(entry.admit(State::Moved(s1)), Some(State::Moved(s1)));
    // 相同站点幂等。
    assert_eq!(entry.admit(State::Moved(s1)), None);
    assert_eq!(entry.unavailable, Some(State::Moved(s1)));

    let res = entry.admit(State::Moved(s2));
    if s1 == s2 {
        assert_eq!(res, None);
        assert_eq!(entry.unavailable, Some(State::Moved(s1)));
    } else {
        assert_eq!(res, Some(State::Unknown));
        assert_eq!(entry.unavailable, Some(State::Unknown));
        // Unknown 是吸收元：任何后续不可用状态都不会再改变状态或触发入队。
        assert_eq!(entry.admit(State::Moved(s1)), None);
        assert_eq!(entry.admit(State::Moved(s2)), None);
        assert_eq!(entry.admit(State::Unknown), None);
        assert_eq!(entry.unavailable, Some(State::Unknown));
    }
}

#[kani::proof]
fn prior_move_entry_admit_unknown_is_absorbing() {
    let mut entry = Entry::default();
    assert_eq!(entry.admit(State::Unknown), Some(State::Unknown));
    let other = any_unavailable_state();
    assert_eq!(entry.admit(other), None);
    assert_eq!(entry.unavailable, Some(State::Unknown));
}

fn any_state() -> State {
    match kani::any::<u8>() % 3 {
        0 => State::Available,
        1 => State::Moved(any_site()),
        _ => State::Unknown,
    }
}

#[kani::proof]
fn prior_move_entry_admit_order_independent_for_any_two_states() {
    let s1 = any_state();
    let s2 = any_state();

    let mut e1 = Entry::default();
    let _ = e1.admit(s1);
    let _ = e1.admit(s2);

    let mut e2 = Entry::default();
    let _ = e2.admit(s2);
    let _ = e2.admit(s1);

    assert_eq!(e1.available, e2.available);
    assert_eq!(e1.unavailable, e2.unavailable);
}

#[kani::proof]
fn prior_move_entry_admit_monotone_and_exact_change_semantics() {
    let mut entry = Entry::default();
    let s1 = any_state();
    let s2 = any_state();
    let s3 = any_state();

    for s in [s1, s2, s3] {
        let prev_avail = entry.available;
        let prev_unavail = entry.unavailable;
        let res = entry.admit(s);

        // 单调性：available 不回退，unavailable 只从 None -> Moved -> Unknown 单调上升。
        if prev_avail {
            assert!(entry.available);
        }
        if prev_unavail.is_some() {
            assert!(entry.unavailable.is_some());
        }
        if prev_unavail == Some(State::Unknown) {
            assert_eq!(entry.unavailable, Some(State::Unknown));
        }
        // 返回 Some 当且仅当对应通道状态实际发生跃迁。
        let changed = entry.available != prev_avail || entry.unavailable != prev_unavail;
        assert_eq!(res.is_some(), changed);
    }
}

/// `prior_move::Entry::admit` 对任意 5 步状态序列至多放行 3 次（`Available` 1 次 + 不可用通道至多 2 次）。
#[kani::proof]
#[kani::unwind(8)]
fn prior_move_entry_admits_at_most_three_times_over_arbitrary_five_steps() {
    let mut entry = Entry::default();
    let mut admitted = 0u8;
    let mut step = 0u8;
    while step < 5 {
        if entry.admit(any_state()).is_some() {
            admitted += 1;
        }
        step += 1;
    }
    assert!(admitted <= 3);
}

/// 任意三个状态 `(s1, s2, s3)` 按不同排列顺序进入 `Entry::admit`，最终 `(available, unavailable)` 严格一致。
#[kani::proof]
fn prior_move_entry_three_state_order_independence() {
    let s1 = any_state();
    let s2 = any_state();
    let s3 = any_state();

    let mut e123 = Entry::default();
    let _ = e123.admit(s1);
    let _ = e123.admit(s2);
    let _ = e123.admit(s3);

    let mut e321 = Entry::default();
    let _ = e321.admit(s3);
    let _ = e321.admit(s2);
    let _ = e321.admit(s1);

    let mut e213 = Entry::default();
    let _ = e213.admit(s2);
    let _ = e213.admit(s1);
    let _ = e213.admit(s3);

    assert_eq!(e123.available, e321.available);
    assert_eq!(e123.unavailable, e321.unavailable);
    assert_eq!(e123.available, e213.available);
    assert_eq!(e123.unavailable, e213.unavailable);
}

/// `Available` 通道与不可用通道完全正交：放行 `Available` 绝不改变 `unavailable`，放行不可用状态绝不改变 `available`。
#[kani::proof]
fn prior_move_entry_available_never_alters_unavailable_and_vice_versa() {
    let mut entry = Entry::default();
    let _ = entry.admit(any_state());

    let unavail_before = entry.unavailable;
    let _ = entry.admit(State::Available);
    assert_eq!(entry.unavailable, unavail_before);

    let avail_before = entry.available;
    let _ = entry.admit(any_unavailable_state());
    assert_eq!(entry.available, avail_before);
}

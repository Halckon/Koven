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

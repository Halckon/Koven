//! Kani 有界模型检验 harness：验证 `cleanup_condition_kernel` 的代数化简、均匀折叠与分支下标边界。

use super::cleanup_condition::CleanupConditionId;
use super::cleanup_condition_kernel::{
    combine_bounds, reduce_combine_terminal, uniform_branch_target, valid_branch_selection,
    when_alternative_branch_index,
};

#[kani::proof]
fn verify_reduce_combine_terminal_algebra_full_usize() {
    let conj: bool = kani::any();
    let a = CleanupConditionId::from_raw_for_verification(kani::any());
    let b = CleanupConditionId::from_raw_for_verification(kani::any());

    // Independent specification of identity and absorber for conjunction & disjunction
    assert_eq!(
        combine_bounds(true),
        (CleanupConditionId::ALWAYS, CleanupConditionId::NEVER)
    );
    assert_eq!(
        combine_bounds(false),
        (CleanupConditionId::NEVER, CleanupConditionId::ALWAYS)
    );

    // Commutativity & idempotence
    assert_eq!(
        reduce_combine_terminal(a, b, conj),
        reduce_combine_terminal(b, a, conj)
    );
    assert_eq!(reduce_combine_terminal(a, a, conj), Some(a));

    // Conjunction (AND): absorber = NEVER, identity = ALWAYS
    assert_eq!(
        reduce_combine_terminal(CleanupConditionId::NEVER, a, true),
        Some(CleanupConditionId::NEVER)
    );
    assert_eq!(
        reduce_combine_terminal(a, CleanupConditionId::NEVER, true),
        Some(CleanupConditionId::NEVER)
    );
    assert_eq!(
        reduce_combine_terminal(CleanupConditionId::ALWAYS, a, true),
        Some(a)
    );
    assert_eq!(
        reduce_combine_terminal(a, CleanupConditionId::ALWAYS, true),
        Some(a)
    );

    // Disjunction (OR): absorber = ALWAYS, identity = NEVER
    assert_eq!(
        reduce_combine_terminal(CleanupConditionId::ALWAYS, a, false),
        Some(CleanupConditionId::ALWAYS)
    );
    assert_eq!(
        reduce_combine_terminal(a, CleanupConditionId::ALWAYS, false),
        Some(CleanupConditionId::ALWAYS)
    );
    assert_eq!(
        reduce_combine_terminal(CleanupConditionId::NEVER, a, false),
        Some(a)
    );
    assert_eq!(
        reduce_combine_terminal(a, CleanupConditionId::NEVER, false),
        Some(a)
    );

    // Non-terminal distinct choices return None
    if a != CleanupConditionId::ALWAYS
        && b != CleanupConditionId::ALWAYS
        && a != CleanupConditionId::NEVER
        && b != CleanupConditionId::NEVER
        && a != b
    {
        assert_eq!(reduce_combine_terminal(a, b, conj), None);
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn verify_uniform_branch_target_bounded_4() {
    let len: usize = kani::any();
    kani::assume(len <= 4);
    let arr = [
        CleanupConditionId::from_raw_for_verification(kani::any()),
        CleanupConditionId::from_raw_for_verification(kani::any()),
        CleanupConditionId::from_raw_for_verification(kani::any()),
        CleanupConditionId::from_raw_for_verification(kani::any()),
    ];
    let slice = &arr[..len];
    let res = uniform_branch_target(slice);

    if len == 0 {
        assert_eq!(res, None);
    } else {
        let mut all_eq = true;
        let mut i = 1;
        while i < len {
            if slice[i] != slice[0] {
                all_eq = false;
            }
            i += 1;
        }
        if all_eq {
            assert_eq!(res, Some(slice[0]));
        } else {
            assert_eq!(res, None);
        }
    }
}

#[kani::proof]
fn verify_branch_selection_and_when_alternative_index() {
    let selected: usize = kani::any();
    let count: usize = kani::any();
    assert_eq!(valid_branch_selection(selected, count), selected < count);

    let matched: bool = kani::any();
    let idx = when_alternative_branch_index(matched);
    assert!(valid_branch_selection(idx, 2));
    assert_eq!(idx == 0, matched);
}

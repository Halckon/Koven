//! Kani 有界模型检验 harness：验证 `flow_effects_kernel` 布尔抽象代数、反向需求与版本恢复守卫。

use super::flow_effects_kernel::{
    boolean_literal_outcomes, can_restore_bypassed_version, logical_and_child_demands,
    logical_and_outcomes, logical_or_child_demands, logical_or_outcomes, negate_outcomes,
    rhs_is_bypassed,
};

#[kani::proof]
fn verify_boolean_outcomes_algebra_demorgan_and_assoc_exhaustive() {
    let a: (bool, bool) = (kani::any(), kani::any());
    let b: (bool, bool) = (kani::any(), kani::any());
    let c: (bool, bool) = (kani::any(), kani::any());

    // 字面量与逻辑非对合性
    let lit: bool = kani::any();
    assert_eq!(
        negate_outcomes(boolean_literal_outcomes(lit)),
        boolean_literal_outcomes(!lit)
    );
    assert_eq!(negate_outcomes(negate_outcomes(a)), a);

    // 德摩根律：!(a && b) == (!a) || (!b)，!(a || b) == (!a) && (!b)
    assert_eq!(
        negate_outcomes(logical_and_outcomes(a, b)),
        logical_or_outcomes(negate_outcomes(a), negate_outcomes(b))
    );
    assert_eq!(
        negate_outcomes(logical_or_outcomes(a, b)),
        logical_and_outcomes(negate_outcomes(a), negate_outcomes(b))
    );

    // 结合律：(a && b) && c == a && (b && c) 与 (a || b) || c == a || (b || c)
    assert_eq!(
        logical_and_outcomes(logical_and_outcomes(a, b), c),
        logical_and_outcomes(a, logical_and_outcomes(b, c))
    );
    assert_eq!(
        logical_or_outcomes(logical_or_outcomes(a, b), c),
        logical_or_outcomes(a, logical_or_outcomes(b, c))
    );

    // 旁路无关性：若 rhs_is_bypassed(a, true)，则 logical_and_outcomes(a, b) 与 b 无关
    if rhs_is_bypassed(a, true) {
        assert_eq!(logical_and_outcomes(a, b), logical_and_outcomes(a, c));
    }
    if rhs_is_bypassed(a, false) {
        assert_eq!(logical_or_outcomes(a, b), logical_or_outcomes(a, c));
    }
}

#[kani::proof]
fn verify_boolean_edge_child_demands_soundness_and_duality_exhaustive() {
    let want: (bool, bool) = (kani::any(), kani::any());
    let left_flag: bool = kani::any();
    let right: (bool, bool) = (kani::any(), kani::any());

    let (and_l, and_r) = logical_and_child_demands(want, left_flag, right);
    let (or_l, or_r) = logical_or_child_demands(want, left_flag, right);

    // 空需求传播：无目标需求时左右子需求全为 false
    if !want.0 && !want.1 {
        assert_eq!(and_l, (false, false));
        assert_eq!(and_r, (false, false));
        assert_eq!(or_l, (false, false));
        assert_eq!(or_r, (false, false));
    }

    // 旁路裁剪：left 无法进入右侧时，右子需求必全为 false
    if !left_flag {
        assert_eq!(and_r, (false, false));
        assert_eq!(or_r, (false, false));
    }

    // 德摩根对偶：对 (want, right) 取逻辑非后，and 与 or 的子需求精确对偶
    let (or_dual_l, or_dual_r) =
        logical_or_child_demands(negate_outcomes(want), left_flag, negate_outcomes(right));
    assert_eq!(or_dual_l, negate_outcomes(and_l));
    assert_eq!(or_dual_r, negate_outcomes(and_r));
}

#[kani::proof]
fn verify_can_restore_bypassed_version_full_u64_domain() {
    let has_prev: bool = kani::any();
    let prev_val: u64 = kani::any();
    let previous = if has_prev { Some(prev_val) } else { None };

    let has_curr: bool = kani::any();
    let curr_val: u64 = kani::any();
    let current = if has_curr { Some(curr_val) } else { None };

    let actual = can_restore_bypassed_version(previous, current);
    let prev_num = previous.unwrap_or(0);
    let curr_num = current.unwrap_or(0);
    let expected = curr_num != u64::MAX && prev_num < curr_num;
    assert_eq!(actual, expected);

    // 饱和态与空当前版本永不可恢复
    if current == Some(u64::MAX) || current.is_none() || current == Some(0) {
        assert!(!actual);
    }
    // 版本未递增时不可恢复
    if prev_num >= curr_num {
        assert!(!actual);
    }
}

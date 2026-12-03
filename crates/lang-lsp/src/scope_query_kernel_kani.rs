//! Kani 有界模型检验 harness：验证 `scope_query_kernel` 的最佳表达式候选严格偏序、边界守卫与尖括号步进。

use super::scope_query_kernel::{
    AngleScanToken, replace_span_bounds_valid, should_replace_best_expr, span_contains_offset,
    step_angle_brackets_backwards,
};

#[kani::proof]
fn verify_lsp_scope_query_best_expr_strict_order_full_usize() {
    let e1: bool = kani::any();
    let l1: usize = kani::any();
    let e2: bool = kani::any();
    let l2: usize = kani::any();
    let e3: bool = kani::any();
    let l3: usize = kani::any();

    assert!(should_replace_best_expr(None, e1, l1));
    assert!(!should_replace_best_expr(Some((e1, l1)), e1, l1));
    if should_replace_best_expr(Some((e1, l1)), e2, l2) {
        assert!(!should_replace_best_expr(Some((e2, l2)), e1, l1));
        if should_replace_best_expr(Some((e2, l2)), e3, l3) {
            assert!(should_replace_best_expr(Some((e1, l1)), e3, l3));
        }
    }
    // Exact start always beats non-exact start regardless of length.
    assert!(should_replace_best_expr(Some((false, l1)), true, l2));
    assert!(!should_replace_best_expr(Some((true, l1)), false, l2));
}

#[kani::proof]
fn verify_lsp_scope_query_bounds_and_contains_full_usize() {
    let start: usize = kani::any();
    let end: usize = kani::any();
    let text_len: usize = kani::any();
    let offset: usize = kani::any();

    assert_eq!(
        replace_span_bounds_valid(start, end, text_len),
        start <= end && end <= text_len
    );
    if replace_span_bounds_valid(start, end, text_len) && span_contains_offset(start, end, offset) {
        assert!(offset <= text_len);
    }
}

#[kani::proof]
fn verify_lsp_scope_query_angle_step_cancel_and_reject() {
    let depth: usize = kani::any();
    kani::assume(depth < usize::MAX);

    let after_gt = step_angle_brackets_backwards(depth, AngleScanToken::Greater);
    assert_eq!(after_gt, Some(depth + 1));
    assert_eq!(
        step_angle_brackets_backwards(depth + 1, AngleScanToken::Less),
        Some(depth)
    );
    assert_eq!(
        step_angle_brackets_backwards(depth, AngleScanToken::AllowedInner),
        Some(depth)
    );
    assert_eq!(
        step_angle_brackets_backwards(depth, AngleScanToken::Disallowed),
        None
    );
}

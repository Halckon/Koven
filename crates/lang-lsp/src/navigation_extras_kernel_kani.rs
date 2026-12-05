//! Kani 有界模型检验 harness：验证 `navigation_extras_kernel` 的折叠尾行、注释行归并与最内层表达式偏序。

use super::navigation_extras_kernel::{
    CommentRunStep, region_fold_end_line, should_replace_innermost_expr, step_comment_run,
};

#[kani::proof]
fn verify_lsp_nav_region_fold_end_line_full_u32() {
    let start: u32 = kani::any();
    let end: u32 = kani::any();
    let res = region_fold_end_line(start, end);

    if end <= start {
        assert_eq!(res, None);
    } else {
        let out = res.unwrap();
        assert!(start < out);
        assert!(out <= end);
        assert!(end - out <= 1);
    }
}

#[kani::proof]
fn verify_lsp_nav_comment_run_step_full_u32() {
    let has_cur: bool = kani::any();
    let s: u32 = kani::any();
    let e: u32 = kani::any();
    let line: u32 = kani::any();
    kani::assume(s <= e);

    let cur = if has_cur { Some((s, e)) } else { None };
    match step_comment_run(cur, line) {
        CommentRunStep::Extend { start, end } => {
            assert!(has_cur);
            assert_eq!(start, s);
            assert_eq!(end, line);
            assert!(start < end);
        }
        CommentRunStep::FlushAndStart {
            flushed,
            new_start,
            new_end,
        } => {
            assert_eq!(flushed, cur);
            assert_eq!(new_start, line);
            assert_eq!(new_end, line);
        }
    }
}

#[kani::proof]
fn verify_lsp_nav_innermost_expr_strict_order_full_usize() {
    let a: usize = kani::any();
    let b: usize = kani::any();
    let c: usize = kani::any();

    assert!(should_replace_innermost_expr(None, a));
    assert!(!should_replace_innermost_expr(Some(a), a));
    if should_replace_innermost_expr(Some(a), b) {
        assert!(!should_replace_innermost_expr(Some(b), a));
        if should_replace_innermost_expr(Some(b), c) {
            assert!(should_replace_innermost_expr(Some(a), c));
        }
    }
}

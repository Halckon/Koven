use super::navigation_extras_kernel::{
    CommentRunStep, region_fold_end_line, should_replace_innermost_expr, step_comment_run,
};

#[test]
fn region_fold_and_comment_run_cover_line_boundaries() {
    assert_eq!(region_fold_end_line(5, 5), None);
    assert_eq!(region_fold_end_line(5, 4), None);
    assert_eq!(region_fold_end_line(5, 6), Some(6));
    assert_eq!(region_fold_end_line(5, 7), Some(6));
    assert_eq!(region_fold_end_line(5, 10), Some(9));

    assert_eq!(
        step_comment_run(None, 3),
        CommentRunStep::FlushAndStart {
            flushed: None,
            new_start: 3,
            new_end: 3,
        }
    );
    assert_eq!(
        step_comment_run(Some((3, 3)), 4),
        CommentRunStep::Extend { start: 3, end: 4 }
    );
    assert_eq!(
        step_comment_run(Some((3, 4)), 6),
        CommentRunStep::FlushAndStart {
            flushed: Some((3, 4)),
            new_start: 6,
            new_end: 6,
        }
    );

    assert!(should_replace_innermost_expr(None, 10));
    assert!(should_replace_innermost_expr(Some(10), 4));
    assert!(!should_replace_innermost_expr(Some(10), 10));
}

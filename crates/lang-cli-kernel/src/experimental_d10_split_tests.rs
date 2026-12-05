use crate::experimental_d10_split::{
    D10SplitArgsKind, classify_d10_split_args, split_sources_distinct,
};

#[test]
fn d10_split_args_and_distinct_sources() {
    assert_eq!(
        classify_d10_split_args(6, true, true, true),
        D10SplitArgsKind::Valid
    );
    assert_eq!(
        classify_d10_split_args(5, true, true, true),
        D10SplitArgsKind::InvalidUsage
    );
    assert!(split_sources_distinct(false));
    assert!(!split_sources_distinct(true));
}

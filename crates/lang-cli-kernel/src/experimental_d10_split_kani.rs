use crate::experimental_d10_split::{
    D10SplitArgsKind, classify_d10_split_args, split_sources_distinct,
};

#[kani::proof]
fn verify_cli_d10_split_args_full_usize() {
    let argc: usize = kani::any();
    let e: bool = kani::any();
    let o: bool = kani::any();
    let v: bool = kani::any();
    let kind = classify_d10_split_args(argc, e, o, v);
    assert_eq!(kind == D10SplitArgsKind::Valid, argc == 6 && e && o && v);
}

#[kani::proof]
fn verify_cli_d10_split_args_wrong_arity_rejected_full_usize() {
    let argc: usize = kani::any();
    let e: bool = kani::any();
    let o: bool = kani::any();
    let v: bool = kani::any();
    if argc != 6 {
        assert_eq!(
            classify_d10_split_args(argc, e, o, v),
            D10SplitArgsKind::InvalidUsage
        );
    }
}

#[kani::proof]
fn verify_cli_d10_split_sources_distinct_exhaustive() {
    let same: bool = kani::any();
    assert_eq!(split_sources_distinct(same), !same);
}

use crate::experimental_d10_args::{
    D10ObjectArgsKind, D10OutputPathCheck, classify_d10_object_args, d10_failure_exit_code,
    d10_output_path_guard,
};

#[test]
fn d10_object_args_and_output_guard() {
    assert_eq!(
        classify_d10_object_args(5, true, true, true),
        D10ObjectArgsKind::Valid
    );
    assert_eq!(
        classify_d10_object_args(4, true, true, true),
        D10ObjectArgsKind::InvalidUsage
    );
    assert_eq!(d10_failure_exit_code(true), 1);
    assert_eq!(d10_failure_exit_code(false), 2);
    assert_eq!(
        d10_output_path_guard(false, true, true, false, false),
        D10OutputPathCheck::Ok
    );
    assert_eq!(
        d10_output_path_guard(true, false, false, true, true),
        D10OutputPathCheck::AlreadyExists
    );
}

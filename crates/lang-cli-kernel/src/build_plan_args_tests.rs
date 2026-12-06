use crate::build_plan_args::{
    NativeBuildArgsKind, NativeRunArgsKind, classify_native_build_args, classify_native_run_args,
};

#[test]
fn native_build_and_run_classification_precedence() {
    assert_eq!(
        classify_native_build_args(3, true, true, false, false, false, true),
        NativeBuildArgsKind::DelegateProject
    );
    assert_eq!(
        classify_native_build_args(3, false, false, false, false, false, true),
        NativeBuildArgsKind::SourceOutput
    );
    assert_eq!(
        classify_native_build_args(8, false, false, true, true, true, true),
        NativeBuildArgsKind::InvalidUsage
    );
    assert_eq!(
        classify_native_run_args(1, false, false, false, false, false, true),
        NativeRunArgsKind::SourceOnly
    );
    assert_eq!(
        classify_native_run_args(6, false, true, true, true, true, true),
        NativeRunArgsKind::UnknownOption
    );
}

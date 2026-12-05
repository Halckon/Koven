use crate::native_single_run_args::{NativeSingleRunShape, classify_native_single_run_shape};

#[test]
fn single_run_shapes_and_rejections() {
    assert_eq!(
        classify_native_single_run_shape(5, false, false, true, false, false, true, false),
        NativeSingleRunShape::WithRootAndEntry
    );
    assert_eq!(
        classify_native_single_run_shape(3, false, false, true, false, false, false, false),
        NativeSingleRunShape::WithRoot
    );
    assert_eq!(
        classify_native_single_run_shape(3, false, false, false, true, false, false, false),
        NativeSingleRunShape::WithEntry
    );
    assert_eq!(
        classify_native_single_run_shape(1, false, false, false, false, false, false, false),
        NativeSingleRunShape::Minimal
    );
    assert_eq!(
        classify_native_single_run_shape(1, true, false, false, false, false, false, false),
        NativeSingleRunShape::UnknownOption
    );
    assert_eq!(
        classify_native_single_run_shape(0, false, false, false, false, false, false, false),
        NativeSingleRunShape::InvalidUsage
    );
}

use crate::native_single_build_args::{NativeSingleBuildShape, classify_native_single_build_shape};

#[test]
fn single_build_shapes_and_rejections() {
    assert_eq!(
        classify_native_single_build_shape(
            7, false, false, true, false, false, true, false, true, false, true, false, true, false
        ),
        NativeSingleBuildShape::WithRootAndEntry
    );
    assert_eq!(
        classify_native_single_build_shape(
            5, false, false, true, false, false, true, false, false, true, true, false, false,
            false
        ),
        NativeSingleBuildShape::WithRoot
    );
    assert_eq!(
        classify_native_single_build_shape(
            5, false, false, false, true, false, true, false, false, true, true, false, false,
            false
        ),
        NativeSingleBuildShape::WithEntry
    );
    assert_eq!(
        classify_native_single_build_shape(
            3, false, false, false, false, true, true, false, false, false, false, false, false,
            false
        ),
        NativeSingleBuildShape::Minimal
    );
    assert_eq!(
        classify_native_single_build_shape(
            2, true, false, false, false, false, false, false, false, false, false, false, false,
            false
        ),
        NativeSingleBuildShape::UnknownOption
    );
    assert_eq!(
        classify_native_single_build_shape(
            0, false, false, false, false, false, false, false, false, false, false, false, false,
            false
        ),
        NativeSingleBuildShape::InvalidUsage
    );
}

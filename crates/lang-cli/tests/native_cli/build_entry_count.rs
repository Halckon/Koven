//! 原生 CLI 的最终构建目录产物计数合同。

use super::build_outputs;
use std::fs;

pub(super) fn assert_build_entry_count(
    root: &std::path::Path,
    executable: &std::path::Path,
    without_bundle: usize,
) {
    build_outputs::assert_debug_bundle(executable);
    assert_eq!(
        fs::read_dir(root).expect("build output directory").count(),
        without_bundle + usize::from(cfg!(target_os = "macos")),
        "only expected final outputs may remain"
    );
}

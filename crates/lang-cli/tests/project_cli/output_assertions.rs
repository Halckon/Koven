use std::{fs, path::Path};

pub(super) fn assert_no_build_temporaries(directory: &Path) {
    assert!(
        fs::read_dir(directory)
            .expect("project directory read")
            .filter_map(Result::ok)
            .all(|entry| !entry.file_name().to_string_lossy().contains(".kovenc-")),
        "project build must clean all sibling temporaries"
    );
}

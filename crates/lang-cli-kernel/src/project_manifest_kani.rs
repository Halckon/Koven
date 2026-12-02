//! Kani 有界模型检验 harness：验证 `project_manifest` 的项目名校验、盘符前缀与源码根路径优先级。

use crate::project_manifest::{
    SourceRootIssue, has_windows_drive_prefix_bytes, valid_project_name_bytes,
    validate_source_root_bytes,
};

#[kani::proof]
#[kani::unwind(8)]
fn verify_cli_project_name_bytes_len_6() {
    let arr: [u8; 6] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= 6);
    let bytes = &arr[..len];

    let ok = valid_project_name_bytes(bytes);
    if len == 0 {
        assert!(!ok);
    } else if !bytes[0].is_ascii_alphabetic() {
        assert!(!ok);
    }
    if ok {
        let mut i = 0usize;
        while i < len {
            assert!(bytes[i] < 128);
            i += 1;
        }
    }
}

#[kani::proof]
fn verify_cli_windows_drive_prefix_len_4() {
    let arr: [u8; 4] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= 4);
    let bytes = &arr[..len];

    let has = has_windows_drive_prefix_bytes(bytes);
    if len < 2 {
        assert!(!has);
    } else {
        assert_eq!(has, bytes[0].is_ascii_alphabetic() && bytes[1] == b':');
    }
}

#[kani::proof]
#[kani::unwind(9)]
fn verify_cli_validate_source_root_bytes_len_6() {
    let arr: [u8; 6] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= 6);
    let bytes = &arr[..len];

    let res = validate_source_root_bytes(bytes);
    if len == 0 {
        assert_eq!(res, Err(SourceRootIssue::Empty));
    } else if bytes[0] == b'/' || has_windows_drive_prefix_bytes(bytes) {
        assert_eq!(res, Err(SourceRootIssue::Absolute));
    }
    if res.is_ok() {
        assert!(len > 0);
        assert_ne!(bytes[0], b'/');
        assert_ne!(bytes[len - 1], b'/');
        let mut i = 0usize;
        while i < len {
            assert_ne!(bytes[i], b'\\');
            if i + 1 < len {
                assert!(!(bytes[i] == b'/' && bytes[i + 1] == b'/'));
            }
            i += 1;
        }
    }
}

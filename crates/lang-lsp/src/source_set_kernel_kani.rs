//! Kani 有界模型检验 harness：验证 `source_set_kernel` 的头部元数据优先级、路径段规则与字节级逻辑路径校验。

use super::source_set_kernel::{
    SourceSetMetaError, logical_path_bytes_valid, logical_path_segment_valid,
    validate_source_set_meta,
};

#[kani::proof]
fn verify_lsp_source_set_meta_precedence_full_u64() {
    let schema_matches: bool = kani::any();
    let version: Option<u64> = kani::any();
    let res = validate_source_set_meta(schema_matches, version);

    if !schema_matches {
        assert_eq!(res, Err(SourceSetMetaError::InvalidSchema));
    } else if version != Some(1) {
        assert_eq!(res, Err(SourceSetMetaError::InvalidVersion));
    } else {
        assert_eq!(res, Ok(()));
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn verify_lsp_source_set_segment_valid_len_4() {
    let arr: [u8; 4] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= 4);
    let seg = &arr[..len];

    let ok = logical_path_segment_valid(seg);
    let is_dot = len == 1 && arr[0] == b'.';
    let is_dotdot = len == 2 && arr[0] == b'.' && arr[1] == b'.';
    assert_eq!(ok, len > 0 && !is_dot && !is_dotdot);
}

#[kani::proof]
#[kani::unwind(9)]
fn verify_lsp_source_set_logical_path_bytes_len_7() {
    let arr: [u8; 7] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= 7);
    let bytes = &arr[..len];

    let ok = logical_path_bytes_valid(bytes);
    if len == 0 {
        assert!(!ok);
    }
    if len > 0 && bytes[0] == b'/' {
        assert!(!ok);
    }
    if ok {
        assert!(len >= 3);
        assert!(bytes.ends_with(b".ko"));
        // Accepted path never contains backslash or adjacent slashes.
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

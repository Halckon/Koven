use crate::doc_and_source_set::{
    DocArgsKind, SourceSetArgsKind, classify_doc_args, classify_source_set_args,
    is_absolute_posix_file_uri_path, logical_path_has_no_backslash,
};

#[kani::proof]
fn verify_cli_doc_args_classification_full_usize() {
    let argc: usize = kani::any();
    let first_is_option: bool = kani::any();
    let kind = classify_doc_args(argc, first_is_option);

    if argc != 1 {
        assert_eq!(kind, DocArgsKind::ExpectedOnePath);
    } else if first_is_option {
        assert_eq!(kind, DocArgsKind::UnknownOption);
    } else {
        assert_eq!(kind, DocArgsKind::SourcePath);
    }
}

#[kani::proof]
fn verify_cli_source_set_args_classification_full_usize() {
    let argc: usize = kani::any();
    let first_is_project: bool = kani::any();
    let second_is_option: bool = kani::any();
    let kind = classify_source_set_args(argc, first_is_project, second_is_option);

    let expected_ok = argc == 2 && first_is_project && !second_is_option;
    assert_eq!(kind == SourceSetArgsKind::ProjectManifest, expected_ok);
    if argc != 2 {
        assert_eq!(kind, SourceSetArgsKind::InvalidUsage);
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_cli_source_set_path_guards_len_6() {
    let bytes: [u8; 6] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= 6);
    let slice = &bytes[..len];

    let no_bs = logical_path_has_no_backslash(slice);
    let mut found_bs = false;
    let mut i = 0;
    while i < len {
        if slice[i] == b'\\' {
            found_bs = true;
        }
        i += 1;
    }
    assert_eq!(no_bs, !found_bs);

    let abs_posix = is_absolute_posix_file_uri_path(slice);
    assert_eq!(abs_posix, len > 0 && slice[0] == b'/');
}

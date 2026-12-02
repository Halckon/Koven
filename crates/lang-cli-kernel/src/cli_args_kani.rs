//! Kani 有界模型检验 harness：验证 `cli_args` 的全局选项解析、帮助标志与退出码守卫。

use crate::cli_args::{
    CliMessageFormat, GlobalOptionError, exit_code_after_io, is_help_command,
    parse_global_message_format,
};

#[kani::proof]
#[kani::unwind(32)]
fn verify_cli_parse_global_message_format_cases() {
    let first_tag: u8 = kani::any();
    let second_tag: u8 = kani::any();

    let first = match first_tag % 6 {
        0 => None,
        1 => Some("--message-format"),
        2 => Some("--message-format=human"),
        3 => Some("--message-format=json"),
        4 => Some("--message-format=yaml"),
        _ => Some("check"),
    };
    let second = match second_tag % 3 {
        0 => None,
        1 => Some("--message-format=json"),
        _ => Some("check"),
    };

    let res = parse_global_message_format(first, second);
    match first {
        None | Some("check") => assert_eq!(res, Ok((CliMessageFormat::Human, 0))),
        Some("--message-format") => assert_eq!(res, Err(GlobalOptionError::MissingValue)),
        Some("--message-format=yaml") => assert_eq!(res, Err(GlobalOptionError::UnknownFormat)),
        Some("--message-format=human") => {
            if second == Some("--message-format=json") {
                assert_eq!(res, Err(GlobalOptionError::DuplicateOption));
            } else {
                assert_eq!(res, Ok((CliMessageFormat::Human, 1)));
            }
        }
        Some("--message-format=json") => {
            if second == Some("--message-format=json") {
                assert_eq!(res, Err(GlobalOptionError::DuplicateOption));
            } else {
                assert_eq!(res, Ok((CliMessageFormat::Json, 1)));
            }
        }
        _ => unreachable!(),
    }
}

#[kani::proof]
fn verify_cli_exit_code_after_io_full_u8() {
    let write_ok: bool = kani::any();
    let flush_ok: bool = kani::any();
    let status: u8 = kani::any();

    let code = exit_code_after_io(write_ok, flush_ok, status);
    if write_ok && flush_ok {
        assert_eq!(code, status);
    } else {
        assert_eq!(code, 2);
    }
}

#[kani::proof]
fn verify_cli_help_command_classification() {
    assert!(is_help_command("help"));
    assert!(is_help_command("--help"));
    assert!(is_help_command("-h"));
    assert!(!is_help_command("check"));
    assert!(!is_help_command("build"));
    assert!(!is_help_command(""));
}

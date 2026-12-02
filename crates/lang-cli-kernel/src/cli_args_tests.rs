use crate::cli_args::{
    CliMessageFormat, GlobalOptionError, exit_code_after_io, is_help_command,
    parse_global_message_format,
};

#[test]
fn global_message_format_covers_valid_and_invalid_inputs() {
    assert_eq!(
        parse_global_message_format(None, None),
        Ok((CliMessageFormat::Human, 0))
    );
    assert_eq!(
        parse_global_message_format(Some("check"), None),
        Ok((CliMessageFormat::Human, 0))
    );
    assert_eq!(
        parse_global_message_format(Some("--message-format=human"), Some("check")),
        Ok((CliMessageFormat::Human, 1))
    );
    assert_eq!(
        parse_global_message_format(Some("--message-format=json"), Some("build")),
        Ok((CliMessageFormat::Json, 1))
    );
    assert_eq!(
        parse_global_message_format(Some("--message-format"), None),
        Err(GlobalOptionError::MissingValue)
    );
    assert_eq!(
        parse_global_message_format(Some("--message-format=yaml"), None),
        Err(GlobalOptionError::UnknownFormat)
    );
    assert_eq!(
        parse_global_message_format(
            Some("--message-format=json"),
            Some("--message-format=human")
        ),
        Err(GlobalOptionError::DuplicateOption)
    );
}

#[test]
fn help_and_exit_code_match_contract() {
    assert!(is_help_command("help"));
    assert!(is_help_command("--help"));
    assert!(is_help_command("-h"));
    assert!(!is_help_command("run"));

    assert_eq!(exit_code_after_io(true, true, 0), 0);
    assert_eq!(exit_code_after_io(true, true, 1), 1);
    assert_eq!(exit_code_after_io(false, true, 0), 2);
    assert_eq!(exit_code_after_io(true, false, 0), 2);
}

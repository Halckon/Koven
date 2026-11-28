use super::kernel::{
    EofDiagnosticKind, InterpolationBraceAction, LexerModeTag, StringEscapeAction,
    char_literal_sets_terminal_eof, classify_string_escape, eof_mode_diagnostic,
    interpolation_close_brace_action, is_common_escape, is_string_escape,
    is_valid_char_literal_finish,
};

#[kani::proof]
#[kani::unwind(8)]
fn verify_lexer_mode_stack_alternation_and_eof_len_6() {
    let mut stack = [(LexerModeTag::Normal, 0usize); 7];
    let mut len = 1usize;
    let mut terminal_error_at_eof = false;

    let steps: usize = kani::any();
    kani::assume(steps <= 6);

    let mut step = 0usize;
    while step < steps {
        let top_mode = stack[len - 1].0;
        let top_depth = stack[len - 1].1;
        let op: u8 = kani::any();
        kani::assume(op < 5);

        match top_mode {
            LexerModeTag::Normal => {
                if op == 0 {
                    stack[len] = (LexerModeTag::String, 0);
                    len += 1;
                } else if op == 1 {
                    terminal_error_at_eof = true;
                }
            }
            LexerModeTag::String => match op {
                0 => {
                    len -= 1;
                }
                1 => {
                    stack[len] = (LexerModeTag::Interpolation, 0);
                    len += 1;
                }
                2 => {
                    len -= 1;
                    terminal_error_at_eof = true;
                }
                _ => {}
            },
            LexerModeTag::Interpolation => match op {
                0 => {
                    stack[len] = (LexerModeTag::String, 0);
                    len += 1;
                }
                1 => {
                    if let Some(next_depth) = top_depth.checked_add(1) {
                        stack[len - 1].1 = next_depth;
                    }
                }
                2 => match interpolation_close_brace_action(top_depth) {
                    InterpolationBraceAction::CloseInterpolation => {
                        assert_eq!(top_depth, 0);
                        len -= 1;
                    }
                    InterpolationBraceAction::DecrementBrace(next_depth) => {
                        assert_eq!(next_depth + 1, top_depth);
                        stack[len - 1].1 = next_depth;
                    }
                },
                _ => {}
            },
        }
        step += 1;
    }

    assert!(len >= 1);
    assert_eq!(stack[0].0, LexerModeTag::Normal);
    let mut i = 1usize;
    while i < len {
        let prev = stack[i - 1].0;
        let curr = stack[i].0;
        assert_ne!(curr, LexerModeTag::Normal);
        match curr {
            LexerModeTag::String => {
                assert!(matches!(
                    prev,
                    LexerModeTag::Normal | LexerModeTag::Interpolation
                ));
            }
            LexerModeTag::Interpolation => {
                assert_eq!(prev, LexerModeTag::String);
            }
            LexerModeTag::Normal => unreachable!(),
        }
        i += 1;
    }

    let final_mode = stack[len - 1].0;
    let eof_diag = eof_mode_diagnostic(final_mode, terminal_error_at_eof);
    if terminal_error_at_eof {
        assert_eq!(eof_diag, None);
    } else {
        match final_mode {
            LexerModeTag::Normal => assert_eq!(eof_diag, None),
            LexerModeTag::String => {
                assert_eq!(eof_diag, Some(EofDiagnosticKind::UnterminatedString));
            }
            LexerModeTag::Interpolation => {
                assert_eq!(eof_diag, Some(EofDiagnosticKind::UnterminatedInterpolation));
            }
        }
    }
}

#[kani::proof]
fn verify_escape_classification_and_superset_exhaustive() {
    let ch: char = kani::any();
    let expected_common = matches!(ch, '\\' | '\'' | '"' | 'n' | 'r' | 't' | '0');
    let expected_string = expected_common || ch == '$';

    assert_eq!(is_common_escape(ch), expected_common);
    assert_eq!(is_string_escape(ch), expected_string);
    if is_common_escape(ch) {
        assert!(is_string_escape(ch));
    }
    if is_string_escape(ch) && !is_common_escape(ch) {
        assert_eq!(ch, '$');
    }

    let opt: Option<char> = if kani::any() { Some(ch) } else { None };
    let action = classify_string_escape(opt);
    match opt {
        None => assert_eq!(action, StringEscapeAction::TerminalAtEof),
        Some('\r' | '\n') => assert_eq!(action, StringEscapeAction::TerminateOnNewline),
        Some(_) if expected_string => assert_eq!(action, StringEscapeAction::ValidEscape),
        Some(_) => assert_eq!(action, StringEscapeAction::InvalidInPlace),
    }
}

#[kani::proof]
fn verify_char_literal_finish_and_eof_diagnostic_exhaustive() {
    let closed: bool = kani::any();
    let valid: bool = kani::any();
    let scalar_count: usize = kani::any();
    let at_eof: bool = kani::any();

    assert_eq!(
        is_valid_char_literal_finish(closed, valid, scalar_count),
        closed && valid && scalar_count == 1
    );
    assert_eq!(
        char_literal_sets_terminal_eof(closed, at_eof),
        !closed && at_eof
    );

    let depth: usize = kani::any();
    match interpolation_close_brace_action(depth) {
        InterpolationBraceAction::CloseInterpolation => assert_eq!(depth, 0),
        InterpolationBraceAction::DecrementBrace(next) => {
            assert!(depth > 0);
            assert_eq!(next + 1, depth);
        }
    }
}

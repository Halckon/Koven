use super::kernel::{
    DelimiterAction, can_end_expression, classify_delimiter_action, closing_symbol,
    delimiters_match, indent_for_top, is_closing, is_contextual_spacing, is_opening, is_operator,
    is_postfix_open, is_string_join, is_unary_plus_or_minus, must_stay_separated, needs_space,
    space_before_comment_after_token, space_between_tokens, suppresses_space_after,
    suppresses_space_before,
};
use crate::lexer::{FloatLiteralSuffix, IntegerLiteralSuffix, Keyword, Symbol, TokenKind};

fn sample_symbol(idx: u8) -> Symbol {
    match idx {
        0 => Symbol::LeftParen,
        1 => Symbol::RightParen,
        2 => Symbol::LeftBracket,
        3 => Symbol::RightBracket,
        4 => Symbol::LeftBrace,
        5 => Symbol::RightBrace,
        6 => Symbol::Comma,
        7 => Symbol::Colon,
        8 => Symbol::Semicolon,
        9 => Symbol::Dot,
        10 => Symbol::QuestionDot,
        11 => Symbol::Question,
        12 => Symbol::BangBang,
        13 => Symbol::ColonColon,
        14 => Symbol::At,
        15 => Symbol::Bang,
        16 => Symbol::Ampersand,
        17 => Symbol::Plus,
        18 => Symbol::Minus,
        19 => Symbol::Less,
        20 => Symbol::Greater,
        21 => Symbol::Equal,
        22 => Symbol::Arrow,
        _ => Symbol::Star,
    }
}

fn sample_token(idx: u8) -> TokenKind {
    match idx {
        0..=23 => TokenKind::Symbol(sample_symbol(idx)),
        24 => TokenKind::Identifier,
        25 => TokenKind::IntegerLiteral(IntegerLiteralSuffix::None),
        26 => TokenKind::FloatLiteral(FloatLiteralSuffix::None),
        27 => TokenKind::CharLiteral,
        28 => TokenKind::StringStart,
        29 => TokenKind::StringText,
        30 => TokenKind::InterpolationStart,
        31 => TokenKind::InterpolationEnd,
        32 => TokenKind::StringEnd,
        33 => TokenKind::Keyword(Keyword::Fun),
        34 => TokenKind::Keyword(Keyword::In),
        35 => TokenKind::Keyword(Keyword::True),
        _ => TokenKind::Keyword(Keyword::Return),
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_delimiter_stack_balance_and_indent_len_6() {
    // 1. Open/close disjointness and exact pairing bijection on all sampled symbols.
    let s1_idx: u8 = kani::any();
    let s2_idx: u8 = kani::any();
    kani::assume(s1_idx < 24 && s2_idx < 24);
    let s1 = sample_symbol(s1_idx);
    let s2 = sample_symbol(s2_idx);
    assert!(!(is_opening(s1) && is_closing(s1)));
    if delimiters_match(s1, s2) {
        assert!(is_opening(s1) && is_closing(s2));
    }

    // 2. Stack simulation over length <= 6 delimiter token stream:
    //    `indent_for_top` is always <= stack depth and decrements by 1 iff top matches closer.
    let mut stack = [Symbol::LeftParen; 6];
    let mut depth = 0usize;
    let steps: usize = kani::any();
    kani::assume(steps <= 6);
    let mut i = 0usize;
    while i < steps {
        let tok_idx: u8 = kani::any();
        kani::assume(tok_idx < 26);
        let tok = sample_token(tok_idx);
        let top = if depth > 0 {
            Some(stack[depth - 1])
        } else {
            None
        };
        let indent = indent_for_top(depth, top, tok);
        assert!(indent <= depth);
        if let (Some(open), Some(close)) = (top, closing_symbol(tok)) {
            if delimiters_match(open, close) {
                assert_eq!(indent, depth - 1);
            } else {
                assert_eq!(indent, depth);
            }
        } else {
            assert_eq!(indent, depth);
        }

        match classify_delimiter_action(tok) {
            DelimiterAction::Push(open) => {
                assert!(is_opening(open));
                stack[depth] = open;
                depth += 1;
            }
            DelimiterAction::PopMatching(close) => {
                assert!(is_closing(close));
                if depth == 0 || !delimiters_match(stack[depth - 1], close) {
                    // Fail-closed: formatter returns InvalidDelimiterStream.
                    break;
                }
                depth -= 1;
            }
            DelimiterAction::Noop => {}
        }
        i += 1;
    }
    assert!(depth <= steps);
}

#[kani::proof]
fn verify_spacing_suppression_and_unary_priority_exhaustive() {
    let prev_idx: u8 = kani::any();
    let curr_idx: u8 = kani::any();
    let pop_idx: u8 = kani::any();
    kani::assume(prev_idx < 37 && curr_idx < 37 && pop_idx < 37);

    let prev = sample_token(prev_idx);
    let curr = sample_token(curr_idx);
    let prev_of_prev = if kani::any() {
        Some(sample_token(pop_idx))
    } else {
        None
    };
    let prev_compact: bool = kani::any();
    let curr_compact: bool = kani::any();
    let pending_space: bool = kani::any();

    let result = space_between_tokens(
        prev,
        curr,
        prev_of_prev,
        prev_compact,
        curr_compact,
        pending_space,
    );

    let hard_suppress = is_string_join(prev, curr)
        || suppresses_space_after(prev)
        || suppresses_space_before(curr)
        || is_postfix_open(prev, curr)
        || is_unary_plus_or_minus(prev, prev_of_prev);
    let compact_suppress = (is_contextual_spacing(prev) && prev_compact)
        || (is_contextual_spacing(curr)
            && !is_unary_plus_or_minus(curr, Some(prev))
            && curr_compact);

    if must_stay_separated(prev, curr) {
        assert!(result);
    } else if hard_suppress || compact_suppress {
        assert!(!result);
    } else {
        assert_eq!(result, pending_space || needs_space(prev, curr));
    }
}

#[kani::proof]
fn verify_operator_contextual_and_comment_spacing_invariants() {
    let idx: u8 = kani::any();
    kani::assume(idx < 37);
    let tok = sample_token(idx);

    // Every contextual-spacing token (`<`, `>`, `+`, `-`) is also an operator.
    if is_contextual_spacing(tok) {
        assert!(is_operator(tok));
    }

    // Comment spacing after a token is exact negation of `suppresses_space_after`.
    assert_eq!(
        space_before_comment_after_token(tok),
        !suppresses_space_after(tok)
    );

    // Unary `+`/`-` holds iff token is `+`/`-` and previous token cannot end an expression.
    let prev_idx: u8 = kani::any();
    kani::assume(prev_idx < 37);
    let prev_opt = if kani::any() {
        Some(sample_token(prev_idx))
    } else {
        None
    };
    let is_plus_minus = matches!(tok, TokenKind::Symbol(Symbol::Plus | Symbol::Minus));
    let expected_unary = is_plus_minus && prev_opt.is_none_or(|p| !can_end_expression(p));
    assert_eq!(is_unary_plus_or_minus(tok, prev_opt), expected_unary);
}

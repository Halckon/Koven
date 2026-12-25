//! Shared zero-allocation pure kernels for conservative formatter delimiter stack matching,
//! indentation computation, and horizontal token spacing rules (`SPEC-0534`).

use crate::lexer::{Keyword, Symbol, TokenKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DelimiterAction {
    Push(Symbol),
    PopMatching(Symbol),
    Noop,
}

pub(super) const fn is_opening(symbol: Symbol) -> bool {
    matches!(
        symbol,
        Symbol::LeftParen | Symbol::LeftBracket | Symbol::LeftBrace
    )
}

pub(super) const fn is_closing(symbol: Symbol) -> bool {
    matches!(
        symbol,
        Symbol::RightParen | Symbol::RightBracket | Symbol::RightBrace
    )
}

pub(super) const fn delimiters_match(opening: Symbol, closing: Symbol) -> bool {
    matches!(
        (opening, closing),
        (Symbol::LeftParen, Symbol::RightParen)
            | (Symbol::LeftBracket, Symbol::RightBracket)
            | (Symbol::LeftBrace, Symbol::RightBrace)
    )
}

pub(super) const fn closing_symbol(kind: TokenKind) -> Option<Symbol> {
    let TokenKind::Symbol(
        symbol @ (Symbol::RightParen | Symbol::RightBracket | Symbol::RightBrace),
    ) = kind
    else {
        return None;
    };
    Some(symbol)
}

pub(super) const fn classify_delimiter_action(kind: TokenKind) -> DelimiterAction {
    let TokenKind::Symbol(symbol) = kind else {
        return DelimiterAction::Noop;
    };
    if is_opening(symbol) {
        DelimiterAction::Push(symbol)
    } else if is_closing(symbol) {
        DelimiterAction::PopMatching(symbol)
    } else {
        DelimiterAction::Noop
    }
}

pub(super) const fn indent_for_top(depth: usize, top: Option<Symbol>, kind: TokenKind) -> usize {
    let Some(closing) = closing_symbol(kind) else {
        return depth;
    };
    match top {
        Some(opening) if delimiters_match(opening, closing) => depth.saturating_sub(1),
        _ => depth,
    }
}

pub(super) const fn suppresses_space_before(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::StringText
            | TokenKind::InterpolationStart
            | TokenKind::InterpolationEnd
            | TokenKind::StringEnd
            | TokenKind::Symbol(
                Symbol::RightParen
                    | Symbol::RightBracket
                    | Symbol::RightBrace
                    | Symbol::Comma
                    | Symbol::Colon
                    | Symbol::Semicolon
                    | Symbol::Dot
                    | Symbol::QuestionDot
                    | Symbol::Question
                    | Symbol::BangBang
                    | Symbol::ColonColon
            )
    )
}

pub(super) const fn suppresses_space_after(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::StringStart
            | TokenKind::StringText
            | TokenKind::InterpolationStart
            | TokenKind::InterpolationEnd
            | TokenKind::Symbol(
                Symbol::LeftParen
                    | Symbol::LeftBracket
                    | Symbol::LeftBrace
                    | Symbol::At
                    | Symbol::Dot
                    | Symbol::QuestionDot
                    | Symbol::ColonColon
                    | Symbol::Bang
                    | Symbol::Ampersand
            )
    )
}

pub(super) const fn is_string_join(previous: TokenKind, current: TokenKind) -> bool {
    matches!(
        (previous, current),
        (
            TokenKind::StringStart | TokenKind::StringText | TokenKind::InterpolationEnd,
            TokenKind::StringText | TokenKind::InterpolationStart | TokenKind::StringEnd
        ) | (TokenKind::InterpolationStart, TokenKind::InterpolationEnd)
    )
}

pub(super) const fn can_end_expression(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Identifier
            | TokenKind::IntegerLiteral(_)
            | TokenKind::FloatLiteral(_)
            | TokenKind::CharLiteral
            | TokenKind::StringEnd
            | TokenKind::Keyword(
                Keyword::False | Keyword::Null | Keyword::Super | Keyword::This | Keyword::True
            )
            | TokenKind::Symbol(
                Symbol::RightParen
                    | Symbol::RightBracket
                    | Symbol::RightBrace
                    | Symbol::Question
                    | Symbol::BangBang
            )
    )
}

pub(super) const fn is_postfix_open(previous: TokenKind, current: TokenKind) -> bool {
    matches!(
        current,
        TokenKind::Symbol(Symbol::LeftParen | Symbol::LeftBracket)
    ) && can_end_expression(previous)
}

pub(super) const fn is_word_like(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Identifier
            | TokenKind::IntegerLiteral(_)
            | TokenKind::FloatLiteral(_)
            | TokenKind::CharLiteral
            | TokenKind::StringStart
            | TokenKind::StringEnd
            | TokenKind::Keyword(_)
            | TokenKind::ReservedWord(_)
    )
}

pub(super) const fn is_operator(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Symbol(
            Symbol::QuestionColon
                | Symbol::Arrow
                | Symbol::Star
                | Symbol::Slash
                | Symbol::Percent
                | Symbol::Plus
                | Symbol::Minus
                | Symbol::DotDot
                | Symbol::DotDotLess
                | Symbol::Less
                | Symbol::Greater
                | Symbol::LessEqual
                | Symbol::GreaterEqual
                | Symbol::EqualEqual
                | Symbol::BangEqual
                | Symbol::AndAnd
                | Symbol::OrOr
                | Symbol::PlusEqual
                | Symbol::MinusEqual
                | Symbol::StarEqual
                | Symbol::SlashEqual
                | Symbol::PercentEqual
                | Symbol::Equal
        ) | TokenKind::Keyword(Keyword::In | Keyword::Is | Keyword::As)
    )
}

pub(super) const fn is_contextual_spacing(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Symbol(Symbol::Less | Symbol::Greater | Symbol::Plus | Symbol::Minus)
    )
}

pub(super) const fn is_unary_plus_or_minus(kind: TokenKind, previous: Option<TokenKind>) -> bool {
    if !matches!(kind, TokenKind::Symbol(Symbol::Plus | Symbol::Minus)) {
        return false;
    }
    match previous {
        Some(prev) => !can_end_expression(prev),
        None => true,
    }
}

pub(super) const fn needs_space(previous: TokenKind, current: TokenKind) -> bool {
    if matches!(
        previous,
        TokenKind::Symbol(Symbol::Comma | Symbol::Colon | Symbol::Semicolon)
    ) {
        return true;
    }
    if is_operator(previous) || is_operator(current) {
        return true;
    }
    is_word_like(previous) && is_word_like(current)
}

pub(super) const fn space_before_comment_after_token(kind: TokenKind) -> bool {
    !suppresses_space_after(kind)
}

/// 两个独立 token 直接相邻时，会被 Lexer 合成更长 token（`!!`、`?.`、`?:`），或被 Parser
/// 当作 unsupported 组合（`++`、`--`）。合法源码中它们之间必有空白，格式化不得删除。
pub(super) const fn must_stay_separated(previous: TokenKind, current: TokenKind) -> bool {
    matches!(
        (previous, current),
        (
            TokenKind::Symbol(Symbol::Bang),
            TokenKind::Symbol(Symbol::Bang)
        ) | (
            TokenKind::Symbol(Symbol::Plus),
            TokenKind::Symbol(Symbol::Plus)
        ) | (
            TokenKind::Symbol(Symbol::Minus),
            TokenKind::Symbol(Symbol::Minus)
        ) | (
            TokenKind::Symbol(Symbol::Question),
            TokenKind::Symbol(Symbol::Dot | Symbol::Colon | Symbol::ColonColon)
        )
    )
}

pub(super) const fn space_between_tokens(
    previous: TokenKind,
    current: TokenKind,
    prev_of_prev: Option<TokenKind>,
    prev_compact: bool,
    curr_compact: bool,
    pending_horizontal_space: bool,
) -> bool {
    if must_stay_separated(previous, current) {
        return true;
    }

    if is_string_join(previous, current)
        || suppresses_space_after(previous)
        || suppresses_space_before(current)
        || is_postfix_open(previous, current)
    {
        return false;
    }

    if is_unary_plus_or_minus(previous, prev_of_prev) {
        return false;
    }

    if (is_contextual_spacing(previous) && prev_compact)
        || (is_contextual_spacing(current)
            && !is_unary_plus_or_minus(current, Some(previous))
            && curr_compact)
    {
        return false;
    }

    pending_horizontal_space || needs_space(previous, current)
}

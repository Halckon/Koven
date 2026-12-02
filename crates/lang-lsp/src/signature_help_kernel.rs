//! `signature_help` 共享纯内核：反向定界符深度扫描、未闭合括号恢复计数与调用/具名实参 token 判定。
//!
//! 本模块仅包含零堆分配纯函数，供 `signature_help.rs` 生产路径、单元测试与 Kani 有界验证共享。

use lang_frontend::lexer::{LexemeKind, Symbol, TokenKind};

/// 反向扫描调用表达式时的定界符与逗号分类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SignatureScanToken {
    RightParen,
    LeftParen,
    RightBracket,
    LeftBracket,
    RightBrace,
    LeftBrace,
    Comma,
    Other,
}

/// 反向扫描状态：嵌套括号深度与顶层逗号计数。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SignatureScanState {
    pub(crate) paren_depth: usize,
    pub(crate) bracket_depth: usize,
    pub(crate) brace_depth: usize,
    pub(crate) comma_count: u32,
}

impl SignatureScanState {
    /// 是否处于最内层待匹配 `(` 的顶层（三类括号嵌套深度均为 0）。
    #[inline]
    pub(crate) const fn is_top_level(&self) -> bool {
        self.paren_depth == 0 && self.bracket_depth == 0 && self.brace_depth == 0
    }
}

/// 反向扫描单步结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SignatureScanOutcome {
    /// 命中当前光标所在最内层未闭合 `(`。
    FoundOpenParen,
    /// 命中顶层实参分隔逗号（`state.comma_count` 已加 1）。
    TopLevelComma,
    /// 继续向左扫描。
    Continue,
}

/// 将词法 `LexemeKind` 映射为反向扫描 token 类别。
#[inline]
pub(crate) const fn classify_signature_scan_token(kind: LexemeKind) -> SignatureScanToken {
    match kind {
        LexemeKind::Token(TokenKind::Symbol(Symbol::RightParen)) => SignatureScanToken::RightParen,
        LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)) => SignatureScanToken::LeftParen,
        LexemeKind::Token(TokenKind::Symbol(Symbol::RightBracket)) => {
            SignatureScanToken::RightBracket
        }
        LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBracket)) => {
            SignatureScanToken::LeftBracket
        }
        LexemeKind::Token(TokenKind::Symbol(Symbol::RightBrace)) => SignatureScanToken::RightBrace,
        LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace)) => SignatureScanToken::LeftBrace,
        LexemeKind::Token(TokenKind::Symbol(Symbol::Comma)) => SignatureScanToken::Comma,
        _ => SignatureScanToken::Other,
    }
}

/// 执行一步反向扫描状态转移。
#[inline]
pub(crate) fn step_signature_scan(
    state: &mut SignatureScanState,
    token: SignatureScanToken,
) -> SignatureScanOutcome {
    match token {
        SignatureScanToken::RightParen => {
            state.paren_depth += 1;
            SignatureScanOutcome::Continue
        }
        SignatureScanToken::LeftParen => {
            if state.is_top_level() {
                SignatureScanOutcome::FoundOpenParen
            } else {
                state.paren_depth = state.paren_depth.saturating_sub(1);
                SignatureScanOutcome::Continue
            }
        }
        SignatureScanToken::RightBracket => {
            state.bracket_depth += 1;
            SignatureScanOutcome::Continue
        }
        SignatureScanToken::LeftBracket => {
            state.bracket_depth = state.bracket_depth.saturating_sub(1);
            SignatureScanOutcome::Continue
        }
        SignatureScanToken::RightBrace => {
            state.brace_depth += 1;
            SignatureScanOutcome::Continue
        }
        SignatureScanToken::LeftBrace => {
            state.brace_depth = state.brace_depth.saturating_sub(1);
            SignatureScanOutcome::Continue
        }
        SignatureScanToken::Comma if state.is_top_level() => {
            state.comma_count += 1;
            SignatureScanOutcome::TopLevelComma
        }
        SignatureScanToken::Comma | SignatureScanToken::Other => SignatureScanOutcome::Continue,
    }
}

/// Pass 3 恢复中统计未闭合 `(` 数量的 token 分类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ParenStepKind {
    LeftParen,
    RightParen,
    Other,
}

#[inline]
pub(crate) const fn classify_paren_step(kind: LexemeKind) -> ParenStepKind {
    match kind {
        LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)) => ParenStepKind::LeftParen,
        LexemeKind::Token(TokenKind::Symbol(Symbol::RightParen)) => ParenStepKind::RightParen,
        _ => ParenStepKind::Other,
    }
}

/// 单步更新未闭合 `(` 计数（右括号在 0 处饱和）。
#[inline]
pub(crate) const fn unclosed_paren_step(unclosed: usize, kind: ParenStepKind) -> usize {
    match kind {
        ParenStepKind::LeftParen => unclosed + 1,
        ParenStepKind::RightParen => unclosed.saturating_sub(1),
        ParenStepKind::Other => unclosed,
    }
}

/// 判断 token 是否为成员/安全调用分隔符（`.` 或 `?.`）。
#[inline]
pub(crate) const fn is_dot_call_separator(kind: LexemeKind) -> bool {
    matches!(
        kind,
        LexemeKind::Token(TokenKind::Symbol(Symbol::Dot | Symbol::QuestionDot))
    )
}

/// 判断实参前两个 token 是否构成具名实参前缀 `ident =`。
#[inline]
pub(crate) const fn is_named_argument_prefix(first: LexemeKind, second: LexemeKind) -> bool {
    matches!(first, LexemeKind::Token(TokenKind::Identifier))
        && matches!(second, LexemeKind::Token(TokenKind::Symbol(Symbol::Equal)))
}

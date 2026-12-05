//! `scope_query` 共享纯内核：空白替换边界校验、表达式最佳候选序、偏移包含判断与泛型尖括号反向步进。
//!
//! 本模块仅包含零堆分配纯函数，供 `scope_query.rs` 生产路径、单元测试与 Kani 有界验证共享。

use lang_frontend::{
    lexer::{LexemeKind, Symbol, TokenKind},
    name_resolution::SymbolKind as FrontSymbolKind,
};

/// 校验 `[start..end]` 在 `text_len` 内的切片边界。
#[inline]
pub(crate) const fn replace_span_bounds_valid(start: usize, end: usize, text_len: usize) -> bool {
    start <= end && end <= text_len
}

/// 闭区间偏移包含判断（用于名义类型声明与作用域范围检查）。
#[inline]
pub(crate) const fn span_contains_offset(start: usize, end: usize, offset: usize) -> bool {
    start <= offset && offset <= end
}

/// `expression_type_ending_at` 候选比较：`exact_start` 严格优先，其次严格更长 `len`。
#[inline]
pub(crate) const fn should_replace_best_expr(
    best: Option<(bool, usize)>,
    exact_start: bool,
    len: usize,
) -> bool {
    match best {
        None => true,
        Some((best_exact, best_len)) => {
            (exact_start && !best_exact) || (exact_start == best_exact && len > best_len)
        }
    }
}

/// 泛型尖括号反向扫描中的 token 分类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AngleScanToken {
    Greater,
    Less,
    AllowedInner,
    Disallowed,
}

#[inline]
pub(crate) const fn classify_angle_scan_token(kind: LexemeKind) -> AngleScanToken {
    match kind {
        LexemeKind::Token(TokenKind::Symbol(Symbol::Greater)) => AngleScanToken::Greater,
        LexemeKind::Token(TokenKind::Symbol(Symbol::Less)) => AngleScanToken::Less,
        LexemeKind::Token(TokenKind::Identifier)
        | LexemeKind::Token(TokenKind::Keyword(_))
        | LexemeKind::Token(TokenKind::Symbol(
            Symbol::Comma
            | Symbol::Dot
            | Symbol::Question
            | Symbol::LeftParen
            | Symbol::RightParen
            | Symbol::Arrow
            | Symbol::Ampersand,
        )) => AngleScanToken::AllowedInner,
        _ => AngleScanToken::Disallowed,
    }
}

/// 在 `depth > 0` 下执行一步泛型尖括号反向扫描；遇非法 token 返回 `None`。
#[inline]
pub(crate) const fn step_angle_brackets_backwards(
    depth: usize,
    tok: AngleScanToken,
) -> Option<usize> {
    match tok {
        AngleScanToken::Greater => Some(depth + 1),
        AngleScanToken::Less => Some(depth.saturating_sub(1)),
        AngleScanToken::AllowedInner => Some(depth),
        AngleScanToken::Disallowed => None,
    }
}

/// 判断局部符号种类是否应在 `local_symbols_in_scope` 中向补全/签名查询暴露。
#[inline]
pub(crate) const fn is_visible_local_symbol_kind(kind: FrontSymbolKind) -> bool {
    matches!(
        kind,
        FrontSymbolKind::Variable
            | FrontSymbolKind::ValueParameter
            | FrontSymbolKind::ForBinding
            | FrontSymbolKind::LambdaParameter
            | FrontSymbolKind::DestructuringBinding
            | FrontSymbolKind::Constant
            | FrontSymbolKind::TypeParameter
    )
}

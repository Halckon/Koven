//! `ide_features` 共享纯内核：Inlay Hint 范围包含、类型格式化深度截断与声明头扫描状态机。
//!
//! 本模块仅包含零堆分配纯函数，供 `ide_features.rs` 生产路径、单元测试与 Kani 有界验证共享。

use lang_frontend::name_resolution::SymbolKind;

/// 判断 `(pos_line, pos_char)` 是否落在闭区间 `[start, end]` 内。
#[inline]
pub(crate) const fn position_in_range_coords(
    pos: (u32, u32),
    start: (u32, u32),
    end: (u32, u32),
) -> bool {
    let ge_start = pos.0 > start.0 || (pos.0 == start.0 && pos.1 >= start.1);
    let le_end = pos.0 < end.0 || (pos.0 == end.0 && pos.1 <= end.1);
    ge_start && le_end
}

/// 递归格式化类型时的最大嵌套深度守卫（`depth > 16` 截断为 `...`）。
#[inline]
pub(crate) const fn type_format_depth_exceeded(depth: usize) -> bool {
    depth > 16
}

/// 判断局部符号种类是否应产出推断类型 Inlay Hint。
#[inline]
pub(crate) const fn is_inlay_hint_symbol_kind(kind: SymbolKind) -> bool {
    matches!(
        kind,
        SymbolKind::Variable
            | SymbolKind::Constant
            | SymbolKind::ForBinding
            | SymbolKind::LambdaParameter
            | SymbolKind::DestructuringBinding
    )
}

/// `extract_declaration_header` 扫描状态。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DeclHeaderScanState {
    pub(crate) paren: usize,
    pub(crate) angle: usize,
    pub(crate) is_value_decl: bool,
    pub(crate) seen_decl_kw: bool,
}

impl DeclHeaderScanState {
    #[inline]
    pub(crate) const fn at_top_level(&self) -> bool {
        self.paren == 0 && self.angle == 0
    }
}

/// `extract_declaration_header` 中的词法分类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeclHeaderToken {
    ValueDeclKw,
    CallableOrTypeDeclKw,
    LeftParen,
    RightParen,
    Less,
    Greater,
    LeftBrace,
    Equal,
    Semicolon,
    NewlineTrivia,
    Other,
}

/// 单步推进声明头扫描；返回 `true` 表示当前 token 起点即为声明头截止位置。
#[inline]
pub(crate) fn step_decl_header_scan(state: &mut DeclHeaderScanState, tok: DeclHeaderToken) -> bool {
    match tok {
        DeclHeaderToken::ValueDeclKw if !state.seen_decl_kw => {
            state.is_value_decl = true;
            state.seen_decl_kw = true;
            false
        }
        DeclHeaderToken::CallableOrTypeDeclKw if !state.seen_decl_kw => {
            state.seen_decl_kw = true;
            false
        }
        DeclHeaderToken::LeftParen => {
            state.paren += 1;
            false
        }
        DeclHeaderToken::RightParen => {
            state.paren = state.paren.saturating_sub(1);
            false
        }
        DeclHeaderToken::Less => {
            state.angle += 1;
            false
        }
        DeclHeaderToken::Greater => {
            state.angle = state.angle.saturating_sub(1);
            false
        }
        DeclHeaderToken::LeftBrace if state.at_top_level() => true,
        DeclHeaderToken::Equal if !state.is_value_decl && state.at_top_level() => true,
        DeclHeaderToken::Semicolon if state.at_top_level() => true,
        DeclHeaderToken::NewlineTrivia if state.is_value_decl && state.at_top_level() => true,
        _ => false,
    }
}

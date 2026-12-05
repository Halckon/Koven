//! F6 Slice 66 共享纯内核：`lang-lsp/semantic_tokens` 的增量 delta 编码、差异窗口缩放与符号分类。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，无溢出 panic。

use lang_frontend::{name_resolution::SymbolKind as FrontSymbolKind, type_checking::NominalKind};

pub(crate) const TT_CLASS: u32 = 1;
pub(crate) const TT_INTERFACE: u32 = 2;
pub(crate) const TT_ENUM: u32 = 3;
pub(crate) const TT_ENUM_MEMBER: u32 = 4;
pub(crate) const TT_TYPE_PARAMETER: u32 = 5;
pub(crate) const TT_PROPERTY: u32 = 8;
pub(crate) const TT_PARAMETER: u32 = 9;
pub(crate) const TT_VARIABLE: u32 = 10;

pub(crate) const MOD_READONLY: u32 = 1 << 1;
pub(crate) const MOD_STATIC: u32 = 1 << 3;

/// 对按 `(line, col)` 单调递增排列的语义 token 执行单步 delta 编码，跳过空长度或同行重叠 span。
#[inline]
pub(crate) const fn delta_encode_step(
    prev: Option<(u32, u32, u32)>,
    line: u32,
    col: u32,
    length: u32,
) -> Option<(u32, u32, (u32, u32, u32))> {
    if length == 0 {
        return None;
    }
    let Some(new_end) = col.checked_add(length) else {
        return None;
    };
    match prev {
        Some((prev_line, prev_col, prev_end)) => {
            if line < prev_line {
                return None;
            }
            if line == prev_line {
                if col < prev_end || col < prev_col {
                    return None;
                }
                Some((0, col - prev_col, (line, col, new_end)))
            } else {
                Some((line - prev_line, col, (line, col, new_end)))
            }
        }
        None => Some((line, col, (line, col, new_end))),
    }
}

/// 根据公共前缀/后缀长度计算 `SemanticTokensEdit` 的 u32 槽位起点、删除槽位数与插入切片范围 `[insert_start, insert_end)`。
#[inline]
pub(crate) const fn diff_token_window(
    prev_len: usize,
    next_len: usize,
    prefix: usize,
    suffix: usize,
) -> Option<(usize, usize, usize, usize)> {
    if prefix > prev_len || prefix > next_len {
        return None;
    }
    let prev_rem = prev_len - prefix;
    let next_rem = next_len - prefix;
    if suffix > prev_rem || suffix > next_rem {
        return None;
    }
    let delete_tokens = prev_rem - suffix;
    let Some(start_slot) = prefix.checked_mul(5) else {
        return None;
    };
    let Some(delete_slots) = delete_tokens.checked_mul(5) else {
        return None;
    };
    Some((start_slot, delete_slots, prefix, next_len - suffix))
}

/// `NominalKind` 到语义高亮 token type 的纯投影。
#[inline]
pub(crate) const fn nominal_kind_token_type(kind: NominalKind) -> u32 {
    match kind {
        NominalKind::Interface => TT_INTERFACE,
        NominalKind::EnumClass => TT_ENUM,
        NominalKind::Class | NominalKind::ValueClass | NominalKind::Object => TT_CLASS,
    }
}

/// 局部符号种类与可变性到 `(token_type, modifiers)` 的纯分类。
#[inline]
pub(crate) const fn local_symbol_token_class(
    kind: FrontSymbolKind,
    is_mutable: bool,
) -> Option<(u32, u32)> {
    match kind {
        FrontSymbolKind::ValueParameter | FrontSymbolKind::LambdaParameter => {
            Some((TT_PARAMETER, 0))
        }
        FrontSymbolKind::TypeParameter => Some((TT_TYPE_PARAMETER, 0)),
        FrontSymbolKind::ForBinding
        | FrontSymbolKind::DestructuringBinding
        | FrontSymbolKind::Constant => Some((TT_VARIABLE, MOD_READONLY)),
        FrontSymbolKind::Variable => {
            let m = if is_mutable { 0 } else { MOD_READONLY };
            Some((TT_VARIABLE, m))
        }
        FrontSymbolKind::Field => {
            let m = if is_mutable { 0 } else { MOD_READONLY };
            Some((TT_PROPERTY, m))
        }
        FrontSymbolKind::EnumVariant => Some((TT_ENUM_MEMBER, MOD_STATIC)),
        _ => None,
    }
}

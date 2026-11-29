//! F6 Slice 53 共享纯内核：`ownership_checking/element_index` 有符号 `i128` 索引幅值转换与一元符号折叠。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，不改变任何既有行为。

use super::ElementIndexIdentity;

/// 将无符号字面量幅值转换为 `i128`；超过 `i128::MAX` 时返回 `None`。
pub(crate) fn fold_integer_magnitude(magnitude: Option<u128>) -> Option<i128> {
    magnitude.and_then(|value| i128::try_from(value).ok())
}

/// 对已知有符号索引执行受检取反；`i128::MIN` 溢出时返回 `None`。
pub(crate) const fn fold_prefix_minus(operand: Option<i128>) -> Option<i128> {
    match operand {
        Some(value) => value.checked_neg(),
        None => None,
    }
}

/// 一元正号保持已知有符号索引与 `None` 不变。
pub(crate) const fn fold_prefix_plus(operand: Option<i128>) -> Option<i128> {
    operand
}

/// 将可选有符号索引映射为逻辑元素索引身份。
pub(crate) const fn index_identity_from_value(value: Option<i128>) -> ElementIndexIdentity {
    match value {
        Some(v) => ElementIndexIdentity::Known(v),
        None => ElementIndexIdentity::Unknown,
    }
}

/// 对一元 `+`/`-` 前缀应用逻辑索引折叠；`Unknown` 保持吸收。
pub(crate) const fn fold_prefix_identity(
    is_minus: bool,
    operand: ElementIndexIdentity,
) -> ElementIndexIdentity {
    let raw = match operand {
        ElementIndexIdentity::Known(value) => Some(value),
        ElementIndexIdentity::Unknown => None,
    };
    let folded = if is_minus {
        fold_prefix_minus(raw)
    } else {
        fold_prefix_plus(raw)
    };
    index_identity_from_value(folded)
}

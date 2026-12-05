//! 单文件与项目编译单元入口选择多阶段过滤决策纯内核（SPEC-0604）。

/// 单文件入口选择决策。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SingleEntryDecision {
    /// 命中唯一合法入口。
    SelectSingle,
    /// 未找到同名函数候选。
    Missing,
    /// 惯例 `main` 模式下存在同名函数但均不满足进程入口签名。
    InvalidConventionalShape,
    /// 候选不唯一。
    Ambiguous(usize),
}

/// 项目入口选择决策。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectEntryDecision {
    /// 命中唯一合法入口。
    SelectSingle,
    /// 目标包或目标声明不存在。
    Missing,
    /// 声明均不可见（`private`）。
    Inaccessible,
    /// 存在可见声明但均不满足带函数体的进程入口签名。
    InvalidShape,
    /// 合法入口候选不唯一。
    Ambiguous(usize),
}

/// 判定单文件入口选择结果。
#[must_use]
pub const fn decide_single_entry(
    is_explicit: bool,
    total_candidates: usize,
    valid_conventional: usize,
) -> SingleEntryDecision {
    if total_candidates == 0 {
        SingleEntryDecision::Missing
    } else if is_explicit {
        if total_candidates == 1 {
            SingleEntryDecision::SelectSingle
        } else {
            SingleEntryDecision::Ambiguous(total_candidates)
        }
    } else if valid_conventional == 0 {
        SingleEntryDecision::InvalidConventionalShape
    } else if valid_conventional == 1 {
        SingleEntryDecision::SelectSingle
    } else {
        SingleEntryDecision::Ambiguous(valid_conventional)
    }
}

/// 判定项目入口选择结果（严格优先级：`Missing > Inaccessible > InvalidShape > Ambiguous > SelectSingle`）。
#[must_use]
pub const fn decide_project_entry(
    package_found: bool,
    total_candidates: usize,
    visible_candidates: usize,
    valid_candidates: usize,
) -> ProjectEntryDecision {
    if !package_found || total_candidates == 0 {
        ProjectEntryDecision::Missing
    } else if visible_candidates == 0 {
        ProjectEntryDecision::Inaccessible
    } else if valid_candidates == 0 {
        ProjectEntryDecision::InvalidShape
    } else if valid_candidates == 1 {
        ProjectEntryDecision::SelectSingle
    } else {
        ProjectEntryDecision::Ambiguous(valid_candidates)
    }
}

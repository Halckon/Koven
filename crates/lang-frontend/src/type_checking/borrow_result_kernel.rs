use super::ParameterMode;

/// 判断当前 callable 的 receiver 模式是否允许作为 borrow return 来源。
#[must_use]
pub(super) const fn receiver_allows_borrow_return(receiver: Option<ParameterMode>) -> bool {
    matches!(receiver, Some(ParameterMode::Borrow | ParameterMode::Inout))
}

/// 遍历形参列表寻找 borrow return 来源时的单步判定。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ParameterBorrowStep {
    /// 当前形参名称不匹配，继续检查后续形参。
    Continue,
    /// 首个同名形参为非 owning，选定其下标。
    Accept(usize),
    /// 首个同名形参为 `own`，立即拒绝。
    RejectOwned,
}

#[must_use]
pub(super) const fn step_parameter_borrow_return(
    index: usize,
    name_matches: bool,
    is_owned: bool,
) -> ParameterBorrowStep {
    if !name_matches {
        ParameterBorrowStep::Continue
    } else if is_owned {
        ParameterBorrowStep::RejectOwned
    } else {
        ParameterBorrowStep::Accept(index)
    }
}

/// 整表扫描形参匹配/所有权标记后的确定性结果。
#[cfg(any(test, kani))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ParameterBorrowDecision {
    Selected(usize),
    OwnedParameter,
    NotFound,
}

#[cfg(any(test, kani))]
#[must_use]
pub(super) fn run_parameter_borrow_return(
    name_matches: &[bool],
    is_owned: &[bool],
) -> ParameterBorrowDecision {
    let len = name_matches.len().min(is_owned.len());
    let mut index = 0;
    while index < len {
        match step_parameter_borrow_return(index, name_matches[index], is_owned[index]) {
            ParameterBorrowStep::Continue => index += 1,
            ParameterBorrowStep::Accept(selected) => {
                return ParameterBorrowDecision::Selected(selected);
            }
            ParameterBorrowStep::RejectOwned => return ParameterBorrowDecision::OwnedParameter,
        }
    }
    ParameterBorrowDecision::NotFound
}

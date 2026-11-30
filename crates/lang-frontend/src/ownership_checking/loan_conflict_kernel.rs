use super::LoanKind;
#[cfg(any(test, kani))]
use crate::type_checking::ParameterMode;

/// 单文件与 compilation-unit 借用检查器共用的 5 类访问种类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LoanAccessKind {
    Read,
    Move,
    Mutation,
    SharedLoan,
    ExclusiveLoan,
}

/// Copyable 值的 Move 访问降级为 Read；其余访问种类保持不变。
#[cfg(any(test, kani))]
#[must_use]
pub(super) const fn effective_access_kind(
    access: LoanAccessKind,
    move_only: bool,
) -> LoanAccessKind {
    match access {
        LoanAccessKind::Move if !move_only => LoanAccessKind::Read,
        other => other,
    }
}

/// 写访问、独占借用与移动操作会触发保留 receiver、迭代源与 nullable view 失效检查。
#[cfg(any(test, kani))]
#[must_use]
pub(super) const fn is_write_or_exclusive_access(access: LoanAccessKind) -> bool {
    matches!(
        access,
        LoanAccessKind::Move | LoanAccessKind::Mutation | LoanAccessKind::ExclusiveLoan
    )
}

/// 借用冲突核心判定矩阵：
/// - `Read` / `SharedLoan` 仅与已激活（非 reserved）的 `Exclusive` loan 冲突；
/// - `Move` / `Mutation` / `ExclusiveLoan` 与任意重叠 loan 冲突。
#[must_use]
pub(super) const fn access_conflicts_with_loan(
    access: LoanAccessKind,
    loan_kind: LoanKind,
    is_reserved_receiver: bool,
) -> bool {
    !(matches!(access, LoanAccessKind::Read | LoanAccessKind::SharedLoan)
        && (matches!(loan_kind, LoanKind::Shared) || is_reserved_receiver))
}

/// 字段根绑定的 inout 能力门控：非字段根恒放行，字段根仅在 `inout` receiver 下放行。
#[cfg(any(test, kani))]
#[must_use]
pub(super) const fn field_root_can_inout(
    is_field: bool,
    receiver_mode: Option<ParameterMode>,
) -> bool {
    !is_field || matches!(receiver_mode, Some(ParameterMode::Inout))
}

/// 访问冲突诊断文案映射。
#[cfg(any(test, kani))]
#[must_use]
pub(super) const fn loan_conflict_message(access: LoanAccessKind) -> &'static str {
    match access {
        LoanAccessKind::Read => "read conflicts with an active exclusive loan",
        LoanAccessKind::Move => "move conflicts with an active loan",
        LoanAccessKind::Mutation => "mutation conflicts with an active loan",
        LoanAccessKind::SharedLoan | LoanAccessKind::ExclusiveLoan => {
            "new loan conflicts with an active loan"
        }
    }
}

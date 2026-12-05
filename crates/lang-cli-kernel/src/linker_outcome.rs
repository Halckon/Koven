//! 链接器取消优先与退出结果判定纯内核（SPEC-0602）。

/// 链接器执行完成后的纯结果决策。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LinkerDecision {
    /// 未取消且链接进程退出成功。
    Ok,
    /// 启动前或执行期观测到取消信号。
    Cancelled(i32),
    /// 未取消但链接进程返回非零退出状态。
    Failed,
}

/// 按严格优先级判定链接结果：`cancelled_before_start > cancelled_after > process_success`。
#[must_use]
pub const fn decide_linker_outcome(
    cancelled_before_start: Option<i32>,
    cancelled_after: Option<i32>,
    process_success: bool,
) -> LinkerDecision {
    if let Some(signal) = cancelled_before_start {
        LinkerDecision::Cancelled(signal)
    } else if let Some(signal) = cancelled_after {
        LinkerDecision::Cancelled(signal)
    } else if process_success {
        LinkerDecision::Ok
    } else {
        LinkerDecision::Failed
    }
}

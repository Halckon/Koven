//! `kovenc run` 取消信号位编码、SIGKILL 升级条件与子进程组回收门禁纯内核。

/// 标记已收到重复取消信号的位掩码（低 16 位保留首个信号编号）。
pub const REPEATED_SIGNAL_FLAG: usize = 1 << 16;

/// 记录一次取消信号：首次取消写入 `signal`，重复取消保留首个信号并置位 `REPEATED_SIGNAL_FLAG`。
#[inline]
pub const fn record_signal_state(current: usize, signal: usize) -> usize {
    if current == 0 {
        signal
    } else {
        current | REPEATED_SIGNAL_FLAG
    }
}

/// 从原子状态字中提取首个取消信号编号（`0` 表示尚未取消）。
#[inline]
pub const fn extract_cancelled_signal(state: usize) -> Option<usize> {
    let sig = state & !REPEATED_SIGNAL_FLAG;
    if sig != 0 { Some(sig) } else { None }
}

/// 判断是否已收到重复取消信号。
#[inline]
pub const fn is_repeated_signal(state: usize) -> bool {
    (state & REPEATED_SIGNAL_FLAG) != 0
}

/// 判断是否应向子进程组升级发送 `SIGKILL`：尚未 kill 且（收到重复信号或超过宽限期）。
#[inline]
pub const fn should_escalate_sigkill(
    already_killed: bool,
    repeated: bool,
    grace_elapsed: bool,
) -> bool {
    !already_killed && (repeated || grace_elapsed)
}

/// 判断是否允许对子进程组 leader 执行 `try_wait` 回收：
/// 必须已读完 stdout/stderr 管道，且在已转发取消信号时必须等待升级 `SIGKILL` 后才回收（防止过早释放 PGID）。
#[inline]
pub const fn can_reap_child(
    stdout_done: bool,
    stderr_done: bool,
    forwarded: bool,
    killed: bool,
) -> bool {
    stdout_done && stderr_done && (!forwarded || killed)
}

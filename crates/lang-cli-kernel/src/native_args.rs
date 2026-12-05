//! `kovenc build` / `kovenc run` 单文件退出码与清理状态守卫纯内核（SPEC-0589）。

/// 将子进程原始退出码与 Unix 终止信号映射为 `kovenc run` 退出状态（Guide v0.46 D9）。
///
/// - 正常退出码在 `0..=255` 时原样保留；超出 `u8` 范围回退为 `1`；
/// - 信号终止时映射为 `128 + signal`（饱和/越界回退 `u8::MAX`）；
/// - 两者均缺失时回退为 `1`。
#[must_use]
pub fn child_exit_status_from_raw(code: Option<i32>, signal: Option<i32>) -> u8 {
    if let Some(code) = code {
        return u8::try_from(code).unwrap_or(1);
    }
    if let Some(signal) = signal {
        return 128_i32
            .checked_add(signal)
            .and_then(|value| u8::try_from(value).ok())
            .unwrap_or(u8::MAX);
    }
    1
}

/// 单文件 `kovenc run` 临时目录或信号恢复清理失败时的退出码守卫：
/// 仅在原退出码为 `0` 时升级为 operational failure `2`，绝不覆盖已有非零状态。
#[must_use]
pub const fn status_after_run_cleanup(current_status: u8, cleanup_ok: bool) -> u8 {
    if !cleanup_ok && current_status == 0 {
        2
    } else {
        current_status
    }
}

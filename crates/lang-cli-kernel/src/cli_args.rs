//! `kovenc` 全局选项解析、帮助标志分类与输出写刷退出码纯内核。

/// `--message-format` 选项取值。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliMessageFormat {
    /// 人类可读纯文本诊断。
    Human,
    /// ADR-0014 JSON Lines 机器诊断。
    Json,
}

/// 全局 `--message-format` 解析错误（按缺值 -> 未知格式 -> 重复选项严格划分）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlobalOptionError {
    /// 仅提供 `--message-format` 而未附带 `=<value>`。
    MissingValue,
    /// `--message-format=<value>` 的值既不是 `human` 也不是 `json`。
    UnknownFormat,
    /// 连续提供多个 `--message-format...` 选项。
    DuplicateOption,
}

/// 解析位于参数列表头部的可选 `--message-format=<human|json>`，返回 `(格式, 消费参数个数 0 或 1)`。
pub fn parse_global_message_format(
    first: Option<&str>,
    second: Option<&str>,
) -> Result<(CliMessageFormat, usize), GlobalOptionError> {
    let Some(first) = first else {
        return Ok((CliMessageFormat::Human, 0));
    };
    let Some(value) = first.strip_prefix("--message-format=") else {
        if first == "--message-format" {
            return Err(GlobalOptionError::MissingValue);
        }
        return Ok((CliMessageFormat::Human, 0));
    };
    let format = match value {
        "human" => CliMessageFormat::Human,
        "json" => CliMessageFormat::Json,
        _ => return Err(GlobalOptionError::UnknownFormat),
    };
    if second.is_some_and(|arg| arg.starts_with("--message-format")) {
        return Err(GlobalOptionError::DuplicateOption);
    }
    Ok((format, 1))
}

/// 判断命令名是否为帮助拼写（`help` / `--help` / `-h`）。
#[inline]
pub fn is_help_command(command: &str) -> bool {
    matches!(command, "help" | "--help" | "-h")
}

/// 计算 stdout/stderr 写入与 flush 后的最终进程退出码：任一 I/O 失败返回 `2`，否则返回命令状态码。
#[inline]
pub const fn exit_code_after_io(write_ok: bool, flush_ok: bool, command_status: u8) -> u8 {
    if write_ok && flush_ok {
        command_status
    } else {
        2
    }
}

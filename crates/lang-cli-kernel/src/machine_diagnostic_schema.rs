//! ADR-0014 机器可读 JSON Lines 诊断 schema 版本、严重度与详情类型标签纯内核（SPEC-0608）。

/// ADR-0014 schema 版本号。
pub const MACHINE_DIAGNOSTIC_SCHEMA_VERSION: u32 = 1;

/// ADR-0014 诊断附加详情类别。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MachineDetailKind {
    /// 关联源码标签。
    Label,
    /// 补充说明。
    Note,
    /// 修复建议。
    Help,
}

/// 返回 ADR-0014 严重度标签字符串。
#[must_use]
pub const fn machine_severity_label(is_error: bool) -> &'static str {
    if is_error { "error" } else { "warning" }
}

/// 返回 ADR-0014 详情类别标签字符串。
#[must_use]
pub const fn machine_detail_kind_label(kind: MachineDetailKind) -> &'static str {
    match kind {
        MachineDetailKind::Label => "label",
        MachineDetailKind::Note => "note",
        MachineDetailKind::Help => "help",
    }
}

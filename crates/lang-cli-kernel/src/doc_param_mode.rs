//! `kovenc doc` API 导出参数模式标签双射与 schema 版本纯内核（SPEC-0614）。

/// `koven.api-declarations` schema 版本号。
pub const DOC_API_SCHEMA_VERSION: u32 = 1;

/// 函数参数所有权传递模式。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DocParameterMode {
    /// 未显式标注模式（默认借用）。
    Default,
    /// 显式 `borrow`。
    Borrow,
    /// 显式 `own`。
    Own,
    /// 显式 `inout`。
    Inout,
}

/// 返回 `koven.api-declarations` JSON 协议中的参数模式字符串。
#[must_use]
pub const fn doc_parameter_mode_label(mode: DocParameterMode) -> &'static str {
    match mode {
        DocParameterMode::Default => "default",
        DocParameterMode::Borrow => "borrow",
        DocParameterMode::Own => "own",
        DocParameterMode::Inout => "inout",
    }
}

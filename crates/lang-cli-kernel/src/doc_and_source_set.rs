//! `kovenc doc` 与 `kovenc source-set` 参数分类及 ADR-0021 路径守卫纯内核（SPEC-0591）。

/// `kovenc doc <path>` 参数分类。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DocArgsKind {
    /// 单一非选项源码路径参数。
    SourcePath,
    /// 单一以 `-` 开头的未知选项。
    UnknownOption,
    /// 参数个数不等于 1。
    ExpectedOnePath,
}

/// `kovenc source-set --project <manifest>` 参数分类。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceSetArgsKind {
    /// 合法的 `--project <manifest>` 参数对。
    ProjectManifest,
    /// 参数个数或标志位形态不合法。
    InvalidUsage,
}

/// 分类 `kovenc doc` 参数。
#[must_use]
pub const fn classify_doc_args(argc: usize, first_is_option: bool) -> DocArgsKind {
    if argc != 1 {
        DocArgsKind::ExpectedOnePath
    } else if first_is_option {
        DocArgsKind::UnknownOption
    } else {
        DocArgsKind::SourcePath
    }
}

/// 分类 `kovenc source-set` 参数。
#[must_use]
pub const fn classify_source_set_args(
    argc: usize,
    first_is_project_flag: bool,
    second_is_option: bool,
) -> SourceSetArgsKind {
    if argc == 2 && first_is_project_flag && !second_is_option {
        SourceSetArgsKind::ProjectManifest
    } else {
        SourceSetArgsKind::InvalidUsage
    }
}

/// ADR-0021：source-set 逻辑路径不得包含反斜杠 `\`。
#[must_use]
pub fn logical_path_has_no_backslash(bytes: &[u8]) -> bool {
    !bytes.contains(&b'\\')
}

/// ADR-0021：`file://` URI 导出要求绝对 POSIX 路径（首字节为 `/`）。
#[must_use]
pub const fn is_absolute_posix_file_uri_path(bytes: &[u8]) -> bool {
    matches!(bytes, [b'/', ..])
}

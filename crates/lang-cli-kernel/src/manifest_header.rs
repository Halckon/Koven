//! 项目 manifest 头部 schema/version/source-roots 预检优先级纯内核（SPEC-0613）。

/// 支持的项目 manifest schema 标识。
pub const PROJECT_MANIFEST_SCHEMA: &str = "koven.project";

/// 支持的项目 manifest schema 版本号。
pub const PROJECT_MANIFEST_VERSION: i64 = 1;

/// 项目 manifest 头部校验结果。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManifestHeaderCheck {
    /// schema、version 与非空 source-roots 均合法。
    Ok,
    /// 不支持的 schema。
    UnsupportedSchema,
    /// 不支持的版本号。
    UnsupportedVersion,
    /// `project.source-roots` 为空数组。
    EmptySourceRoots,
}

/// 按严格顺序校验 manifest 头部：`UnsupportedSchema > UnsupportedVersion > EmptySourceRoots > Ok`。
#[must_use]
pub const fn validate_manifest_header(
    schema_matches: bool,
    version: i64,
    root_count: usize,
) -> ManifestHeaderCheck {
    if !schema_matches {
        ManifestHeaderCheck::UnsupportedSchema
    } else if version != PROJECT_MANIFEST_VERSION {
        ManifestHeaderCheck::UnsupportedVersion
    } else if root_count == 0 {
        ManifestHeaderCheck::EmptySourceRoots
    } else {
        ManifestHeaderCheck::Ok
    }
}

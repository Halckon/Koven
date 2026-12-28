use std::{error::Error, fmt, io, path::PathBuf};

/// project manifest 或 filesystem provider 的失败。
#[derive(Debug)]
pub enum ProjectLoadError {
    /// A local dependency or workspace membership violates the graph contract.
    Graph(String),
    /// 调用方没有显式提供文件名为 `project.toml` 的 manifest。
    InvalidManifestFileName {
        /// 涉及的文件或目录。
        path: PathBuf,
    },
    /// manifest 或 source 内容不是 UTF-8。
    InvalidUtf8 {
        /// 正在解码的输入类别。
        subject: Utf8Subject,
        /// 涉及的文件或目录。
        path: PathBuf,
    },
    /// TOML 文本不合法。
    InvalidToml {
        /// 涉及的文件或目录。
        path: PathBuf,
        /// 原始解析错误。
        detail: String,
    },
    /// 严格 schema 中缺少字段。
    MissingField {
        /// 清单字段名。
        field: &'static str,
    },
    /// 严格 schema 中出现未知字段。
    UnknownField {
        /// 所属的清单表。
        section: &'static str,
        /// 清单字段名。
        field: String,
    },
    /// 字段类型不符合 version 1 schema。
    InvalidFieldType {
        /// 清单字段名。
        field: &'static str,
        /// 预期字段类型。
        expected: &'static str,
    },
    /// schema identity 不是 `koven.project`。
    UnsupportedSchema {
        /// 实际收到的值。
        found: String,
    },
    /// manifest version 不是整数 `1`。
    UnsupportedVersion {
        /// 实际收到的值。
        found: i64,
    },
    /// ADR-0044：`project.language-version` 不是本编译器支持的取值。
    UnsupportedLanguageVersion {
        /// 实际收到的值。
        found: String,
    },
    /// `project.name` 不满足 ASCII identity 约束。
    InvalidProjectName {
        /// 清单声明的项目名。
        name: String,
    },
    /// `project.source-roots` 为空。
    EmptySourceRoots,
    /// source root 字符串不满足可移植相对路径约束。
    InvalidSourceRoot {
        /// 声明的源根。
        root: String,
        /// 路径拒绝原因。
        reason: SourceRootError,
    },
    /// source root identity 在 manifest 中重复。
    DuplicateSourceRoot {
        /// 声明的源根。
        root: String,
    },
    /// 两个逻辑或物理 root 相同或互相嵌套。
    OverlappingSourceRoots {
        /// 首次发现的输入。
        first: String,
        /// 与之冲突的输入。
        second: String,
    },
    /// root 的任一物理路径段是 symlink。
    SymlinkSourceRoot {
        /// 声明的源根。
        root: String,
        /// 涉及的文件或目录。
        path: PathBuf,
    },
    /// root 不存在。
    MissingSourceRoot {
        /// 声明的源根。
        root: String,
        /// 涉及的文件或目录。
        path: PathBuf,
    },
    /// root 的最终路径不是目录。
    SourceRootNotDirectory {
        /// 声明的源根。
        root: String,
        /// 涉及的文件或目录。
        path: PathBuf,
    },
    /// root 经物理解析后逃出 manifest 目录。
    SourceRootEscapesProject {
        /// 声明的源根。
        root: String,
        /// 涉及的文件或目录。
        path: PathBuf,
    },
    /// 纳入遍历的目录段或 `.ko` 文件名不是 UTF-8。
    InvalidSourcePathEncoding {
        /// 涉及的文件或目录。
        path: PathBuf,
    },
    /// 同一个物理 `.ko` 文件通过两个 source key 被发现。
    DuplicatePhysicalSource {
        /// 首次发现的输入。
        first: PathBuf,
        /// 与之冲突的输入。
        second: PathBuf,
    },
    /// 宿主文件系统没有提供可靠的普通文件物理 identity。
    #[cfg_attr(unix, allow(dead_code))]
    PhysicalSourceIdentityUnavailable {
        /// 涉及的文件或目录。
        path: PathBuf,
    },
    /// 具体文件系统操作失败。
    Io {
        /// 失败的文件操作。
        operation: IoOperation,
        /// 涉及的文件或目录。
        path: PathBuf,
        /// 底层操作系统错误。
        source: io::Error,
    },
}

/// UTF-8 错误所属的数据类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Utf8Subject {
    Manifest,
    Source,
}

/// source root 字符串的稳定拒绝原因。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceRootError {
    Empty,
    Absolute,
    EmptySegment,
    CurrentSegment,
    ParentSegment,
    Backslash,
    TrailingSeparator,
    WindowsPrefix,
}

/// project provider 可能失败的文件系统操作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IoOperation {
    ReadManifest,
    InspectRoot,
    CanonicalizeProject,
    CanonicalizeRoot,
    ReadDirectory,
    InspectEntry,
    CanonicalizeSource,
    ReadSource,
}

impl ProjectLoadError {
    pub(super) fn io(operation: IoOperation, path: PathBuf, source: io::Error) -> Self {
        Self::Io {
            operation,
            path,
            source,
        }
    }
}

impl fmt::Display for ProjectLoadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Graph(detail) => formatter.write_str(detail),
            Self::InvalidManifestFileName { path } => write!(
                formatter,
                "project manifest path must end with project.toml: {}",
                path.display()
            ),
            Self::InvalidUtf8 { subject, path } => write!(
                formatter,
                "{} {} is not valid UTF-8",
                subject.description(),
                path.display()
            ),
            Self::InvalidToml { path, detail } => {
                write!(formatter, "invalid TOML in {}: {detail}", path.display())
            }
            Self::MissingField { field } => write!(formatter, "missing manifest field {field}"),
            Self::UnknownField { section, field } => {
                write!(formatter, "unknown field {section}.{field}")
            }
            Self::InvalidFieldType { field, expected } => {
                write!(formatter, "manifest field {field} must be {expected}")
            }
            Self::UnsupportedSchema { found } => {
                write!(formatter, "unsupported project schema {found:?}")
            }
            Self::UnsupportedVersion { found } => {
                write!(formatter, "unsupported project manifest version {found}")
            }
            Self::UnsupportedLanguageVersion { found } => {
                let supported = super::manifest::SUPPORTED_LANGUAGE_VERSIONS
                    .iter()
                    .map(|version| format!("{version:?}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                write!(
                    formatter,
                    "unsupported project.language-version {found:?}; supported: {supported}"
                )
            }
            Self::InvalidProjectName { name } => {
                write!(formatter, "invalid project.name {name:?}")
            }
            Self::EmptySourceRoots => formatter.write_str("project.source-roots must not be empty"),
            Self::InvalidSourceRoot { root, reason } => {
                write!(formatter, "invalid source root {root:?}: {reason}")
            }
            Self::DuplicateSourceRoot { root } => {
                write!(formatter, "duplicate source root {root:?}")
            }
            Self::OverlappingSourceRoots { first, second } => {
                write!(formatter, "source roots {first:?} and {second:?} overlap")
            }
            Self::SymlinkSourceRoot { root, path } => write!(
                formatter,
                "source root {root:?} contains symlink path {}",
                path.display()
            ),
            Self::MissingSourceRoot { root, path } => write!(
                formatter,
                "source root {root:?} does not exist at {}",
                path.display()
            ),
            Self::SourceRootNotDirectory { root, path } => write!(
                formatter,
                "source root {root:?} is not a directory at {}",
                path.display()
            ),
            Self::SourceRootEscapesProject { root, path } => write!(
                formatter,
                "source root {root:?} escapes the project directory through {}",
                path.display()
            ),
            Self::InvalidSourcePathEncoding { path } => write!(
                formatter,
                "source path is not valid UTF-8: {}",
                path.display()
            ),
            Self::DuplicatePhysicalSource { first, second } => write!(
                formatter,
                "physical source appears more than once: {} and {}",
                first.display(),
                second.display()
            ),
            Self::PhysicalSourceIdentityUnavailable { path } => write!(
                formatter,
                "physical source identity is unavailable for {}",
                path.display()
            ),
            Self::Io {
                operation,
                path,
                source,
            } => write!(
                formatter,
                "could not {} {}: {source}",
                operation.description(),
                path.display()
            ),
        }
    }
}

impl Error for ProjectLoadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl Utf8Subject {
    const fn description(self) -> &'static str {
        match self {
            Self::Manifest => "project manifest",
            Self::Source => "Koven source",
        }
    }
}

impl fmt::Display for SourceRootError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "path is empty",
            Self::Absolute => "path is absolute",
            Self::EmptySegment => "path contains an empty segment",
            Self::CurrentSegment => "path contains a current-directory segment",
            Self::ParentSegment => "path contains a parent-directory segment",
            Self::Backslash => "path contains a backslash",
            Self::TrailingSeparator => "path has a trailing separator",
            Self::WindowsPrefix => "path contains a Windows drive prefix",
        })
    }
}

impl IoOperation {
    const fn description(self) -> &'static str {
        match self {
            Self::ReadManifest => "read project manifest",
            Self::InspectRoot => "inspect source root",
            Self::CanonicalizeProject => "resolve project directory",
            Self::CanonicalizeRoot => "resolve source root",
            Self::ReadDirectory => "read source directory",
            Self::InspectEntry => "inspect source entry",
            Self::CanonicalizeSource => "resolve source file",
            Self::ReadSource => "read Koven source",
        }
    }
}

use std::{collections::BTreeMap, path::Path};

use crate::package::{self, git_cache};
use toml::{Table, Value};

use super::error::{ProjectLoadError, SourceRootError};

#[derive(Debug)]
pub(crate) struct ManifestFile {
    pub(crate) project: Option<ProjectManifest>,
    pub(crate) members: Option<Vec<String>>,
}

#[derive(Debug)]
pub(crate) struct ProjectManifest {
    pub(crate) name: String,
    pub(crate) source_roots: Vec<String>,
    pub(crate) dependencies: BTreeMap<String, Dependency>,
    pub(crate) test_roots: Vec<String>,
    /// ADR-0044：manifest 是否显式写出 `project.language-version`（缺失时按 v1 处理）。
    pub(crate) language_version_declared: bool,
    /// ADR-0052 v0.2：可选声明式 `[c-library]` 配置。
    pub(crate) c_library: Option<CLibraryManifest>,
}

/// ADR-0052 v0.2：`project.toml` 中可选 `[c-library]` 表的声明式库构建默认值。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CLibraryManifest {
    /// 目标库产物类型（`"static"` 或 `"shared"`）。
    pub kind: Option<String>,
    /// 公开库名（不含 `lib` 前缀与扩展名）。
    pub name: Option<String>,
    /// 可选自定义公开头文件名。
    pub header_name: Option<String>,
    /// 相对 manifest 目录的输出目录路径。
    pub out_dir: Option<String>,
    /// 按声明顺序排列的导出列表（`<fn>` 或 `<fn>:<c_name>`）。
    pub exports: Vec<String>,
    /// 是否同时生成 `<name>.pc` 的 `pkg-config` 描述文件。
    pub pkg_config: bool,
}

/// Only explicit resolution may turn a Git ref into a pin.
#[derive(Debug)]
pub(crate) enum Dependency {
    Path(String),
    Git {
        repository: String,
        revision: String,
        subdir: String,
    },
    Registry {
        registry: String,
        version: semver::VersionReq,
    },
}

/// ADR-0044：本编译器支持的全部语言版本取值。
pub(crate) const SUPPORTED_LANGUAGE_VERSIONS: &[&str] = &["1"];

#[cfg(test)]
pub(crate) fn parse_manifest(path: &Path, text: &str) -> Result<ProjectManifest, ProjectLoadError> {
    parse_file(path, text)?
        .project
        .ok_or(ProjectLoadError::MissingField { field: "project" })
}

pub(crate) fn parse_file(path: &Path, text: &str) -> Result<ManifestFile, ProjectLoadError> {
    parse_input(path, text, None)
}

pub(super) fn parse_input(
    path: &Path,
    text: &str,
    release: Option<&semver::Version>,
) -> Result<ManifestFile, ProjectLoadError> {
    let mut table = text
        .parse::<Table>()
        .map_err(|error| ProjectLoadError::InvalidToml {
            path: path.to_path_buf(),
            detail: error.to_string(),
        })?;
    reject_unknown_fields(
        "manifest",
        &table,
        &[
            "schema",
            "version",
            "project",
            "dependencies",
            "workspace",
            "c-library",
        ],
    )?;

    let schema = take_string(&mut table, "schema", "schema")?;
    if lang_cli_kernel::manifest_header::validate_manifest_header(
        schema == lang_cli_kernel::manifest_header::PROJECT_MANIFEST_SCHEMA,
        lang_cli_kernel::manifest_header::PROJECT_MANIFEST_VERSION,
        1,
    ) == lang_cli_kernel::manifest_header::ManifestHeaderCheck::UnsupportedSchema
    {
        return Err(ProjectLoadError::UnsupportedSchema { found: schema });
    }
    let version = take_integer(&mut table, "version", "version")?;
    if lang_cli_kernel::manifest_header::validate_manifest_header(true, version, 1)
        == lang_cli_kernel::manifest_header::ManifestHeaderCheck::UnsupportedVersion
    {
        return Err(ProjectLoadError::UnsupportedVersion { found: version });
    }
    let members = if table.contains_key("workspace") {
        let mut workspace = take_table(&mut table, "workspace", "workspace")?;
        reject_unknown_fields("workspace", &workspace, &["members"])?;
        let mut members = Vec::new();
        for value in take_array(&mut workspace, "members", "workspace.members")? {
            let member = value.as_str().ok_or(ProjectLoadError::InvalidFieldType {
                field: "workspace.members[]",
                expected: "a string",
            })?;
            if lang_cli_kernel::project_manifest::validate_source_root_bytes(member.as_bytes())
                .is_err()
            {
                return Err(ProjectLoadError::Graph(format!(
                    "invalid workspace member path {member:?}"
                )));
            }
            members.push(member.to_owned());
        }
        members.sort();
        if let Some(pair) = members.windows(2).find(|pair| pair[0] == pair[1]) {
            return Err(ProjectLoadError::Graph(format!(
                "duplicate workspace member {:?}",
                pair[0]
            )));
        }
        Some(members)
    } else {
        None
    };
    if !table.contains_key("project") && members.is_some() {
        if members.as_ref().is_some_and(Vec::is_empty) {
            return Err(ProjectLoadError::Graph(
                "pure workspace has an empty members list".to_owned(),
            ));
        }
        if table.contains_key("dependencies") {
            return Err(ProjectLoadError::Graph(
                "workspace dependencies require a root project".to_owned(),
            ));
        }
        if table.contains_key("c-library") {
            return Err(ProjectLoadError::Graph(
                "workspace c-library requires a root project".to_owned(),
            ));
        }
        return Ok(ManifestFile {
            project: None,
            members,
        });
    }
    let mut project = take_table(&mut table, "project", "project")?;
    if let Some(version) = release
        && take_string(&mut project, "version", "project.version")? != version.to_string()
    {
        return Err(ProjectLoadError::Graph(
            "wrong registry release version".into(),
        ));
    }
    reject_unknown_fields(
        "project",
        &project,
        &["name", "source-roots", "test-roots", "language-version"],
    )?;
    let language_version_declared = project.contains_key("language-version");
    if language_version_declared {
        let version = take_string(&mut project, "language-version", "project.language-version")?;
        if !SUPPORTED_LANGUAGE_VERSIONS.contains(&version.as_str()) {
            return Err(ProjectLoadError::UnsupportedLanguageVersion { found: version });
        }
    }

    let name = take_string(&mut project, "name", "project.name")?;
    if !valid_project_name(&name) {
        return Err(ProjectLoadError::InvalidProjectName { name });
    }
    let roots = take_array(&mut project, "source-roots", "project.source-roots")?;
    if roots.is_empty() {
        return Err(ProjectLoadError::EmptySourceRoots);
    }

    let source_roots = parse_roots(roots, "project.source-roots[]")?;
    let test_roots = if project.contains_key("test-roots") {
        parse_roots(
            take_array(&mut project, "test-roots", "project.test-roots")?,
            "project.test-roots[]",
        )?
    } else {
        Vec::new()
    };

    let mut dependencies = BTreeMap::new();
    if table.contains_key("dependencies") {
        for (key, value) in take_table(&mut table, "dependencies", "dependencies")? {
            if !valid_project_name(&key) {
                return Err(ProjectLoadError::Graph(format!(
                    "invalid dependency name {key:?}"
                )));
            }
            let Value::Table(mut dep) = value else {
                return Err(ProjectLoadError::Graph(format!(
                    "dependency {key:?} must be a table with a path"
                )));
            };
            if dep.contains_key("git") || dep.contains_key("registry") {
                dependencies.insert(key, remote(dep)?);
                continue;
            }
            reject_unknown_fields("dependency", &dep, &["path"])?;
            let path = take_string(&mut dep, "path", "dependency.path")?;
            // Dependency paths alone permit parent segments. Reuse the portable segment rules.
            if !valid_dependency_path(&path) {
                return Err(ProjectLoadError::Graph(format!(
                    "invalid path {path:?} for dependency {key:?}"
                )));
            }
            dependencies.insert(key, Dependency::Path(path));
        }
    }
    let c_library = if table.contains_key("c-library") {
        Some(parse_c_library(take_table(
            &mut table,
            "c-library",
            "c-library",
        )?)?)
    } else {
        None
    };
    Ok(ManifestFile {
        project: Some(ProjectManifest {
            name,
            source_roots,
            dependencies,
            test_roots,
            language_version_declared,
            c_library,
        }),
        members,
    })
}

fn parse_c_library(mut table: Table) -> Result<CLibraryManifest, ProjectLoadError> {
    reject_unknown_fields(
        "c-library",
        &table,
        &[
            "kind",
            "name",
            "header-name",
            "out-dir",
            "exports",
            "pkg-config",
        ],
    )?;
    let kind = if table.contains_key("kind") {
        let value = take_string(&mut table, "kind", "c-library.kind")?;
        if !matches!(value.as_str(), "static" | "shared") {
            return Err(ProjectLoadError::Graph(format!(
                "invalid c-library.kind {value:?}; expected \"static\" or \"shared\""
            )));
        }
        Some(value)
    } else {
        None
    };
    let name = if table.contains_key("name") {
        Some(take_string(&mut table, "name", "c-library.name")?)
    } else {
        None
    };
    let header_name = if table.contains_key("header-name") {
        Some(take_string(
            &mut table,
            "header-name",
            "c-library.header-name",
        )?)
    } else {
        None
    };
    let out_dir = if table.contains_key("out-dir") {
        let value = take_string(&mut table, "out-dir", "c-library.out-dir")?;
        if lang_cli_kernel::project_manifest::validate_source_root_bytes(value.as_bytes()).is_err()
        {
            return Err(ProjectLoadError::Graph(format!(
                "invalid c-library.out-dir path {value:?}"
            )));
        }
        Some(value)
    } else {
        None
    };
    let mut exports = Vec::new();
    if table.contains_key("exports") {
        for value in take_array(&mut table, "exports", "c-library.exports")? {
            let Value::String(spec) = value else {
                return Err(ProjectLoadError::InvalidFieldType {
                    field: "c-library.exports[]",
                    expected: "a string",
                });
            };
            exports.push(spec);
        }
    }
    let pkg_config = if table.contains_key("pkg-config") {
        match table.remove("pkg-config") {
            Some(Value::Boolean(enabled)) => enabled,
            _ => {
                return Err(ProjectLoadError::InvalidFieldType {
                    field: "c-library.pkg-config",
                    expected: "a boolean",
                });
            }
        }
    } else {
        false
    };
    Ok(CLibraryManifest {
        kind,
        name,
        header_name,
        out_dir,
        exports,
        pkg_config,
    })
}

fn parse_roots(roots: Vec<Value>, field: &'static str) -> Result<Vec<String>, ProjectLoadError> {
    let mut source_roots = Vec::with_capacity(roots.len());
    for value in roots {
        let Value::String(root) = value else {
            return Err(ProjectLoadError::InvalidFieldType {
                field,
                expected: "a string",
            });
        };
        source_roots.push(root);
    }
    source_roots.sort();
    for root in &source_roots {
        validate_source_root(root)?;
    }
    if let Some(duplicate) = source_roots.windows(2).find(|pair| pair[0] == pair[1]) {
        return Err(ProjectLoadError::DuplicateSourceRoot {
            root: duplicate[0].clone(),
        });
    }

    Ok(source_roots)
}

fn reject_unknown_fields(
    section: &'static str,
    table: &Table,
    expected: &[&str],
) -> Result<(), ProjectLoadError> {
    if let Some(field) = table
        .keys()
        .find(|field| !expected.contains(&field.as_str()))
    {
        return Err(ProjectLoadError::UnknownField {
            section,
            field: field.clone(),
        });
    }
    Ok(())
}

fn take_string(
    table: &mut Table,
    key: &'static str,
    field: &'static str,
) -> Result<String, ProjectLoadError> {
    match table
        .remove(key)
        .ok_or(ProjectLoadError::MissingField { field })?
    {
        Value::String(value) => Ok(value),
        _ => Err(ProjectLoadError::InvalidFieldType {
            field,
            expected: "a string",
        }),
    }
}

fn take_integer(
    table: &mut Table,
    key: &'static str,
    field: &'static str,
) -> Result<i64, ProjectLoadError> {
    match table
        .remove(key)
        .ok_or(ProjectLoadError::MissingField { field })?
    {
        Value::Integer(value) => Ok(value),
        _ => Err(ProjectLoadError::InvalidFieldType {
            field,
            expected: "an integer",
        }),
    }
}

fn take_table(
    table: &mut Table,
    key: &'static str,
    field: &'static str,
) -> Result<Table, ProjectLoadError> {
    match table
        .remove(key)
        .ok_or(ProjectLoadError::MissingField { field })?
    {
        Value::Table(value) => Ok(value),
        _ => Err(ProjectLoadError::InvalidFieldType {
            field,
            expected: "a table",
        }),
    }
}

fn take_array(
    table: &mut Table,
    key: &'static str,
    field: &'static str,
) -> Result<Vec<Value>, ProjectLoadError> {
    match table
        .remove(key)
        .ok_or(ProjectLoadError::MissingField { field })?
    {
        Value::Array(value) => Ok(value),
        _ => Err(ProjectLoadError::InvalidFieldType {
            field,
            expected: "an array",
        }),
    }
}

fn valid_project_name(name: &str) -> bool {
    lang_cli_kernel::project_manifest::valid_project_name_bytes(name.as_bytes())
}

fn validate_source_root(root: &str) -> Result<(), ProjectLoadError> {
    lang_cli_kernel::project_manifest::validate_source_root_bytes(root.as_bytes()).map_err(
        |issue| ProjectLoadError::InvalidSourceRoot {
            root: root.to_owned(),
            reason: match issue {
                lang_cli_kernel::project_manifest::SourceRootIssue::Empty => SourceRootError::Empty,
                lang_cli_kernel::project_manifest::SourceRootIssue::Absolute => {
                    SourceRootError::Absolute
                }
                lang_cli_kernel::project_manifest::SourceRootIssue::Backslash => {
                    SourceRootError::Backslash
                }
                lang_cli_kernel::project_manifest::SourceRootIssue::TrailingSeparator => {
                    SourceRootError::TrailingSeparator
                }
                lang_cli_kernel::project_manifest::SourceRootIssue::EmptySegment => {
                    SourceRootError::EmptySegment
                }
                lang_cli_kernel::project_manifest::SourceRootIssue::CurrentSegment => {
                    SourceRootError::CurrentSegment
                }
                lang_cli_kernel::project_manifest::SourceRootIssue::ParentSegment => {
                    SourceRootError::ParentSegment
                }
                lang_cli_kernel::project_manifest::SourceRootIssue::WindowsPrefix => {
                    SourceRootError::WindowsPrefix
                }
            },
        },
    )
}

pub(crate) fn valid_dependency_path(path: &str) -> bool {
    !path.split('/').any(|segment| {
        segment != ".."
            && lang_cli_kernel::project_manifest::validate_source_root_bytes(segment.as_bytes())
                .is_err()
    })
}

fn remote(mut dep: Table) -> Result<Dependency, ProjectLoadError> {
    let invalid = || ProjectLoadError::Graph("invalid dependency source or selector".into());
    if dep.contains_key("registry") {
        reject_unknown_fields("dependency", &dep, &["registry", "version"])?;
        let registry = take_string(&mut dep, "registry", "dependency.registry")?;
        let version = take_string(&mut dep, "version", "dependency.version")?
            .parse()
            .map_err(|_| invalid())?;
        if !package::valid_url(&registry) || registry.ends_with('/') {
            return Err(invalid());
        }
        return Ok(Dependency::Registry { registry, version });
    }
    let repository = take_string(&mut dep, "git", "dependency.git")?;
    let subdir = if dep.contains_key("subdir") {
        take_string(&mut dep, "subdir", "dependency.subdir")?
    } else {
        String::new()
    };
    if !package::valid_url(&repository) || !package::valid_subdir(&subdir) || dep.len() != 1 {
        return Err(invalid());
    }
    let revision = match dep.into_iter().next() {
        Some((key, Value::String(value))) => match key.as_str() {
            "commit" if package::valid_commit(&value) => value,
            "branch" => format!("refs/heads/{value}"),
            "tag" => format!("refs/tags/{value}"),
            _ => return Err(invalid()),
        },
        _ => return Err(invalid()),
    };
    if !git_cache::valid_revision(&revision) {
        return Err(invalid());
    }
    Ok(Dependency::Git {
        repository,
        revision,
        subdir,
    })
}

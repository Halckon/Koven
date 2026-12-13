use std::{collections::BTreeMap, path::Path};

use toml::{Table, Value};

use super::error::{ProjectLoadError, SourceRootError};

#[derive(Debug)]
pub(super) struct ManifestFile {
    pub(super) project: Option<ProjectManifest>,
    pub(super) dependencies_declared: bool,
    pub(super) members: Option<Vec<String>>,
}

#[derive(Debug)]
pub(super) struct ProjectManifest {
    pub(super) name: String,
    pub(super) source_roots: Vec<String>,
    pub(super) dependencies: BTreeMap<String, String>,
    pub(super) test_roots: Vec<String>,
    /// ADR-0044：manifest 是否显式写出 `project.language-version`（缺失时按 v1 处理）。
    pub(super) language_version_declared: bool,
}

/// ADR-0044：本编译器支持的全部语言版本取值。
pub(super) const SUPPORTED_LANGUAGE_VERSIONS: &[&str] = &["1"];

#[cfg(test)]
pub(super) fn parse_manifest(path: &Path, text: &str) -> Result<ProjectManifest, ProjectLoadError> {
    parse_file(path, text)?
        .project
        .ok_or(ProjectLoadError::MissingField { field: "project" })
}

pub(super) fn parse_file(path: &Path, text: &str) -> Result<ManifestFile, ProjectLoadError> {
    let mut table = text
        .parse::<Table>()
        .map_err(|error| ProjectLoadError::InvalidToml {
            path: path.to_path_buf(),
            detail: error.to_string(),
        })?;
    reject_unknown_fields(
        "manifest",
        &table,
        &["schema", "version", "project", "dependencies", "workspace"],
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
        return Ok(ManifestFile {
            project: None,
            dependencies_declared: false,
            members,
        });
    }
    let mut project = take_table(&mut table, "project", "project")?;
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
    let dependencies_declared = table.contains_key("dependencies");
    if dependencies_declared {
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
            reject_unknown_fields("dependency", &dep, &["path"])?;
            let path = take_string(&mut dep, "path", "dependency.path")?;
            // Dependency paths alone permit parent segments. Reuse the portable segment rules.
            if path.split('/').any(|segment| {
                segment != ".."
                    && lang_cli_kernel::project_manifest::validate_source_root_bytes(
                        segment.as_bytes(),
                    )
                    .is_err()
            }) {
                return Err(ProjectLoadError::Graph(format!(
                    "invalid path {path:?} for dependency {key:?}"
                )));
            }
            dependencies.insert(key, path);
        }
    }
    Ok(ManifestFile {
        project: Some(ProjectManifest {
            name,
            source_roots,
            dependencies,
            test_roots,
            language_version_declared,
        }),
        members,
        dependencies_declared,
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

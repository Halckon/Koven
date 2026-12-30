//! 严格 version 1 project manifest 与本地 immutable source-set provider。

mod discovery;
mod error;
mod graph;
mod locked;
pub use locked::{Preparation, prepare};
pub(crate) mod manifest;
mod model;

#[cfg(test)]
mod tests;

pub use graph::load_workspace_members;
use std::{ffi::OsStr, fs, path::Path};

pub use error::ProjectLoadError;
use error::{IoOperation, Utf8Subject};
pub use manifest::CLibraryManifest;
pub use model::ProjectSourceSet;

/// 读取指定 `project.toml` 中的可选 `[c-library]` 声明式配置。
pub fn load_c_library_manifest(
    manifest_path: &Path,
) -> Result<Option<CLibraryManifest>, ProjectLoadError> {
    Ok(read_manifest(manifest_path)?
        .project
        .and_then(|project| project.c_library))
}

/// ADR-0044：manifest 合法但未写 `project.language-version` 时返回一行 warning 文本。
///
/// 读取或解析失败时返回 `None`，错误由实际命令按原路径报告；本函数只用于人类可读输出。
pub fn missing_language_version_warning(manifest_path: &Path) -> Option<String> {
    let text = fs::read_to_string(manifest_path).ok()?;
    let manifest = manifest::parse_file(manifest_path, &text).ok()?.project?;
    (!manifest.language_version_declared).then(|| {
        "warning: project.toml does not declare project.language-version; assuming \"1\" \
         (add `language-version = \"1\"` under [project])\n"
            .to_owned()
    })
}

/// 从调用方显式提供的 `project.toml` 加载本地 base source-set。
///
/// 此入口只执行 manifest 与文件系统 IO，不运行任何 Koven frontend 阶段。
pub fn load_project_source_set(manifest_path: &Path) -> Result<ProjectSourceSet, ProjectLoadError> {
    load_project_sources(manifest_path, ProjectMode::Production)
}

/// Select whether the root project's test sources participate.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProjectMode {
    /// Production sources only.
    Production,
    /// Include test sources of the selected root.
    Test,
}

/// Load a verified source closure without downloading or updating packages.
pub fn load_project_sources(
    manifest_path: &Path,
    mode: ProjectMode,
) -> Result<ProjectSourceSet, ProjectLoadError> {
    discovery::discover_graph(locked::load_graph(manifest_path)?, mode)
}

fn manifest_directory(path: &Path) -> &Path {
    path.parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

/// A directory of dependency sources must stay outside this project's inputs and lock.
pub(crate) fn check_export_output(
    path: &Path,
    project: &manifest::ProjectManifest,
    output: &Path,
) -> Result<(), String> {
    let base = manifest_directory(path)
        .canonicalize()
        .map_err(|_| "cannot access local project")?;
    for name in project
        .source_roots
        .iter()
        .chain(&project.test_roots)
        .map(String::as_str)
        .chain(["koven.lock", "koven.lock.tmp"])
    {
        if crate::package::export_overlaps(output, &base.join(name))? {
            return Err("output overlaps a project source root or lock".into());
        }
    }
    Ok(())
}

fn read_manifest(manifest_path: &Path) -> Result<manifest::ManifestFile, ProjectLoadError> {
    if manifest_path.file_name() != Some(OsStr::new("project.toml")) {
        return Err(ProjectLoadError::InvalidManifestFileName {
            path: manifest_path.to_path_buf(),
        });
    }
    let bytes = fs::read(manifest_path).map_err(|error| {
        ProjectLoadError::io(
            IoOperation::ReadManifest,
            manifest_path.to_path_buf(),
            error,
        )
    })?;
    let text = String::from_utf8(bytes).map_err(|_| ProjectLoadError::InvalidUtf8 {
        subject: Utf8Subject::Manifest,
        path: manifest_path.to_path_buf(),
    })?;
    manifest::parse_file(manifest_path, &text)
}

/// A release only contains its own production files. Discover without resolving dependencies.
pub(crate) fn publication_sources(
    path: &Path,
    project: manifest::ProjectManifest,
) -> Result<ProjectSourceSet, ProjectLoadError> {
    discovery::discover_graph(
        graph::ProjectGraph {
            root_name: project.name.clone(),
            nodes: vec![(path.to_owned(), project)],
        },
        ProjectMode::Production,
    )
}

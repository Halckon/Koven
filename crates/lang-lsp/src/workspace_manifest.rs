//! 显式 `--workspace-manifest` 模式下的最小 `project.toml` 发现与 ADR-0021 source-set 构造。
//! 默认无参数启动的 `lang-lsp` 不调用本模块，精确保留 ADR-0021 不读磁盘的既有合同。

use std::{
    collections::BTreeSet,
    error::Error,
    fmt, fs,
    path::{Path, PathBuf},
};

use lsp_types::{InitializeParams, Uri};
use serde_json::json;

use crate::source_set::SourceSetConfig;

#[derive(Debug)]
pub(crate) enum WorkspaceManifestError {
    Invalid(String),
    MultiProject(String),
}

impl fmt::Display for WorkspaceManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(message) => f.write_str(message),
            Self::MultiProject(message) => write!(f, "multi-project discovery: {message}"),
        }
    }
}

impl Error for WorkspaceManifestError {}

/// 当显式启用 `--workspace-manifest` 且未提供 `koven.sourceSet` 时，
/// 从 LSP `workspace_folders` 或 `root_uri` 查找 `project.toml` 并加载为 `SourceSetConfig`。
/// 目录无 `project.toml` 时返回 `Ok(None)`，由调用方回退到单文档模式。
pub(crate) fn discover_source_set(
    params: &InitializeParams,
    member: Option<&str>,
) -> Result<Option<SourceSetConfig>, WorkspaceManifestError> {
    let Some((client_root, workspace_root)) = workspace_root(params) else {
        return missing_manifest(member);
    };
    let mut config = discover_at(&workspace_root, member)?;
    if let Some(config) = &mut config {
        let canonical = canonical_file_path(client_root).unwrap_or(workspace_root);
        config.bind_disk_paths(&canonical, client_root);
    }
    Ok(config)
}

fn missing_manifest(
    member: Option<&str>,
) -> Result<Option<SourceSetConfig>, WorkspaceManifestError> {
    if member.is_some() {
        return Err(WorkspaceManifestError::MultiProject(
            "member selection requires a workspace project.toml".into(),
        ));
    }
    Ok(None)
}

fn discover_at(
    workspace_root: &Path,
    member: Option<&str>,
) -> Result<Option<SourceSetConfig>, WorkspaceManifestError> {
    let manifest_path = workspace_root.join("project.toml");
    if !manifest_path.exists() {
        return missing_manifest(member);
    }
    let manifest_text = fs::read_to_string(&manifest_path).map_err(|e| {
        WorkspaceManifestError::Invalid(format!("failed to read project.toml: {e}"))
    })?;
    let table = manifest_text
        .trim_start_matches('\u{FEFF}')
        .parse::<toml::Table>()
        .map_err(|e| WorkspaceManifestError::Invalid(format!("invalid project.toml: {e}")))?;
    let workspace = table.contains_key("workspace");
    if member.is_some() && !workspace {
        return Err(WorkspaceManifestError::MultiProject(
            "member selection requires [workspace]".into(),
        ));
    }
    if workspace || table.contains_key("dependencies") {
        return export_graph(&manifest_path, workspace, member).map(Some);
    }
    let source_roots = parse_minimal_manifest(&table)?;
    let canonical_workspace = fs::canonicalize(workspace_root).map_err(|e| {
        WorkspaceManifestError::Invalid(format!("failed to canonicalize workspace: {e}"))
    })?;

    let mut roots_json = Vec::with_capacity(source_roots.len());
    let mut sources_json = Vec::new();
    let mut seen_roots = BTreeSet::new();

    for root_rel in source_roots {
        if !seen_roots.insert(root_rel.clone()) {
            return Err(WorkspaceManifestError::Invalid(format!(
                "duplicate source root in project.toml: {root_rel:?}"
            )));
        }
        let root_dir = canonical_workspace.join(&root_rel);
        let canonical_root = fs::canonicalize(&root_dir).map_err(|e| {
            WorkspaceManifestError::Invalid(format!(
                "failed to resolve source root {root_rel:?}: {e}"
            ))
        })?;
        if !canonical_root.starts_with(&canonical_workspace) {
            return Err(WorkspaceManifestError::Invalid(format!(
                "source root {root_rel:?} escapes workspace directory"
            )));
        }
        roots_json.push(json!(root_rel));
        let mut ko_files = Vec::new();
        collect_ko_files(&canonical_root, &canonical_root, &mut ko_files)?;
        ko_files.sort();
        for (logical_path, abs_path) in ko_files {
            let text = fs::read_to_string(&abs_path).map_err(|e| {
                WorkspaceManifestError::Invalid(format!(
                    "failed to read {}: {e}",
                    abs_path.display()
                ))
            })?;
            let uri = path_to_file_uri(&abs_path)?;
            sources_json.push(json!({
                "root": root_rel,
                "logicalPath": logical_path,
                "uri": uri,
                "text": text,
            }));
        }
    }

    let payload = json!({
        "schema": "koven.lsp.source-set",
        "version": 1,
        "roots": roots_json,
        "sources": sources_json,
    });
    SourceSetConfig::parse_value(&payload)
        .map(Some)
        .map_err(|e| WorkspaceManifestError::Invalid(e.to_string()))
}

/// 客户端拼写的根 URI 及其解码路径。
fn workspace_root(params: &InitializeParams) -> Option<(&Uri, PathBuf)> {
    if let Some(folders) = &params.workspace_folders {
        for folder in folders {
            if let Some(path) = file_uri_to_path(&folder.uri) {
                return Some((&folder.uri, path));
            }
        }
    }
    #[allow(deprecated)]
    if let Some(root_uri) = &params.root_uri
        && let Some(path) = file_uri_to_path(root_uri)
    {
        return Some((root_uri, path));
    }
    None
}

/// 仅调用与语言服务器一起安装的编译器；工作区不参与可执行文件查找。
fn export_graph(
    manifest: &Path,
    workspace: bool,
    member: Option<&str>,
) -> Result<SourceSetConfig, WorkspaceManifestError> {
    use WorkspaceManifestError::MultiProject;
    let executable = std::env::current_exe().map_err(|e| MultiProject(e.to_string()))?;
    let compiler = executable.with_file_name(format!("kovenc{}", std::env::consts::EXE_SUFFIX));
    let mut command = std::process::Command::new(&compiler);
    command
        .arg("source-set")
        .arg(if workspace {
            "--workspace"
        } else {
            "--project"
        })
        .arg(manifest);
    if let Some(name) = member {
        command.arg("--member").arg(name);
    }
    let output = command
        .arg("--graph")
        .output()
        .map_err(|e| MultiProject(format!("cannot launch {}: {e}", compiler.display())))?;
    if !output.status.success() {
        return Err(MultiProject(format!(
            "kovenc {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let graph = serde_json::from_slice(&output.stdout)
        .map_err(|e| MultiProject(format!("invalid kovenc output: {e}")))?;
    SourceSetConfig::parse_graph(&graph).map_err(|e| MultiProject(e.to_string()))
}

fn parse_minimal_manifest(table: &toml::Table) -> Result<Vec<String>, WorkspaceManifestError> {
    if table.get("schema").and_then(toml::Value::as_str) != Some("koven.project") {
        return Err(WorkspaceManifestError::Invalid(
            "project.toml schema must be \"koven.project\"".to_owned(),
        ));
    }
    if table.get("version").and_then(toml::Value::as_integer) != Some(1) {
        return Err(WorkspaceManifestError::Invalid(
            "project.toml version must be 1".to_owned(),
        ));
    }
    let roots = table
        .get("project")
        .and_then(|p| p.get("source-roots"))
        .and_then(toml::Value::as_array)
        .ok_or_else(|| {
            WorkspaceManifestError::Invalid(
                "project.toml missing [project] source-roots".to_owned(),
            )
        })?;
    if roots.is_empty() {
        return Err(WorkspaceManifestError::Invalid(
            "project.toml source-roots must not be empty".to_owned(),
        ));
    }
    roots
        .iter()
        .map(|root| {
            root.as_str().map(str::to_owned).ok_or_else(|| {
                WorkspaceManifestError::Invalid(
                    "project.toml source-roots must contain strings".to_owned(),
                )
            })
        })
        .collect()
}

fn collect_ko_files(
    root: &Path,
    dir: &Path,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), WorkspaceManifestError> {
    let mut entries = fs::read_dir(dir)
        .map_err(|e| {
            WorkspaceManifestError::Invalid(format!("failed to read dir {}: {e}", dir.display()))
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| {
            WorkspaceManifestError::Invalid(format!("failed to list dir {}: {e}", dir.display()))
        })?;
    entries.sort_by_key(|entry| entry.file_name());

    for entry in entries {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|e| {
            WorkspaceManifestError::Invalid(format!("failed to stat {}: {e}", path.display()))
        })?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_ko_files(root, &path, out)?;
        } else if meta.is_file() && path.extension().and_then(|s| s.to_str()) == Some("ko") {
            let rel = path.strip_prefix(root).map_err(|e| {
                WorkspaceManifestError::Invalid(format!("strip_prefix failed: {e}"))
            })?;
            let logical = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            out.push((logical, path));
        }
    }
    Ok(())
}

pub(crate) fn file_uri_to_path(uri: &Uri) -> Option<PathBuf> {
    let path_part = crate::workspace_manifest_kernel::file_uri_path_part(uri.as_str())?;
    let decoded = percent_decode(path_part)?;
    Some(PathBuf::from(decoded))
}

/// 磁盘文件的身份：解码后的规范路径。文件已删除时以规范化的父目录加文件名表示。
pub(crate) fn canonical_file_path(uri: &Uri) -> Option<PathBuf> {
    let path = file_uri_to_path(uri)?;
    fs::canonicalize(&path).ok().or_else(|| {
        let parent = fs::canonicalize(path.parent()?).ok()?;
        Some(parent.join(path.file_name()?))
    })
}

/// 在客户端拼写的根 URI 下拼出相对路径的文件 URI。
pub(crate) fn client_file_uri(root: &Uri, relative: &Path) -> Option<Uri> {
    let root = root.as_str();
    let root = root.strip_suffix('/').unwrap_or(root);
    format!("{root}/{}", encode_path(relative.to_str()?))
        .parse()
        .ok()
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_val(bytes[i + 1])?;
            let lo = hex_val(bytes[i + 2])?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_val(b: u8) -> Option<u8> {
    crate::workspace_manifest_kernel::hex_val(b)
}

fn path_to_file_uri(path: &Path) -> Result<String, WorkspaceManifestError> {
    let text = path.to_str().ok_or_else(|| {
        WorkspaceManifestError::Invalid(format!("non-UTF-8 path: {}", path.display()))
    })?;
    Ok(format!("file://{}", encode_path(text)))
}

fn encode_path(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.as_bytes() {
        if crate::workspace_manifest_kernel::is_uri_unreserved_byte(*byte) {
            encoded.push(*byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("koven-lsp-manifest-{label}-{nanos}"));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn loads_multifile_project_from_workspace_manifest() {
        let dir = temp_dir("multi");
        fs::create_dir_all(dir.join("src/demo")).expect("src dir");
        fs::write(
            dir.join("project.toml"),
            "schema = \"koven.project\"\nversion = 1\n\n[project]\nname = \"demo\"\nsource-roots = [\"src\"]\n",
        )
        .expect("manifest");
        fs::write(
            dir.join("src/demo/math.ko"),
            "package demo\npublic fun helper(): Int = 42\n",
        )
        .expect("math");
        fs::write(
            dir.join("src/demo/main.ko"),
            "package demo\npublic fun main(): Int = helper()\n",
        )
        .expect("main");

        let config = discover_at(&dir, None).expect("load").expect("some config");
        assert_eq!(config.sources().len(), 2);
        assert_eq!(config.sources()[0].logical_path(), "demo/main.ko");
        assert_eq!(config.sources()[1].logical_path(), "demo/math.ko");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn returns_none_when_project_toml_is_absent() {
        let dir = temp_dir("none");
        let config = discover_at(&dir, None).expect("load");
        assert!(config.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn decodes_percent_encoded_file_uri_with_spaces_and_unicode() {
        let uri: Uri = "file:///tmp/demo%20%E9%A1%B9%E7%9B%AE"
            .parse()
            .expect("uri");
        assert_eq!(
            file_uri_to_path(&uri),
            Some(PathBuf::from("/tmp/demo 项目"))
        );
    }

    #[test]
    fn parses_multiline_and_trailing_comma_source_roots_in_manifest() {
        let dir = temp_dir("multiline");
        fs::create_dir_all(dir.join("src")).expect("src dir");
        fs::create_dir_all(dir.join("lib")).expect("lib dir");
        fs::write(
            dir.join("project.toml"),
            "schema = \"koven.project\"\nversion = 1\n\n[project]\nname = \"demo\"\nsource-roots = [\n  \"src\", # main root\n  \"lib\",\n]\n",
        )
        .expect("manifest");
        fs::write(dir.join("src/main.ko"), "fun main(): Int = 1\n").expect("main");
        fs::write(dir.join("lib/util.ko"), "fun util(): Int = 2\n").expect("util");

        let config = discover_at(&dir, None)
            .expect("load multiline manifest")
            .expect("some config");
        assert_eq!(config.sources().len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_truncated_percent_escape_in_file_uri() {
        assert_eq!(percent_decode("/tmp/bad%2"), None);
        assert_eq!(percent_decode("/tmp/bad%"), None);
    }

    #[test]
    fn parses_single_quoted_toml_literal_strings_in_manifest() {
        let dir = temp_dir("single_quoted");
        fs::create_dir_all(dir.join("src")).expect("src dir");
        fs::create_dir_all(dir.join("lib")).expect("lib dir");
        fs::write(
            dir.join("project.toml"),
            "schema = 'koven.project'\nversion = 1\n\n[project]\nname = 'demo'\nsource-roots = ['src', 'lib',]\n",
        )
        .expect("manifest");
        fs::write(dir.join("src/main.ko"), "fun main(): Int = 1\n").expect("main");
        fs::write(dir.join("lib/util.ko"), "fun util(): Int = 2\n").expect("util");

        let config = discover_at(&dir, None)
            .expect("load single-quoted manifest")
            .expect("some config");
        assert_eq!(config.sources().len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_single_quoted_source_root_with_hash_and_trailing_comment() {
        let dir = temp_dir("single_quoted_hash");
        fs::create_dir_all(dir.join("src#generated")).expect("src#generated dir");
        fs::write(
            dir.join("project.toml"),
            "schema = 'koven.project' # schema comment\nversion = 1\n\n[project]\nname = 'demo'\nsource-roots = ['src#generated'] # trailing comment\n",
        )
        .expect("manifest");
        fs::write(dir.join("src#generated/main.ko"), "fun main(): Int = 1\n").expect("main");

        let config = discover_at(&dir, None)
            .expect("load single-quoted manifest with # in path")
            .expect("some config");
        assert_eq!(config.sources().len(), 1);
        assert_eq!(config.sources()[0].root(), "src#generated");
        assert_eq!(config.sources()[0].logical_path(), "main.ko");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_manifest_with_leading_utf8_bom() {
        let dir = temp_dir("utf8_bom");
        fs::create_dir_all(dir.join("src")).expect("src dir");
        fs::write(
            dir.join("project.toml"),
            "\u{FEFF}schema = \"koven.project\"\nversion = 1\n\n[project]\nname = \"demo\"\nsource-roots = [\"src\"]\n",
        )
        .expect("manifest");
        fs::write(dir.join("src/main.ko"), "fun main(): Int = 1\n").expect("main");

        let config = discover_at(&dir, None)
            .expect("load manifest with leading UTF-8 BOM")
            .expect("some config");
        assert_eq!(config.sources().len(), 1);
        assert_eq!(config.sources()[0].logical_path(), "main.ko");
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod multi_project_tests {
    use super::*;

    #[test]
    fn graph_tables_in_every_toml_spelling_require_the_compiler() {
        for graph in [
            "['dependencies']\nlib={path='../lib'}",
            "dependencies.lib.path='../lib'",
            "workspace = { members = ['app'] }",
        ] {
            let text = format!(
                "schema='koven.project'\nversion=1\n{graph}\n[project]\nname='app'\nsource-roots=['src']\n"
            );
            let dir =
                std::env::temp_dir().join(format!("koven-graph-invalid-{}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("project.toml"), text).unwrap();
            let result = discover_at(&dir, None);
            fs::remove_dir_all(&dir).unwrap();
            assert!(
                result.unwrap_err().to_string().contains("multi-project"),
                "{graph}"
            );
        }
    }
}

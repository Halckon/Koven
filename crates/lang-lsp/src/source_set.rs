//! 显式 source-set 与项目图初始化输入的严格解析与规范化。

mod graph;

use std::{
    collections::BTreeSet,
    error::Error,
    fmt,
    path::{Path, PathBuf},
};

use lang_frontend::{
    lexer::{LexemeKind, TokenKind, lex},
    source::SourceMap,
};
use lsp_types::Uri;
use serde_json::{Map, Value};

use crate::workspace_manifest::{canonical_file_path, client_file_uri, file_uri_to_path};

const SOURCE_SET_FIELDS: [&str; 4] = ["schema", "version", "roots", "sources"];
const SOURCE_FIELDS: [&str; 4] = ["root", "logicalPath", "uri", "text"];

/// 已验证并按稳定源码键排序的 source-set base snapshot。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SourceSetConfig {
    membership: SourceSetMembership,
    sources: Vec<BaseSource>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum SourceSetMembership {
    Roots(BTreeSet<String>),
    Graph(graph::ProjectGraph),
}

impl SourceSetConfig {
    /// 从初始化选项中选择唯一显式输入，两项均缺席时保留 legacy 模式。
    pub(crate) fn from_initialization_options(
        options: Option<&Value>,
    ) -> Result<Option<Self>, SourceSetConfigError> {
        let Some(Value::Object(options)) = options else {
            return Ok(None);
        };
        let Some(Value::Object(koven)) = options.get("koven") else {
            return Ok(None);
        };
        match (koven.get("sourceSet"), koven.get("sourceGraph")) {
            (Some(_), Some(_)) => Err(SourceSetConfigError::new(
                "koven.sourceSet and koven.sourceGraph cannot both be provided",
            )),
            (Some(source_set), None) => Self::parse(source_set).map(Some),
            (None, Some(graph)) => Self::parse_graph(graph).map(Some),
            (None, None) => Ok(None),
        }
    }

    /// 磁盘发现与显式图共享同一份 wire 校验。
    pub(crate) fn parse_graph(value: &Value) -> Result<Self, SourceSetConfigError> {
        graph::parse(value)
    }

    /// 直接从已构造的 ADR-0021 JSON 对象解析并验证 source-set。
    pub(crate) fn parse_value(value: &Value) -> Result<Self, SourceSetConfigError> {
        Self::parse(value)
    }

    fn parse(value: &Value) -> Result<Self, SourceSetConfigError> {
        let source_set = object(value, "koven.sourceSet")?;
        reject_unknown_fields(source_set, &SOURCE_SET_FIELDS, "koven.sourceSet")?;
        let schema_matches =
            string_field(source_set, "schema", "koven.sourceSet")? == "koven.lsp.source-set";
        let version = source_set.get("version").and_then(Value::as_u64);
        if let Err(err) =
            crate::source_set_kernel::validate_source_set_meta(schema_matches, version)
        {
            return Err(match err {
                crate::source_set_kernel::SourceSetMetaError::InvalidSchema => {
                    SourceSetConfigError::new(
                        "koven.sourceSet.schema must be \"koven.lsp.source-set\"",
                    )
                }
                crate::source_set_kernel::SourceSetMetaError::InvalidVersion => {
                    SourceSetConfigError::new("koven.sourceSet.version must be integer 1")
                }
            });
        }

        let roots_value = array_field(source_set, "roots", "koven.sourceSet")?;
        if roots_value.is_empty() {
            return Err(SourceSetConfigError::new(
                "koven.sourceSet.roots must not be empty",
            ));
        }
        let mut roots = BTreeSet::new();
        for (index, root) in roots_value.iter().enumerate() {
            let Some(root) = root.as_str() else {
                return Err(SourceSetConfigError::new(format!(
                    "koven.sourceSet.roots[{index}] must be a string"
                )));
            };
            if root.is_empty() {
                return Err(SourceSetConfigError::new(format!(
                    "koven.sourceSet.roots[{index}] must not be empty"
                )));
            }
            if !roots.insert(root.to_owned()) {
                return Err(SourceSetConfigError::new(format!(
                    "duplicate source root {root:?}"
                )));
            }
        }

        let source_values = array_field(source_set, "sources", "koven.sourceSet")?;
        let mut source_keys = BTreeSet::new();
        let mut uris = BTreeSet::new();
        let mut sources = Vec::with_capacity(source_values.len());
        for (index, value) in source_values.iter().enumerate() {
            let context = format!("koven.sourceSet.sources[{index}]");
            let source = object(value, &context)?;
            reject_unknown_fields(source, &SOURCE_FIELDS, &context)?;
            let root = string_field(source, "root", &context)?;
            if !roots.contains(root) {
                return Err(SourceSetConfigError::new(format!(
                    "{context}.root references unknown root {root:?}"
                )));
            }
            let base = BaseSource::parse(source, root, &context)?;
            if !source_keys.insert((base.root.clone(), base.logical_path.clone())) {
                return Err(SourceSetConfigError::new(format!(
                    "duplicate source key ({root:?}, {:?})",
                    base.logical_path
                )));
            }
            if !uris.insert(base.uri.as_str().to_owned()) {
                return Err(SourceSetConfigError::new(format!(
                    "duplicate source URI {:?}",
                    base.uri.as_str()
                )));
            }
            sources.push(base);
        }
        sources.sort_by(|left, right| left.key().cmp(&right.key()));
        Ok(Self {
            membership: SourceSetMembership::Roots(roots),
            sources,
        })
    }

    /// 图会话即使没有源码也保持显式输入模式。
    pub(crate) fn is_graph(&self) -> bool {
        matches!(self.membership, SourceSetMembership::Graph(_))
    }

    /// 按文档找到所属项目及其直接依赖；传统 source-set 没有项目归属。
    pub(crate) fn project_for_uri(&self, uri: &str) -> Option<(&str, &BTreeSet<String>)> {
        match &self.membership {
            SourceSetMembership::Graph(graph) => graph.project_for_uri(uri),
            SourceSetMembership::Roots(_) => None,
        }
    }

    /// 返回按项目（若有）、root、logicalPath 规范排序的 base sources。
    pub(crate) fn sources(&self) -> &[BaseSource] {
        &self.sources
    }

    /// 更新指定 URI 对应的 base 源码文本（供 `didSave` / `didChangeWatchedFiles` 同步磁盘状态）。
    pub(crate) fn update_base_text(&mut self, uri: &Uri, text: String) -> bool {
        if let Some(source) = self
            .sources
            .iter_mut()
            .find(|s| s.uri.as_str() == uri.as_str())
        {
            source.text = text;
            true
        } else {
            false
        }
    }
}

/// 磁盘发现的源集按规范路径识别同一文件；显式输入没有登记路径，始终只按 URI 匹配。
impl SourceSetConfig {
    /// 登记各源的规范路径，并把客户端根目录下的 URI 换成客户端的拼写。
    pub(crate) fn bind_disk_paths(&mut self, root: &Path, client_root: &Uri) {
        let single_root = matches!(self.membership, SourceSetMembership::Roots(_));
        for index in 0..self.sources.len() {
            // 发现阶段由规范路径生成 URI，解码即得规范路径。
            let Some(path) = file_uri_to_path(&self.sources[index].uri) else {
                continue;
            };
            let relative = single_root
                .then(|| {
                    client_source_relative(
                        &self.sources[index].root,
                        &self.sources[index].logical_path,
                    )
                })
                .flatten()
                .or_else(|| path.strip_prefix(root).ok().map(Path::to_path_buf));
            if let Some(relative) = relative
                && let Some(uri) = client_file_uri(client_root, &relative)
            {
                self.set_uri(index, uri);
            }
            self.sources[index].discovered_uri = Some(self.sources[index].uri.clone());
            self.sources[index].disk_path = Some(path);
        }
    }

    /// 查找与 `uri` 指向同一磁盘文件的源所用的 URI。
    pub(crate) fn uri_on_disk(&self, uri: &Uri) -> Option<&Uri> {
        self.index_on_disk(uri)
            .map(|index| &self.sources[index].uri)
    }

    /// 以客户端拼写替换同一磁盘文件的 URI，返回旧 URI；没有变化时返回 `None`。
    pub(crate) fn adopt_uri(&mut self, uri: &Uri) -> Option<Uri> {
        let index = self.index_on_disk(uri)?;
        (self.sources[index].uri.as_str() != uri.as_str()).then(|| self.set_uri(index, uri.clone()))
    }

    /// 关闭由客户端拼写采纳的文档时，恢复发现阶段记录的 URI，返回恢复后的 URI。
    pub(crate) fn restore_discovered_uri(&mut self, uri: &Uri) -> Option<Uri> {
        let index = self
            .sources
            .iter()
            .position(|source| source.uri.as_str() == uri.as_str())?;
        let discovered = self.sources[index].discovered_uri.clone()?;
        (self.sources[index].uri.as_str() != discovered.as_str()).then(|| {
            self.set_uri(index, discovered.clone());
            discovered
        })
    }

    /// 是否有源位于该磁盘目录下；目录本身可以已被删除。
    pub(crate) fn contains_disk_directory(&self, directory: &Uri) -> bool {
        self.has_disk_paths()
            && canonical_file_path(directory).is_some_and(|directory| {
                self.sources.iter().any(|source| {
                    source
                        .disk_path
                        .as_ref()
                        .is_some_and(|path| path.starts_with(&directory))
                })
            })
    }

    pub(crate) fn has_disk_paths(&self) -> bool {
        self.sources.iter().any(|source| source.disk_path.is_some())
    }

    fn index_on_disk(&self, uri: &Uri) -> Option<usize> {
        if !self.has_disk_paths() {
            return None;
        }
        let path = canonical_file_path(uri)?;
        self.sources
            .iter()
            .position(|source| source.disk_path.as_ref() == Some(&path))
    }

    fn set_uri(&mut self, index: usize, uri: Uri) -> Uri {
        if let SourceSetMembership::Graph(graph) = &mut self.membership {
            graph.rename_uri(self.sources[index].uri.as_str(), uri.as_str());
        }
        std::mem::replace(&mut self.sources[index].uri, uri)
    }
}

/// 将单项目 `project.toml` 中的相对源根与逻辑路径拼成客户端根目录下的相对路径。
/// 含 `..` 或绝对前缀时返回 `None`，回退到规范路径裁剪。
fn client_source_relative(root_rel: &str, logical_path: &str) -> Option<PathBuf> {
    use std::path::Component;
    let mut relative = PathBuf::new();
    for component in Path::new(root_rel).components() {
        match component {
            Component::CurDir => {}
            Component::Normal(segment) => relative.push(segment),
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    relative.push(logical_path);
    Some(relative)
}

/// source-set 中一份不可变 base source。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BaseSource {
    root: String,
    logical_path: String,
    uri: Uri,
    text: String,
    /// 仅磁盘发现的源登记发现阶段 URI，关闭采纳的客户端拼写后恢复。
    discovered_uri: Option<Uri>,
    /// 仅磁盘发现的源登记规范路径。
    disk_path: Option<PathBuf>,
}

impl BaseSource {
    fn parse(
        item: &Map<String, Value>,
        root: &str,
        context: &str,
    ) -> Result<Self, SourceSetConfigError> {
        let path = string_field(item, "logicalPath", context)?;
        validate_logical_path(path, context)?;
        Ok(Self {
            root: root.to_owned(),
            logical_path: path.to_owned(),
            uri: absolute_uri(item, "uri", context)?,
            text: string_field(item, "text", context)?.to_owned(),
            discovered_uri: None,
            disk_path: None,
        })
    }

    fn key(&self) -> (&str, &str) {
        (&self.root, &self.logical_path)
    }

    /// 返回稳定 root identity。
    pub(crate) fn root(&self) -> &str {
        &self.root
    }

    /// 返回 root 内逻辑路径。
    pub(crate) fn logical_path(&self) -> &str {
        &self.logical_path
    }

    /// 返回只用于 LSP 展示和事件定位的绝对 URI。
    pub(crate) const fn uri(&self) -> &Uri {
        &self.uri
    }

    /// 返回 host 提供的不可变 base text。
    pub(crate) fn text(&self) -> &str {
        &self.text
    }
}

fn absolute_uri(
    item: &Map<String, Value>,
    field: &str,
    context: &str,
) -> Result<Uri, SourceSetConfigError> {
    let uri: Uri = string_field(item, field, context)?
        .parse()
        .map_err(|error| {
            SourceSetConfigError::new(format!("{context}.{field} is invalid: {error}"))
        })?;
    if uri.scheme().is_none() {
        return Err(SourceSetConfigError::new(format!(
            "{context}.{field} must be absolute"
        )));
    }
    Ok(uri)
}

fn validate_logical_path(path: &str, context: &str) -> Result<(), SourceSetConfigError> {
    if !crate::source_set_kernel::logical_path_bytes_valid(path.as_bytes()) {
        return Err(SourceSetConfigError::new(format!(
            "{context}.logicalPath must be a relative slash-separated .ko path without empty, . or .. segments"
        )));
    }
    let segments = path.split('/').collect::<Vec<_>>();
    for segment in &segments[..segments.len() - 1] {
        if !is_koven_identifier(segment)? {
            return Err(SourceSetConfigError::new(format!(
                "{context}.logicalPath package segment {segment:?} is not a Koven identifier"
            )));
        }
    }
    Ok(())
}

fn is_koven_identifier(segment: &str) -> Result<bool, SourceSetConfigError> {
    let mut sources = SourceMap::new();
    let source = sources
        .add_source("<lsp-logical-path-segment>", segment)
        .map_err(|error| SourceSetConfigError::new(error.to_string()))?;
    let lexed = lex(&sources, source)
        .map_err(|error| SourceSetConfigError::new(format!("could not validate path: {error}")))?;
    Ok(lexed.diagnostics().is_empty()
        && matches!(
            lexed.lexemes(),
            [lexeme, eof]
                if lexeme.kind() == LexemeKind::Token(TokenKind::Identifier)
                    && eof.kind() == LexemeKind::Eof
        ))
}

fn object<'a>(
    value: &'a Value,
    context: &str,
) -> Result<&'a Map<String, Value>, SourceSetConfigError> {
    value
        .as_object()
        .ok_or_else(|| SourceSetConfigError::new(format!("{context} must be an object")))
}

fn reject_unknown_fields(
    object: &Map<String, Value>,
    expected: &[&str],
    context: &str,
) -> Result<(), SourceSetConfigError> {
    if let Some(field) = object
        .keys()
        .find(|field| !expected.contains(&field.as_str()))
    {
        return Err(SourceSetConfigError::new(format!(
            "{context} contains unknown field {field:?}"
        )));
    }
    Ok(())
}

fn string_field<'a>(
    object: &'a Map<String, Value>,
    field: &str,
    context: &str,
) -> Result<&'a str, SourceSetConfigError> {
    object
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| SourceSetConfigError::new(format!("{context}.{field} must be a string")))
}

fn array_field<'a>(
    object: &'a Map<String, Value>,
    field: &str,
    context: &str,
) -> Result<&'a [Value], SourceSetConfigError> {
    object
        .get(field)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| SourceSetConfigError::new(format!("{context}.{field} must be an array")))
}

/// 初始化时的显式源码输入不符合其 wire 合同。
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SourceSetConfigError(String);

impl SourceSetConfigError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for SourceSetConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for SourceSetConfigError {}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::SourceSetConfig;

    #[test]
    fn source_set_initialization_normalizes_roots_and_sources_without_reading_uris() {
        let options = json!({
            "unrelated": true,
            "koven": {
                "other": { "ignored": true },
                "sourceSet": {
                    "schema": "koven.lsp.source-set",
                    "version": 1,
                    "roots": ["generated", "main"],
                    "sources": [
                        {
                            "root": "main",
                            "logicalPath": "q/use.ko",
                            "uri": "untitled:/does-not-exist/use.ko",
                            "text": "package q"
                        },
                        {
                            "root": "generated",
                            "logicalPath": "p/api.ko",
                            "uri": "file:///definitely/not/on/disk/api.ko",
                            "text": "package p"
                        }
                    ]
                }
            }
        });

        let config = SourceSetConfig::from_initialization_options(Some(&options))
            .expect("valid source set")
            .expect("source-set mode");
        assert_eq!(
            config.membership,
            super::SourceSetMembership::Roots(["generated".to_owned(), "main".to_owned()].into())
        );
        assert!(!config.is_graph());
        assert!(
            config
                .project_for_uri(config.sources[0].uri.as_str())
                .is_none()
        );
        assert_eq!(config.sources[0].root, "generated");
        assert_eq!(config.sources[0].logical_path, "p/api.ko");
        assert_eq!(config.sources[0].text, "package p");
        assert_eq!(
            config.sources[1].uri.as_str(),
            "untitled:/does-not-exist/use.ko"
        );
    }

    #[test]
    fn source_set_initialization_preserves_legacy_when_option_is_absent() {
        assert!(
            SourceSetConfig::from_initialization_options(None)
                .expect("legacy options")
                .is_none()
        );
        assert!(
            SourceSetConfig::from_initialization_options(Some(&json!({
                "other": true,
                "koven": { "sibling": 1 }
            })))
            .expect("unrelated options")
            .is_none()
        );
    }

    #[test]
    fn source_set_initialization_rejects_schema_version_shape_and_unknown_fields() {
        for source_set in [
            json!(null),
            json!({"schema": "wrong", "version": 1, "roots": ["main"], "sources": []}),
            json!({"schema": "koven.lsp.source-set", "version": 2, "roots": ["main"], "sources": []}),
            json!({"schema": "koven.lsp.source-set", "version": 1, "roots": ["main"], "sources": [], "extra": true}),
        ] {
            let options = json!({"koven": {"sourceSet": source_set}});
            assert!(
                SourceSetConfig::from_initialization_options(Some(&options)).is_err(),
                "must reject {options}"
            );
        }
    }

    #[test]
    fn source_set_initialization_rejects_invalid_roots_keys_paths_and_uris() {
        let valid_source = json!({
            "root": "main",
            "logicalPath": "p/main.ko",
            "uri": "file:///workspace/main.ko",
            "text": "package p"
        });
        let cases = [
            (json!([]), json!([valid_source.clone()])),
            (json!(["main", "main"]), json!([])),
            (
                json!(["main"]),
                json!([{
                    "root": "other",
                    "logicalPath": "p/main.ko",
                    "uri": "file:///workspace/main.ko",
                    "text": "package p"
                }]),
            ),
            (
                json!(["main"]),
                json!([{
                    "root": "main",
                    "logicalPath": "../main.ko",
                    "uri": "file:///workspace/main.ko",
                    "text": "package p"
                }]),
            ),
            (
                json!(["main"]),
                json!([{
                    "root": "main",
                    "logicalPath": "p/main.ko",
                    "uri": "relative/main.ko",
                    "text": "package p"
                }]),
            ),
            (
                json!(["main"]),
                json!([{
                    "root": "main",
                    "logicalPath": "bad-segment/main.ko",
                    "uri": "file:///workspace/main.ko",
                    "text": "package p"
                }]),
            ),
        ];
        for (roots, sources) in cases {
            let options = json!({
                "koven": {"sourceSet": {
                    "schema": "koven.lsp.source-set",
                    "version": 1,
                    "roots": roots,
                    "sources": sources
                }}
            });
            assert!(
                SourceSetConfig::from_initialization_options(Some(&options)).is_err(),
                "must reject {options}"
            );
        }
    }

    #[test]
    fn source_set_initialization_rejects_duplicate_keys_and_uris() {
        let first = json!({
            "root": "main",
            "logicalPath": "p/one.ko",
            "uri": "file:///workspace/one.ko",
            "text": ""
        });
        for duplicate in [
            json!({
                "root": "main",
                "logicalPath": "p/one.ko",
                "uri": "file:///workspace/two.ko",
                "text": ""
            }),
            json!({
                "root": "main",
                "logicalPath": "p/two.ko",
                "uri": "file:///workspace/one.ko",
                "text": ""
            }),
        ] {
            let options = json!({"koven": {"sourceSet": {
                "schema": "koven.lsp.source-set",
                "version": 1,
                "roots": ["main"],
                "sources": [first.clone(), duplicate]
            }}});
            assert!(SourceSetConfig::from_initialization_options(Some(&options)).is_err());
        }
    }
}

#[cfg(test)]
#[path = "source_set/graph_tests.rs"]
mod graph_tests;

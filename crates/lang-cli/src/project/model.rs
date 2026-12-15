use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

/// 从 version 1 manifest 加载的不可变本地项目 source-set snapshot。
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ProjectSourceSet {
    name: String,
    dependencies: BTreeMap<String, BTreeSet<String>>,
    manifests: Vec<(String, PathBuf)>,
    roots: Vec<ProjectSourceRoot>,
    sources: Vec<ProjectSource>,
    test_roots: Vec<ProjectSourceRoot>,
}

impl ProjectSourceSet {
    pub(super) fn new(
        name: String,
        dependencies: BTreeMap<String, BTreeSet<String>>,
        manifests: Vec<(String, PathBuf)>,
        roots: Vec<ProjectSourceRoot>,
        sources: Vec<ProjectSource>,
        test_roots: Vec<ProjectSourceRoot>,
    ) -> Self {
        Self {
            name,
            dependencies,
            manifests,
            roots,
            sources,
            test_roots,
        }
    }

    /// 返回 manifest 中的展示名称；它不参与 Koven package identity。
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn direct_dependencies(&self) -> &BTreeMap<String, BTreeSet<String>> {
        &self.dependencies
    }

    /// Dependencies precede consumers; names break ties in each topological layer.
    pub(crate) fn project_manifests(&self) -> &[(String, PathBuf)] {
        &self.manifests
    }

    pub(crate) fn manifest_paths(&self) -> impl ExactSizeIterator<Item = &Path> {
        self.manifests.iter().map(|(_, path)| path.as_path())
    }

    /// 返回按项目名和 root identity 排序的 source roots。
    pub(crate) fn roots(&self) -> &[ProjectSourceRoot] {
        &self.roots
    }

    /// 返回清单声明的测试根，包括生产模式未枚举的根。
    pub(crate) fn test_roots(&self) -> &[ProjectSourceRoot] {
        &self.test_roots
    }

    /// 返回按 `(project, root identity, logical path)` 排序的源码输入。
    pub(crate) fn sources(&self) -> &[ProjectSource] {
        &self.sources
    }
}

/// 一个 manifest-relative source root。
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ProjectSourceRoot {
    owner: String,
    identity: String,
    presentation_path: PathBuf,
}

impl ProjectSourceRoot {
    pub(super) fn new(owner: String, identity: String, presentation_path: PathBuf) -> Self {
        Self {
            owner,
            identity,
            presentation_path,
        }
    }

    pub(crate) fn owner(&self) -> &str {
        &self.owner
    }

    /// 返回所属项目中原始的 root identity。
    pub(crate) fn identity(&self) -> &str {
        &self.identity
    }

    /// 返回用于错误和工具展示的宿主路径；它不参与 source identity。
    pub(crate) fn presentation_path(&self) -> &Path {
        &self.presentation_path
    }
}

/// 一份已经读取且通过 UTF-8 校验的 Koven 源码输入。
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ProjectSource {
    owner: String,
    root_identity: String,
    logical_path: String,
    presentation_path: PathBuf,
    text: String,
}

impl ProjectSource {
    pub(super) fn new(
        owner: String,
        root_identity: String,
        logical_path: String,
        presentation_path: PathBuf,
        text: String,
    ) -> Self {
        Self {
            owner,
            root_identity,
            logical_path,
            presentation_path,
            text,
        }
    }

    pub(crate) fn owner(&self) -> &str {
        &self.owner
    }

    /// 返回所属项目中原始的 root identity。
    pub(crate) fn root_identity(&self) -> &str {
        &self.root_identity
    }

    /// 返回 root-relative、使用 `/` 分隔的逻辑源码路径。
    pub(crate) fn logical_path(&self) -> &str {
        &self.logical_path
    }

    /// 返回用于错误和工具展示的宿主路径；它不参与 source identity。
    pub(crate) fn presentation_path(&self) -> &Path {
        &self.presentation_path
    }

    /// 返回已经验证为 UTF-8 的完整源码文本。
    pub(crate) fn text(&self) -> &str {
        &self.text
    }
}

//! Project 宿主输入、路径保护与共同 Unit 编排的薄适配。

use std::{
    collections::HashSet,
    error::Error,
    fmt, fs, io,
    path::{Path, PathBuf},
};

use lang_frontend::{
    analysis::{UnitNameSnapshot, UnitSourceDescriptor, analyze_unit_names},
    source::{SourceId, SourceMap},
    type_checking::{TypeEnvironment, standard_environments},
};

use lang_codegen::OptimizationProfile;

use crate::{
    project::{ProjectLoadError, ProjectMode, ProjectSourceSet, load_project_sources},
    unit_build::{UnitBuildError, UnitEntrySelection, emit_unit_object_with_profile},
};

/// Project 专有的宿主失败；共同阶段只包装唯一 Unit 错误。
#[derive(Debug)]
pub(crate) enum ProjectBuildError {
    Project(ProjectLoadError),
    Unit(UnitBuildError),
    InvalidPaths(String),
    InspectPath { path: PathBuf, kind: io::ErrorKind },
}

impl fmt::Display for ProjectBuildError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Project(error) => write!(formatter, "project load failed: {error}"),
            Self::Unit(UnitBuildError::ProjectEntry(error)) => {
                write!(formatter, "project {error}")
            }
            Self::Unit(error) => error.fmt(formatter),
            Self::InvalidPaths(detail) => formatter.write_str(detail),
            Self::InspectPath { path, kind } => write!(
                formatter,
                "cannot inspect project output path {}: {kind}",
                path.display()
            ),
        }
    }
}

impl Error for ProjectBuildError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Unit(error) => Some(error),
            _ => None,
        }
    }
}

impl From<UnitBuildError> for ProjectBuildError {
    fn from(error: UnitBuildError) -> Self {
        Self::Unit(error)
    }
}

/// 加载显式 project、完成 validated unit frontend，并按指定优化配置生成一个 project-owned object。
pub(crate) fn emit_project_object_with_profile(
    manifest: &Path,
    selector: &[String],
    object: &Path,
    protected_outputs: &[&Path],
    profile: OptimizationProfile,
) -> Result<(), ProjectBuildError> {
    let prepared = prepare_project_unit(manifest, protected_outputs, false)?;
    emit_unit_object_with_profile(
        &prepared.snapshot,
        &prepared.types,
        UnitEntrySelection::Project {
            selector,
            root_sources: &prepared.root_sources,
            resource_sources: prepared.resource_sources.as_ref(),
        },
        object,
        profile,
    )
    .map_err(ProjectBuildError::Unit)
}

/// 加载显式 project、完成 validated unit frontend，并生成多根导出的 C ABI 库 object。
pub(crate) fn emit_project_c_library_object(
    manifest: &Path,
    exports: &[(Vec<String>, String)],
    object: &Path,
    protected_outputs: &[&Path],
) -> Result<lang_codegen::c_abi::CLibraryExportPlan, ProjectBuildError> {
    let prepared = prepare_project_unit(manifest, protected_outputs, false)?;
    crate::unit_build::emit_project_c_library_object(
        &prepared.snapshot,
        &prepared.types,
        &prepared.root_sources,
        exports,
        object,
    )
    .map_err(ProjectBuildError::Unit)
}

pub(crate) struct PreparedProjectUnit {
    pub(crate) root_sources: Vec<SourceId>,
    pub(crate) snapshot: UnitNameSnapshot,
    pub(crate) types: TypeEnvironment,
    pub(crate) test_sources: HashSet<SourceId>,
    pub(crate) resource_sources: Option<ProjectResourceSources>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct GuardedUserQuad([SourceId; 4]);

impl GuardedUserQuad {
    pub(crate) fn from_user_registry(
        mode: ProjectMode,
        has_dependencies: bool,
        user_count: usize,
        root_sources: &[SourceId],
    ) -> Option<Self> {
        let [a, b, c, d] = root_sources else {
            return None;
        };
        let roots = [*a, *b, *c, *d];
        (mode == ProjectMode::Production
            && !has_dependencies
            && user_count == roots.len()
            && roots
                .iter()
                .enumerate()
                .all(|(i, id)| !roots[..i].contains(id)))
        .then_some(Self(roots))
    }

    // The independent FE contract must authenticate which call targets and
    // which owner each arm uses; this guard only authenticates their exact
    // distinct physical source set against the host-issued production IDs.
    pub(crate) fn contains_resolved_sources(self, caller: SourceId, sinks: [SourceId; 3]) -> bool {
        let [a, b, c] = sinks;
        let resolved = [caller, a, b, c];
        resolved
            .iter()
            .enumerate()
            .all(|(i, id)| !resolved[..i].contains(id) && self.0.contains(id))
    }
}

#[derive(Debug)]
pub(crate) struct ProjectResourceSources {
    pub(crate) user_pair: Option<[SourceId; 2]>,
    // Only the complementary two-arm receipt may use this production triple.
    pub(crate) complementary_user_triple: Option<[SourceId; 3]>,
    pub(crate) guarded_user_quad: Option<GuardedUserQuad>,
    pub(crate) users: Vec<SourceId>,
    pub(crate) standard: Vec<SourceId>,
    // Host-issued root source IDs for production only; test discovery never gets this capability.
    pub(crate) production_loop_roots: Option<Vec<SourceId>>,
    /// Exact embedded builtin Result source authorized during registry setup.
    pub(crate) builtin_result: Option<SourceId>,
}

/// 加载显式 project source set，追加标准源并完成名称前缀；build/run 与 `check` 共用。
pub(crate) fn prepare_project_unit(
    manifest: &Path,
    protected_outputs: &[&Path],
    qualify_source_names: bool,
) -> Result<PreparedProjectUnit, ProjectBuildError> {
    prepare_unit(
        manifest,
        protected_outputs,
        ProjectMode::Production,
        qualify_source_names,
    )
}

/// 从同一次装载保留测试源身份，后续枚举与逐例发射可借用这份快照。
pub(crate) fn prepare_test_project_unit(
    manifest: &Path,
) -> Result<PreparedProjectUnit, ProjectBuildError> {
    prepare_unit(manifest, &[], ProjectMode::Test, false)
}

fn prepare_unit(
    manifest: &Path,
    protected_outputs: &[&Path],
    mode: ProjectMode,
    qualify_source_names: bool,
) -> Result<PreparedProjectUnit, ProjectBuildError> {
    let project = load_project_sources(manifest, mode).map_err(ProjectBuildError::Project)?;
    if mode == ProjectMode::Production {
        validate_project_paths(&project, protected_outputs)?;
    }
    let mut test_sources = HashSet::new();
    let mut sources = SourceMap::new();
    let mut descriptors = Vec::with_capacity(project.sources().len());
    let mut root_sources = Vec::new();
    let has_dependencies = project.project_manifests().len() > 1;
    for source in project.sources() {
        let local_path = format!("{}/{}", source.root_identity(), source.logical_path());
        let source_name = if has_dependencies || qualify_source_names {
            format!("{}:{local_path}", source.owner())
        } else {
            local_path
        };
        // 不将宿主物理路径用作项目逻辑身份或诊断名称。
        let file_path = fs::canonicalize(source.presentation_path()).map_err(|error| {
            ProjectBuildError::InvalidPaths(format!(
                "cannot resolve project debug source path {}: {:?}",
                source.presentation_path().display(),
                error.kind(),
            ))
        })?;
        let file_name = file_path.to_str().ok_or_else(|| {
            ProjectBuildError::InvalidPaths("project debug source path is not UTF-8".to_owned())
        })?;
        let source_id = sources
            .add_source_with_file_name(source_name, source.text(), file_name)
            .map_err(UnitBuildError::Source)?;
        // Root names are local to a project. Dependencies may use the same
        // spelling for production sources, and the graph is in dependency order.
        if mode == ProjectMode::Test
            && source.owner() == project.name()
            && project.test_roots().iter().any(|root| {
                root.owner() == source.owner() && root.identity() == source.root_identity()
            })
        {
            test_sources.insert(source_id);
        }
        if source.owner() == project.name() {
            root_sources.push(source_id);
        }
        let descriptor =
            UnitSourceDescriptor::new(source.root_identity(), source.logical_path(), source_id);
        descriptors.push(if has_dependencies {
            descriptor.with_project(
                source.owner(),
                &project.direct_dependencies()[source.owner()],
            )
        } else {
            descriptor
        });
    }
    let user_count = descriptors.len();
    let guarded_user_quad =
        GuardedUserQuad::from_user_registry(mode, has_dependencies, user_count, &root_sources);
    // Classify only the IDs assigned to explicit user inputs, not root names
    // or path labels that the added embedded sources may also resemble.
    let user_pair =
        if lang_cli_kernel::project_path_guard::project_user_pair_enabled(descriptors.len()) {
            Some([descriptors[0].source_id(), descriptors[1].source_id()])
        } else if mode == ProjectMode::Test {
            // Keep the entire unit for checking. Only the production pair may
            // supply resource facts when additional test inputs are present.
            let mut production = descriptors
                .iter()
                .map(UnitSourceDescriptor::source_id)
                .filter(|id| !test_sources.contains(id));
            match (production.next(), production.next(), production.next()) {
                (Some(a), Some(b), None) => Some([a, b]),
                _ => None,
            }
        } else {
            None
        };
    let (mut name_environment, mut type_environment) = standard_environments();
    crate::standard_sources::append_project_standard_sources(
        &mut sources,
        &mut descriptors,
        &mut name_environment,
        &mut type_environment,
        mode,
    )?;
    // Capture host-issued identities before name analysis sorts the descriptors.
    // A user root or path resembling a standard source confers no authority.
    let admits_standard = user_count == 1
        || lang_cli_kernel::project_path_guard::project_user_pair_enabled(user_count);
    let complementary_user_triple = match root_sources.as_slice() {
        [body, first, second]
            if mode == ProjectMode::Production && !has_dependencies && user_count == 3 =>
        {
            Some([*body, *first, *second])
        }
        _ => None,
    };
    let resource_sources = (admits_standard
        || user_pair.is_some()
        || complementary_user_triple.is_some()
        || guarded_user_quad.is_some())
    .then(|| {
        let (users, standard) = descriptors.split_at(user_count);
        // The test-only production pair does not widen the standard-source gate.
        let (users, standard) = if admits_standard {
            (
                users.iter().map(|source| source.source_id()).collect(),
                standard.iter().map(|source| source.source_id()).collect(),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        let builtin_result = name_environment
            .builtin_source()
            .filter(|id| standard.contains(id) && !users.contains(id));
        ProjectResourceSources {
            user_pair,
            complementary_user_triple,
            guarded_user_quad,
            users,
            standard,
            production_loop_roots: (mode == ProjectMode::Production
                && complementary_user_triple.is_none()
                && guarded_user_quad.is_none())
            .then(|| root_sources.clone()),
            builtin_result,
        }
    });
    let snapshot =
        analyze_unit_names(sources, descriptors, name_environment).map_err(UnitBuildError::from)?;
    Ok(PreparedProjectUnit {
        root_sources,
        snapshot,
        types: type_environment,
        test_sources,
        resource_sources,
    })
}

fn validate_project_paths(
    project: &ProjectSourceSet,
    outputs: &[&Path],
) -> Result<(), ProjectBuildError> {
    let manifests = project
        .manifest_paths()
        .map(|path| {
            fs::canonicalize(path).map_err(|error| ProjectBuildError::InspectPath {
                path: path.to_path_buf(),
                kind: error.kind(),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let sources = project
        .sources()
        .iter()
        .map(|source| {
            fs::canonicalize(source.presentation_path()).map_err(|error| {
                ProjectBuildError::InspectPath {
                    path: source.presentation_path().to_path_buf(),
                    kind: error.kind(),
                }
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let roots = project
        .roots()
        .iter()
        .map(|root| {
            fs::canonicalize(root.presentation_path()).map_err(|error| {
                ProjectBuildError::InspectPath {
                    path: root.presentation_path().to_path_buf(),
                    kind: error.kind(),
                }
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    for output in outputs {
        if let Ok(output) = fs::canonicalize(output)
            && lang_cli_kernel::project_path_guard::decide_project_output_guard(
                manifests.contains(&output),
                sources.contains(&output),
                false,
                false,
            ) == lang_cli_kernel::project_path_guard::ProjectOutputGuard::OverlapsInput
        {
            return Err(ProjectBuildError::InvalidPaths(format!(
                "project output overlaps manifest or source: {}",
                output.display()
            )));
        }
        let is_ko = output.extension().is_some_and(|ext| {
            lang_cli_kernel::project_ko_output_guard::is_ko_extension_bytes(ext.as_encoded_bytes())
        });
        if is_ko {
            let parent = output
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            let canonical_parent =
                fs::canonicalize(parent).map_err(|error| ProjectBuildError::InspectPath {
                    path: parent.to_path_buf(),
                    kind: error.kind(),
                })?;
            let inside_root = roots.iter().any(|root| canonical_parent.starts_with(root))
                || project.test_roots().iter().any(|root| {
                    let path = root.presentation_path();
                    canonical_parent.starts_with(path)
                        || fs::canonicalize(path)
                            .is_ok_and(|physical| canonical_parent.starts_with(physical))
                });
            if lang_cli_kernel::project_ko_output_guard::ko_output_enters_source_discovery(
                is_ko,
                inside_root,
            ) {
                return Err(ProjectBuildError::InvalidPaths(format!(
                    "project output would enter the next source discovery: {}",
                    output.display()
                )));
            }
        }
    }
    Ok(())
}

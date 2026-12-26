//! Local dependencies are directed edges. Workspace membership selects projects without adding edges.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use super::{
    ProjectLoadError, error::IoOperation, manifest::ProjectManifest, manifest_directory,
    read_manifest,
};

pub(super) struct ProjectGraph {
    pub(super) root_name: String,
    pub(super) nodes: Vec<(PathBuf, ProjectManifest)>,
}

fn canonical(path: &Path) -> Result<PathBuf, ProjectLoadError> {
    fs::canonicalize(path).map_err(|error| {
        ProjectLoadError::io(IoOperation::CanonicalizeProject, path.to_owned(), error)
    })
}

fn project_required(path: &Path) -> ProjectLoadError {
    ProjectLoadError::Graph(format!(
        "{} is a workspace without a root project; select a workspace member",
        path.display()
    ))
}

/// Explicit workspace members are independent compilation roots; a mixed root includes itself.
pub fn load_workspace_members(path: &Path) -> Result<Vec<(String, PathBuf)>, ProjectLoadError> {
    let directory = manifest_directory(path);
    let boundary = canonical(directory)?;
    if !canonical(path)?.starts_with(&boundary) {
        return Err(ProjectLoadError::Graph(
            "workspace manifest escapes the workspace directory".to_owned(),
        ));
    }
    let manifest = read_manifest(path)?;
    let names = manifest.members.ok_or_else(|| {
        ProjectLoadError::Graph(format!("{} does not declare [workspace]", path.display()))
    })?;
    let mut seen = BTreeSet::new();
    let mut members = BTreeMap::new();
    if let Some(root) = manifest.project {
        seen.insert(boundary.clone());
        members.insert(root.name, path.to_owned());
    }
    for relative in names {
        let mut member = directory.to_owned();
        let mut physical = boundary.clone();
        for segment in relative.split('/') {
            member.push(segment);
            physical = canonical(&member)?;
            if !physical.starts_with(&boundary) {
                return Err(member_escape(&relative));
            }
        }
        let member_path = member.join("project.toml");
        if !canonical(&member_path)?.starts_with(&boundary) {
            return Err(member_escape(&relative));
        }
        if !seen.insert(physical) {
            return Err(ProjectLoadError::Graph(format!(
                "duplicate workspace member {relative:?}"
            )));
        }
        let project = read_manifest(&member_path)?
            .project
            .ok_or_else(|| project_required(&member_path))?;
        if let Some(other) = members.insert(project.name.clone(), member_path.clone()) {
            return Err(name_conflict(&project.name, &other, &member_path));
        }
    }
    Ok(members.into_iter().collect())
}

fn member_escape(relative: &str) -> ProjectLoadError {
    ProjectLoadError::Graph(format!(
        "workspace member {relative:?} escapes the workspace directory"
    ))
}

fn name_conflict(name: &str, first: &Path, second: &Path) -> ProjectLoadError {
    ProjectLoadError::Graph(format!(
        "duplicate project name {name:?} in {} and {}",
        first.display(),
        second.display()
    ))
}

fn dependency_matches(expected: &str, actual: &str, path: &Path) -> Result<(), ProjectLoadError> {
    if expected == actual {
        return Ok(());
    }
    Err(ProjectLoadError::Graph(format!(
        "dependency {expected:?} refers to project {actual:?} in {}",
        path.display()
    )))
}

pub(super) struct LocalGraph {
    pub(super) root_name: String,
    pub(super) nodes: BTreeMap<String, (PathBuf, ProjectManifest)>,
}

/// Resolve only mutable path edges before reading the root lock or any remote source.
pub(super) fn local_graph(path: &Path) -> Result<LocalGraph, ProjectLoadError> {
    let manifest = read_manifest(path)?;
    let project = manifest.project.ok_or_else(|| project_required(path))?;
    let root_name = project.name.clone();
    let mut physical_names =
        BTreeMap::from([(canonical(manifest_directory(path))?, root_name.clone())]);
    let mut nodes = BTreeMap::<String, (PathBuf, ProjectManifest)>::new();
    let mut pending = vec![(path.to_owned(), project)];
    while let Some((path, project)) = pending.pop() {
        for (name, relative) in &project.dependencies {
            let super::manifest::Dependency::Path(relative) = relative else {
                continue;
            };
            let dir = manifest_directory(&path).join(relative);
            let physical = canonical(&dir)?;
            let manifest = physical.join("project.toml");
            if let Some(actual) = physical_names.get(&physical) {
                dependency_matches(name, actual, &manifest)?;
                continue;
            }
            let project = read_manifest(&manifest)?
                .project
                .ok_or_else(|| project_required(&manifest))?;
            dependency_matches(name, &project.name, &manifest)?;
            physical_names.insert(physical, project.name.clone());
            pending.push((manifest, project));
        }
        if let Some((other, _)) = nodes.get(&project.name) {
            return Err(name_conflict(&project.name, other, &path));
        }
        nodes.insert(project.name.clone(), (path, project));
    }
    Ok(LocalGraph { root_name, nodes })
}

impl LocalGraph {
    pub(super) fn finish(self) -> Result<ProjectGraph, ProjectLoadError> {
        let Self {
            root_name,
            mut nodes,
        } = self;
        let order = crate::package::dependency_order(&nodes, |(_, p)| &p.dependencies)
            .map_err(ProjectLoadError::Graph)?;
        Ok(ProjectGraph {
            root_name,
            nodes: order
                .into_iter()
                .map(|name| nodes.remove(&name).expect("sorted project"))
                .collect(),
        })
    }
}

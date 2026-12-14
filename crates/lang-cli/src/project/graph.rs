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
pub(crate) fn load_workspace_members(
    path: &Path,
) -> Result<Vec<(String, PathBuf)>, ProjectLoadError> {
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

pub(super) fn load_graph(
    path: &Path,
    mode: super::ProjectMode,
) -> Result<ProjectGraph, ProjectLoadError> {
    let manifest = read_manifest(path)?;
    // ADR-0047 限定单项目测试，连空表也须在遍历依赖和枚举源码前拒绝。
    if mode == super::ProjectMode::Test {
        if manifest.members.is_some() {
            return Err(ProjectLoadError::Graph(
                "kovenc test does not support [workspace]".to_owned(),
            ));
        }
        if manifest.dependencies_declared {
            return Err(ProjectLoadError::Graph(
                "kovenc test does not support [dependencies]".to_owned(),
            ));
        }
    }
    let project = manifest.project.ok_or_else(|| project_required(path))?;
    let root_name = project.name.clone();
    let mut physical_names =
        BTreeMap::from([(canonical(manifest_directory(path))?, root_name.clone())]);
    let mut nodes = BTreeMap::<String, (PathBuf, ProjectManifest)>::new();
    let mut pending = vec![(path.to_owned(), project)];
    while let Some((path, project)) = pending.pop() {
        for (name, relative) in &project.dependencies {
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
    Ok(ProjectGraph {
        root_name,
        nodes: dependency_order(nodes)?,
    })
}

/// Emit complete dependency layers so the result is independent of traversal or declaration order.
fn dependency_order(
    mut nodes: BTreeMap<String, (PathBuf, ProjectManifest)>,
) -> Result<Vec<(PathBuf, ProjectManifest)>, ProjectLoadError> {
    let mut users: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut remaining = BTreeMap::new();
    let mut ready = BTreeSet::new();
    for (name, (_, project)) in &nodes {
        remaining.insert(name.as_str(), project.dependencies.len());
        if project.dependencies.is_empty() {
            ready.insert(name.as_str());
        }
        for dependency in project.dependencies.keys() {
            users.entry(dependency).or_default().push(name);
        }
    }
    let mut order = Vec::with_capacity(nodes.len());
    while !ready.is_empty() {
        for name in std::mem::take(&mut ready) {
            order.push(name.to_owned());
            for &user in users.get(name).into_iter().flatten() {
                let count = remaining.get_mut(user).expect("known dependency consumer");
                *count -= 1;
                if *count == 0 {
                    ready.insert(user);
                }
            }
        }
    }
    if order.len() < nodes.len() {
        // Every blocked project has a blocked dependency. Follow sorted edges until a node repeats.
        let mut current = *remaining
            .iter()
            .find(|(_, n)| **n > 0)
            .expect("blocked graph")
            .0;
        let mut indices = BTreeMap::new();
        let mut path = Vec::new();
        loop {
            if let Some(start) = indices.insert(current, path.len()) {
                path.push(current);
                return Err(ProjectLoadError::Graph(format!(
                    "dependency cycle: {}",
                    path[start..].join(" -> ")
                )));
            }
            path.push(current);
            current = nodes[current]
                .1
                .dependencies
                .keys()
                .find(|name| remaining[name.as_str()] > 0)
                .expect("blocked dependency");
        }
    }
    Ok(order
        .into_iter()
        .map(|name| nodes.remove(&name).expect("sorted project"))
        .collect())
}

//! 显式接收 CLI 已导出的单个项目闭包。URI 只用于定位文档，不触发发现或 IO。
use std::collections::{BTreeMap, BTreeSet};

use super::{
    BaseSource, SourceSetConfig, SourceSetConfigError as Error, SourceSetMembership, Value,
    absolute_uri, array_field, object, reject_unknown_fields, string_field,
};

const GRAPH: &str = "koven.sourceGraph";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ProjectGraph {
    root_project: String,
    projects: BTreeMap<String, Project>,
    owners_by_uri: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Project {
    roots: BTreeSet<String>,
    dependencies: BTreeSet<String>,
}

impl ProjectGraph {
    pub(super) fn project_for_uri(&self, uri: &str) -> Option<(&str, &BTreeSet<String>)> {
        let owner = self.owners_by_uri.get(uri)?;
        Some((owner, &self.projects.get(owner)?.dependencies))
    }

    /// 源改用另一种 URI 拼写时保持其项目归属。
    pub(super) fn rename_uri(&mut self, old: &str, new: &str) {
        if let Some(owner) = self.owners_by_uri.remove(old) {
            self.owners_by_uri.insert(new.to_owned(), owner);
        }
    }
}

pub(super) fn parse(value: &Value) -> Result<SourceSetConfig, Error> {
    let wire = object(value, GRAPH)?;
    reject_unknown_fields(
        wire,
        &["schema", "version", "rootProject", "projects", "sources"],
        GRAPH,
    )?;
    if string_field(wire, "schema", GRAPH)? != "koven.project.source-graph" {
        return Err(Error::new(
            "koven.sourceGraph.schema must be \"koven.project.source-graph\"",
        ));
    }
    if wire.get("version").and_then(Value::as_u64) != Some(1) {
        return Err(Error::new("koven.sourceGraph.version must be integer 1"));
    }
    let root_project = string_field(wire, "rootProject", GRAPH)?;
    let projects = parse_projects(array_field(wire, "projects", GRAPH)?)?;
    validate_closure(root_project, &projects)?;

    let mut owners_by_uri = BTreeMap::new();
    let mut sources = BTreeMap::new();
    for (index, item) in array_field(wire, "sources", GRAPH)?.iter().enumerate() {
        let at = format!("{GRAPH}.sources[{index}]");
        let item = object(item, &at)?;
        reject_unknown_fields(
            item,
            &["project", "root", "logicalPath", "uri", "text"],
            &at,
        )?;
        let owner = string_field(item, "project", &at)?;
        let project = projects
            .get(owner)
            .ok_or_else(|| Error::new(format!("{at} references unknown project {owner:?}")))?;
        let root = root_path(
            item.get("root").unwrap_or(&Value::Null),
            owner,
            &format!("{at}.root"),
        )?;
        if !project.roots.contains(root) {
            return Err(Error::new(format!(
                "{at} references unknown root ({owner:?}, {root:?})"
            )));
        }
        let source = BaseSource::parse(item, root, &at)?;
        if owners_by_uri
            .insert(source.uri.as_str().to_owned(), owner.to_owned())
            .is_some()
        {
            return Err(Error::new(format!(
                "{at} duplicates source URI {:?}",
                source.uri.as_str()
            )));
        }
        let path = string_field(item, "logicalPath", &at)?;
        if sources.insert((owner, root, path), source).is_some() {
            return Err(Error::new(format!(
                "{at} duplicates source key ({owner:?}, {root:?}, {path:?})"
            )));
        }
    }
    Ok(SourceSetConfig {
        membership: SourceSetMembership::Graph(ProjectGraph {
            root_project: root_project.to_owned(),
            projects,
            owners_by_uri,
        }),
        sources: sources.into_values().collect(),
    })
}

fn parse_projects(items: &[Value]) -> Result<BTreeMap<String, Project>, Error> {
    let mut projects = BTreeMap::new();
    let mut manifests = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let at = format!("{GRAPH}.projects[{index}]");
        let item = object(item, &at)?;
        reject_unknown_fields(item, &["name", "manifestUri", "roots", "dependencies"], &at)?;
        let name = string_field(item, "name", &at)?;
        if !name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err(Error::new(format!(
                "{at} has invalid project name {name:?}"
            )));
        }
        let uri = absolute_uri(item, "manifestUri", &at)?;
        if !manifests.insert(uri.as_str().to_owned()) {
            return Err(Error::new(format!(
                "{at} duplicates manifest URI {:?}",
                uri.as_str()
            )));
        }
        let mut roots = BTreeSet::new();
        for root in array_field(item, "roots", &at)? {
            let path = root_path(root, name, &format!("{at}.roots[]"))?;
            if !roots.insert(path.to_owned()) {
                return Err(Error::new(format!("{at} duplicates root {path:?}")));
            }
        }
        if roots.is_empty() {
            return Err(Error::new(format!("{at}.roots must not be empty")));
        }
        let mut dependencies = BTreeSet::new();
        for dep in array_field(item, "dependencies", &at)? {
            let dep = dep
                .as_str()
                .ok_or_else(|| Error::new(format!("{at}.dependencies[] must be a project name")))?;
            if !dependencies.insert(dep.to_owned()) {
                return Err(Error::new(format!("{at} duplicates dependency {dep:?}")));
            }
        }
        if projects
            .insert(
                name.to_owned(),
                Project {
                    roots,
                    dependencies,
                },
            )
            .is_some()
        {
            return Err(Error::new(format!("{at} duplicates project {name:?}")));
        }
    }
    Ok(projects)
}

fn root_path<'a>(value: &'a Value, owner: &str, at: &str) -> Result<&'a str, Error> {
    let root = object(value, at)?;
    reject_unknown_fields(root, &["project", "path"], at)?;
    if string_field(root, "project", at)? != owner {
        return Err(Error::new(format!(
            "{at}.project must match owner {owner:?}"
        )));
    }
    let path = string_field(root, "path", at)?;
    if path.contains('\\')
        || path.split('/').any(|segment| {
            matches!(segment, "" | "." | "..")
                || matches!(segment.as_bytes(), [drive, b':', ..] if drive.is_ascii_alphabetic())
        })
    {
        return Err(Error::new(format!(
            "{at}.path must be a portable project-relative root"
        )));
    }
    Ok(path)
}

/// 深度优先检查导出闭包；显式栈允许长依赖链而不依赖宿主栈深度。
fn validate_closure(root: &str, projects: &BTreeMap<String, Project>) -> Result<(), Error> {
    let mut pending = vec![(root, false)];
    let mut visiting = BTreeSet::new();
    let mut complete = BTreeSet::new();
    while let Some((name, leaving)) = pending.pop() {
        if leaving {
            visiting.remove(name);
            complete.insert(name);
            continue;
        }
        if complete.contains(name) {
            continue;
        }
        let project = projects
            .get(name)
            .ok_or_else(|| Error::new(format!("{GRAPH} references unknown project {name:?}")))?;
        if !visiting.insert(name) {
            return Err(Error::new(format!(
                "{GRAPH} has a dependency cycle at {name:?}"
            )));
        }
        pending.push((name, true));
        pending.extend(
            project
                .dependencies
                .iter()
                .rev()
                .map(|dep| (dep.as_str(), false)),
        );
    }
    if complete.len() != projects.len() {
        return Err(Error::new(format!(
            "{GRAPH} contains a project unreachable from {root:?}"
        )));
    }
    Ok(())
}

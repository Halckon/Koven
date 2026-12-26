//! Root-specific immutable lock graph. Validation requires no network access.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

impl Lock {
    /// Confirm a root's current direct edges against its pins without a catalog or writes.
    /// Registry constraints may remain compatible. A new path or Git selector needs resolution.
    pub fn check_root(&self, root: &str, dependencies: &Dependencies) -> Result<(), String> {
        if root != self.root || self.dependencies.keys().ne(dependencies.keys()) {
            return Err("lock root or direct dependencies changed".into());
        }
        self.validate()?;
        for p in &self.packages {
            if let Some(edge) = dependencies.get(&p.name)
                && (!edge.matches(&p.source)
                    || (!matches!(edge, Requirement::Registry { .. })
                        && self.dependencies.get(&p.name) != Some(edge)))
            {
                return Err(format!("incompatible locked dependency: {}", p.name));
            }
        }
        Ok(())
    }

    /// Reject partial, unreferenced, ambiguous, incorrectly ordered or incompatible pins.
    pub fn validate(&self) -> Result<(), String> {
        if !valid_project_name_bytes(self.root.as_bytes()) {
            return Err("invalid lock root".into());
        }
        validate_dependencies(&self.dependencies)?;
        let mut nodes = BTreeMap::new();
        for p in &self.packages {
            validate_package(p)?;
            if p.yanked || p.name == self.root || nodes.insert(p.name.clone(), p).is_some() {
                return Err(format!("invalid or repeated lock entry: {}", p.name));
            }
        }
        check_snapshots(self.packages.iter())?;
        let mut used = BTreeSet::new();
        for edges in
            std::iter::once(&self.dependencies).chain(self.packages.iter().map(|p| &p.dependencies))
        {
            for (name, req) in edges {
                if nodes.get(name).is_none_or(|p| !req.matches(&p.source)) {
                    return Err(format!("missing or incompatible pin for {name}"));
                }
                used.insert(name);
            }
        }
        // A closed DAG without a detached root contains exactly the requested closure.
        let order = dependency_order(&nodes, |p| &p.dependencies)?;
        if used.len() != nodes.len() || order.iter().ne(self.packages.iter().map(|p| &p.name)) {
            return Err("unreachable package or noncanonical lock order".into());
        }
        Ok(())
    }
}

use std::io::{ErrorKind, Write};
use toml::{Table, Value};

fn text<'a>(t: &'a Table, key: &str) -> Result<&'a str, String> {
    t.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing or invalid {key}"))
}

// Edges refer to stable, dependency-first slots. Git edges already hold an exact pin.
fn read_edges(t: &Table, packages: &[Package]) -> Result<Dependencies, String> {
    let edges = t
        .get("dependencies")
        .and_then(Value::as_table)
        .ok_or("missing dependencies")?;
    edges
        .iter()
        .map(|(name, edge)| {
            let edge = edge.as_table().ok_or("invalid lock edge")?;
            let p = edge
                .get("id")
                .and_then(Value::as_integer)
                .and_then(|id| usize::try_from(id).ok())
                .and_then(|i| packages.get(i))
                .filter(|p| &p.name == name)
                .ok_or("lock edge does not identify its declared project")?;
            let req = match &p.source {
                Source::Local => Requirement::Path(text(edge, "path")?.to_owned()),
                Source::Git {
                    repository,
                    commit,
                    subdir,
                } => Requirement::Git {
                    reference: edge.get("ref").and_then(Value::as_str).map(str::to_owned),
                    repository: repository.clone(),
                    commit: commit.clone(),
                    subdir: subdir.clone(),
                },
                Source::Registry { registry, .. } => Requirement::Registry {
                    registry: registry.clone(),
                    version: text(edge, "version")?
                        .parse()
                        .map_err(|_| "invalid locked constraint")?,
                },
            };
            Ok((name.clone(), req))
        })
        .collect()
}

impl Lock {
    /// Read a complete lock without consulting any external metadata or dependency locks.
    pub fn parse(input: &str) -> Result<Self, String> {
        let t = input.parse::<Table>().map_err(|_| "invalid lock TOML")?;
        let root = text(&t, "root")?.to_owned();
        let mut packages = Vec::new();
        for entry in t
            .get("package")
            .and_then(Value::as_array)
            .ok_or("missing lock packages")?
        {
            let p = entry.as_table().ok_or("invalid package entry")?;
            let source = if p.get("local").and_then(Value::as_bool) == Some(true) {
                Source::Local
            } else if p.contains_key("git") {
                Source::Git {
                    repository: text(p, "git")?.into(),
                    commit: text(p, "commit")?.into(),
                    subdir: text(p, "subdir")?.into(),
                }
            } else {
                Source::Registry {
                    registry: text(p, "registry")?.into(),
                    version: text(p, "version")?
                        .parse()
                        .map_err(|_| "invalid locked version")?,
                }
            };
            packages.push(Package {
                name: text(p, "name")?.into(),
                source,
                sha256: p
                    .get("sha256")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .into(),
                dependencies: read_edges(p, &packages)?,
                yanked: false,
            });
        }
        let lock = Self {
            root,
            dependencies: read_edges(&t, &packages)?,
            packages,
        };
        lock.validate()?;
        // Reuse the writer's schema for exact field sets and canonical IDs.
        if lock.table() != t {
            return Err("unexpected lock format, fields or package ids".into());
        }
        Ok(lock)
    }

    fn table(&self) -> Table {
        let ids: BTreeMap<_, _> = self
            .packages
            .iter()
            .enumerate()
            .map(|(i, p)| (&p.name, i as i64))
            .collect();
        let edges = |deps: &Dependencies| -> Value {
            Value::Table(
                deps.iter()
                    .map(|(name, req)| {
                        let mut edge = Table::new();
                        edge.insert("id".into(), ids[name].into());
                        if let Requirement::Path(path) = req {
                            edge.insert("path".into(), path.clone().into());
                        }
                        if let Requirement::Git {
                            reference: Some(name),
                            ..
                        } = req
                        {
                            edge.insert("ref".into(), name.clone().into());
                        }
                        if let Requirement::Registry { version, .. } = req {
                            edge.insert("version".into(), version.to_string().into());
                        }
                        (name.clone(), Value::Table(edge))
                    })
                    .collect(),
            )
        };
        let entries = self
            .packages
            .iter()
            .map(|p| {
                let mut row = Table::new();
                row.insert("id".into(), ids[&p.name].into());
                row.insert("name".into(), p.name.clone().into());
                if p.source != Source::Local {
                    row.insert("sha256".into(), p.sha256.clone().into());
                }
                row.insert("dependencies".into(), edges(&p.dependencies));
                match &p.source {
                    Source::Local => {
                        row.insert("local".into(), true.into());
                    }
                    Source::Git {
                        repository,
                        commit,
                        subdir,
                    } => {
                        row.insert("git".into(), repository.clone().into());
                        row.insert("commit".into(), commit.clone().into());
                        row.insert("subdir".into(), subdir.clone().into());
                    }
                    Source::Registry { registry, version } => {
                        row.insert("registry".into(), registry.clone().into());
                        row.insert("version".into(), version.to_string().into());
                    }
                }
                Value::Table(row)
            })
            .collect();
        let mut t = Table::new();
        t.insert("schema".into(), "koven.lock".into());
        t.insert("version".into(), 1.into());
        t.insert("root".into(), self.root.clone().into());
        t.insert("dependencies".into(), edges(&self.dependencies));
        t.insert("package".into(), Value::Array(entries));
        t
    }

    /// Write only stable instance identities and direct edges.
    pub fn to_toml(&self) -> Result<String, String> {
        self.validate()?;
        toml::to_string(&self.table()).map_err(|_| "cannot encode lock".into())
    }

    /// Explicit update only. Serialize writers and publish the entire verified graph in one rename.
    pub fn update(
        directory: &Path,
        root: &str,
        dependencies: &Dependencies,
        catalog: &[Package],
        target: Option<&str>,
    ) -> Result<Self, String> {
        Self::write_resolved(directory, |old| {
            resolve::resolve(root, dependencies, catalog, old, target)
        })
    }

    /// Keep selection, verification and publication in the same single-writer transaction.
    pub(crate) fn write_resolved(
        directory: &Path,
        build: impl FnOnce(Option<&Lock>) -> Result<Lock, String>,
    ) -> Result<Self, String> {
        let path = directory.join("koven.lock");
        let staging = directory.join("koven.lock.tmp");
        let mut out =
            fs::File::create_new(&staging).map_err(|_| "cannot reserve koven.lock.tmp")?;
        let result = (|| {
            let old = match fs::read_to_string(&path) {
                Ok(raw) => Some(Self::parse(&raw)?),
                Err(e) if e.kind() == ErrorKind::NotFound => None,
                Err(_) => return Err("cannot read koven.lock".into()),
            };
            let new = build(old.as_ref())?;
            let encoded = new.to_toml()?;
            out.write_all(encoded.as_bytes())
                .and_then(|_| out.sync_all())
                .map_err(|_| "cannot stage koven.lock")?;
            fs::rename(&staging, &path).map_err(|_| "cannot publish koven.lock")?;
            Ok(new)
        })();
        if result.is_err() {
            fs::remove_file(&staging).map_err(|_| "cannot clean koven.lock.tmp")?;
        }
        result
    }
}

//! The compiler can only reach the read-only branch. Selection and writes belong to koven.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use super::{
    ProjectLoadError, ProjectMode, discovery,
    graph::{LocalGraph, ProjectGraph, local_graph},
    manifest::{self, Dependency},
    manifest_directory,
};
use crate::package::{
    Dependencies, Lock, Package, Requirement, Source, dependency_order, git_cache, registry,
    resolve::resolve, valid_commit,
};

/// Operations that require explicit tool-side preparation.
#[derive(Clone, Copy)]
pub enum Preparation<'a> {
    /// Resolve declarations while retaining compatible existing pins.
    Resolve,
    /// Refresh a specific dependency and only necessary descendants.
    Update(&'a str),
    /// Obtain only sources named by an already valid lock.
    Fetch,
    /// Export only verified local artifacts for this build root.
    Vendor(&'a Path),
    /// Preflight a build, deferring local project errors to the compiler.
    Build,
}

/// Prepare a selected root before handing it to the bundled compiler.
pub fn prepare(path: &Path, mode: Preparation<'_>) -> Result<(), String> {
    let local = match local_graph(path) {
        Ok(graph) => graph,
        Err(_) if matches!(mode, Preparation::Build) => return Ok(()),
        Err(e) => return Err(e.to_string()),
    };
    if let Preparation::Vendor(output) = mode {
        return vendor(local, manifest_directory(path), output);
    }
    if !local.has_remote() {
        if matches!(mode, Preparation::Build) {
            return Ok(());
        }
        if let Preparation::Update(name) = mode {
            return Err(format!("no remote dependency {name:?}"));
        }
        return local.finish().map(|_| ()).map_err(|e| e.to_string());
    }
    // Do not contact a provider for a graph that is already impossible locally.
    if matches!(mode, Preparation::Resolve | Preparation::Update(_)) {
        local.preflight()?;
    }
    let dir = manifest_directory(path);
    let mut sources = Sources::new(false)?;
    if matches!(mode, Preparation::Fetch | Preparation::Build) {
        let lock = read_lock(dir)?;
        sources.materialize(&local, &lock)?;
    } else {
        let target = match mode {
            Preparation::Update(n) => Some(n),
            _ => None,
        };
        Lock::write_resolved(dir, |old| {
            let lock = sources.choose(&local, old, target)?;
            let paths = sources.materialize(&local, &lock)?;
            let graph = local.join(&lock, paths)?;
            discovery::discover_graph(graph, ProjectMode::Production).map_err(|e| e.to_string())?;
            Ok(lock)
        })?;
    }
    Ok(())
}

fn vendor(local: LocalGraph, dir: &Path, output: &Path) -> Result<(), String> {
    let output = crate::package::export_target(output)?;
    for (path, project) in local.nodes.values() {
        super::check_export_output(path, project, &output)?;
    }
    if !local.has_remote() {
        let graph = local.finish().map_err(|e| e.to_string())?;
        discovery::discover_graph(graph, ProjectMode::Production).map_err(|e| e.to_string())?;
        return crate::package::export_directory(&output, |_| Ok(()));
    }

    let lock = read_lock(dir)?;
    let mut sources = Sources::new(true)?;
    sources.materialize(&local, &lock)?;
    crate::package::export_directory(&output, |stage| {
        let mut copied = BTreeSet::new();
        for (_, snapshot) in sources.snapshots.values() {
            if copied.insert(snapshot) {
                let name = snapshot.file_name().ok_or("invalid Git snapshot path")?;
                git_cache::copy_tree(snapshot, &stage.join("git").join(name))?;
            }
        }
        registry::vendor(
            &lock,
            &sources.home.join("registry"),
            &stage.join("registry"),
        )?;

        // Reopen the copy as an isolated offline cache. No path or verification
        // result retained from the original cache may satisfy this pass.
        sources.home = stage.to_owned();
        sources.snapshots.clear();
        let paths = sources.materialize(&local, &lock)?;
        let graph = local.join(&lock, paths)?;
        discovery::discover_graph(graph, ProjectMode::Production)
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
}

pub(super) fn load_graph(path: &Path) -> Result<ProjectGraph, ProjectLoadError> {
    let local = local_graph(path)?;
    if !local.has_remote() {
        return local.finish();
    }
    let load = || {
        let lock = read_lock(manifest_directory(path))?;
        let paths = Sources::new(true)?.materialize(&local, &lock)?;
        local.join(&lock, paths)
    };
    load().map_err(ProjectLoadError::Graph)
}

fn read_lock(dir: &Path) -> Result<Lock, String> {
    let text = fs::read_to_string(dir.join("koven.lock"))
        .map_err(|_| "missing or unreadable koven.lock; run koven resolve")?;
    Lock::parse(&text).map_err(|e| format!("invalid koven.lock: {e}"))
}

fn edges<'a>(lock: &'a Lock, owner: &str) -> Option<&'a Dependencies> {
    if owner == lock.root {
        return Some(&lock.dependencies);
    }
    lock.packages
        .iter()
        .find(|p| p.name == owner && p.source == Source::Local)
        .map(|p| &p.dependencies)
}

fn same_request(input: &Dependency, old: &Requirement) -> bool {
    match (input, old) {
        (Dependency::Path(p), Requirement::Path(path)) => p == path,
        (
            Dependency::Registry { registry, version },
            Requirement::Registry {
                registry: r,
                version: v,
            },
        ) => r == registry && v == version,
        (
            Dependency::Git {
                repository,
                revision,
                subdir,
            },
            Requirement::Git {
                repository: r,
                commit,
                subdir: d,
                reference,
            },
        ) => repository == r && subdir == d && reference.as_ref().unwrap_or(commit) == revision,
        _ => false,
    }
}

impl LocalGraph {
    fn has_remote(&self) -> bool {
        self.nodes.values().any(|(_, p)| {
            p.dependencies
                .values()
                .any(|d| !matches!(d, Dependency::Path(_)))
        })
    }

    fn preflight(&self) -> Result<(), String> {
        let mut paths = BTreeMap::new();
        for (name, (_, project)) in &self.nodes {
            let mut edges = BTreeMap::new();
            for (target, edge) in &project.dependencies {
                if matches!(edge, Dependency::Path(_)) {
                    edges.insert(target.clone(), ());
                } else if self.nodes.contains_key(target) {
                    return Err(format!(
                        "local and remote dependency conflict for {name} -> {target}"
                    ));
                }
            }
            paths.insert(name.clone(), edges);
        }
        dependency_order(&paths, |edges| edges).map(|_| ())
    }

    // Check every local edge before acquiring any artifact.
    fn check_local(&self, lock: &Lock) -> Result<(), String> {
        let stale = "stale koven.lock; run koven resolve";
        if self.root_name != lock.root
            || self.nodes.len()
                != 1 + lock
                    .packages
                    .iter()
                    .filter(|p| p.source == Source::Local)
                    .count()
        {
            return Err(stale.into());
        }
        for (name, (_, project)) in &self.nodes {
            let pinned = edges(lock, name).ok_or(stale)?;
            if project.dependencies.len() != pinned.len()
                || project
                    .dependencies
                    .iter()
                    .any(|(n, req)| !pinned.get(n).is_some_and(|p| same_request(req, p)))
            {
                return Err(format!("{stale} for {name}"));
            }
        }
        Ok(())
    }

    fn join(
        mut self,
        lock: &Lock,
        paths: BTreeMap<String, PathBuf>,
    ) -> Result<ProjectGraph, String> {
        for (name, path) in paths {
            let p = lock
                .packages
                .iter()
                .find(|p| p.name == name)
                .ok_or("unlocked project")?;
            let release = match &p.source {
                Source::Registry { version, .. } => Some(version),
                _ => None,
            };
            let text = fs::read_to_string(&path)
                .map_err(|_| format!("cannot read manifest for {name}"))?;
            let project = manifest::parse_input(&path, &text, release)
                .map_err(|e| e.to_string())?
                .project
                .ok_or("missing locked project")?;
            if project.name != name
                || project.dependencies.keys().ne(p.dependencies.keys())
                || self.nodes.insert(name, (path, project)).is_some()
            {
                return Err("locked project name or dependencies disagree with snapshot".into());
            }
        }
        self.finish().map_err(|e| e.to_string())
    }
}

struct Sources {
    home: PathBuf,
    offline: bool,
    mirrors: toml::Table,
    snapshots: BTreeMap<(String, String), (String, PathBuf)>,
}

impl Sources {
    fn new(offline: bool) -> Result<Self, String> {
        let home = crate::package::cache_home().ok_or("set KOVEN_HOME to an absolute directory")?;
        let mut mirrors = toml::Table::new();
        if !offline {
            match fs::read_to_string(home.join("sources.toml")) {
                Ok(s) => {
                    mirrors = s.parse().map_err(|_| "invalid sources.toml")?;
                    if mirrors
                        .iter()
                        .any(|(k, t)| !matches!(k.as_str(), "git" | "registry") || !t.is_table())
                    {
                        return Err("invalid source mapping in sources.toml".into());
                    }
                }
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(_) => return Err("cannot read sources.toml".into()),
            }
        }
        Ok(Self {
            home,
            offline,
            mirrors,
            snapshots: BTreeMap::new(),
        })
    }

    fn mirror(&self, kind: &str, origin: &str) -> Result<Option<&Path>, String> {
        let Some(value) = self.mirrors.get(kind).and_then(|t| t.get(origin)) else {
            return Ok(None);
        };
        let path = value
            .as_str()
            .map(Path::new)
            .filter(|p| p.is_absolute())
            .ok_or("invalid mirror in sources.toml")?;
        Ok(Some(path))
    }

    fn choose(
        &mut self,
        local: &LocalGraph,
        old: Option<&Lock>,
        target: Option<&str>,
    ) -> Result<Lock, String> {
        if old.is_some_and(|l| l.root != local.root_name) {
            return Err("lock belongs to another root".into());
        }
        let mut catalog = Vec::new();
        let mut root = Dependencies::new();
        let mut indexed = BTreeSet::new();
        let mut git = self.git_pins(local, old, target, &mut catalog)?;
        for (owner, (_, manifest)) in &local.nodes {
            let mut deps = Dependencies::new();
            for (name, input) in &manifest.dependencies {
                let edge = match input {
                    Dependency::Path(path) => Requirement::Path(path.clone()),
                    Dependency::Registry { registry, version } => {
                        if indexed.insert(registry) {
                            catalog.extend(registry::catalog(
                                registry,
                                self.mirror("registry", registry)?,
                                &self.home.join("registry"),
                                old,
                            )?);
                        }
                        Requirement::Registry {
                            registry: registry.clone(),
                            version: version.clone(),
                        }
                    }
                    Dependency::Git { .. } => git
                        .remove(&(owner.as_str(), name.as_str()))
                        .ok_or("missing Git selection")?,
                };
                deps.insert(name.clone(), edge);
            }
            if *owner == local.root_name {
                root = deps;
            } else {
                catalog.push(Package {
                    name: owner.clone(),
                    source: Source::Local,
                    sha256: String::new(),
                    dependencies: deps,
                    yanked: false,
                });
            }
        }
        resolve(&local.root_name, &root, &catalog, old, target)
    }

    fn git_root(&mut self, repo: &str, commit: &str, digest: &str) -> Result<PathBuf, String> {
        let key = (repo.to_owned(), commit.to_owned());
        if let Some((sha, path)) = self.snapshots.get(&key) {
            if sha != digest {
                return Err("Git snapshot digest mismatch".into());
            }
            return Ok(path.clone());
        }
        let root = git_cache::ensure(
            repo,
            commit,
            digest,
            self.mirror("git", repo)?,
            &self.home.join("git"),
            self.offline,
        )?;
        self.snapshots
            .insert(key, (digest.to_owned(), root.clone()));
        Ok(root)
    }

    // Traverse from declarations, never from an untrusted list of download targets.
    fn materialize(
        &mut self,
        local: &LocalGraph,
        lock: &Lock,
    ) -> Result<BTreeMap<String, PathBuf>, String> {
        local.check_local(lock)?;
        let nodes: BTreeMap<_, _> = lock.packages.iter().map(|p| (&p.name, p)).collect();
        let mut pending: Vec<_> = lock.dependencies.iter().collect();
        let mut seen = BTreeSet::new();
        let mut paths = BTreeMap::new();
        while let Some((name, req)) = pending.pop() {
            if !seen.insert(name) {
                continue;
            }
            let p = nodes.get(name).ok_or("missing locked node")?;
            let fetch =
                |e: String| format!("{name}: {e}; run koven fetch to prepare locked sources");
            match &p.source {
                Source::Local => {}
                Source::Git {
                    repository, commit, ..
                } => {
                    let snapshot = self
                        .git_root(repository, commit, &p.sha256)
                        .map_err(fetch)?;
                    for actual in git_cache::catalog(&snapshot, req, &p.sha256)? {
                        if nodes.get(&actual.name).copied() != Some(&actual) {
                            return Err(format!(
                                "Git manifest disagrees with koven.lock for {}; run koven resolve",
                                actual.name
                            ));
                        }
                        let Source::Git { subdir, .. } = actual.source else {
                            return Err("expected Git project".into());
                        };
                        paths.insert(actual.name, snapshot.join(subdir).join("project.toml"));
                    }
                    if !paths.contains_key(name) {
                        return Err("Git project name mismatch".into());
                    }
                    continue;
                }
                Source::Registry { registry, .. } => {
                    let root = registry::fetch(
                        p,
                        self.mirror("registry", registry)?,
                        &self.home.join("registry"),
                        self.offline,
                        Some(lock),
                    )
                    .map_err(fetch)?;
                    paths.insert(name.clone(), root.join("project.toml"));
                }
            }
            pending.extend(&p.dependencies);
        }
        if local.nodes.len() + paths.len() != nodes.len() + 1 {
            return Err("incomplete locked graph".into());
        }
        Ok(paths)
    }
}

type GitPins<'a> = BTreeMap<(&'a str, &'a str), Requirement>;

impl Sources {
    // A Git project's path dependencies must come from the same tree. Follow
    // reverse edges in the old lock, but use the new snapshot for forward edges:
    // a release may add or drop a dependency. Other libraries keep their pins.
    fn git_pins<'a>(
        &mut self,
        local: &'a LocalGraph,
        old: Option<&Lock>,
        target: Option<&str>,
        catalog: &mut Vec<Package>,
    ) -> Result<GitPins<'a>, String> {
        let mut pending = Vec::new();
        let mut pins = GitPins::new();
        let mut selected = BTreeMap::new();
        let mut moving = BTreeSet::new();
        let previous = old.map_or(&[][..], |l| l.packages.as_slice());
        for (owner, (_, project)) in &local.nodes {
            for (name, input) in &project.dependencies {
                if let Dependency::Git {
                    repository,
                    revision,
                    subdir,
                } = input
                {
                    // The pin belongs to the build root, not to a particular consumer.
                    // Only local requests have explicit selectors. Tree-internal path
                    // edges must never stand in for a branch or tag.
                    let old_edge = old.and_then(|lock| {
                        std::iter::once(&lock.dependencies)
                            .chain(
                                previous
                                    .iter()
                                    .filter(|p| p.source == Source::Local)
                                    .map(|p| &p.dependencies),
                            )
                            .filter_map(|deps| deps.get(name))
                            .find(|edge| same_request(input, edge))
                    });
                    pending.push((
                        owner.as_str(),
                        name.as_str(),
                        repository,
                        revision,
                        subdir,
                        old_edge,
                    ));
                }
            }
        }

        // A direct selector can be resolved first. An unchanged target must not
        // update its consumers. For a transitive-only target the enclosing Git
        // project supplies the selector instead.
        if let Some(name) = target
            && !pending.iter().any(|(_, n, ..)| *n == name)
        {
            moving.insert(name.to_owned());
        }
        while !pending.is_empty() {
            // The lock is dependency-first, so a single pass finds all old consumers.
            for p in previous {
                if matches!(p.source, Source::Git { .. })
                    && p.dependencies.keys().any(|n| moving.contains(n))
                {
                    moving.insert(p.name.clone());
                }
            }
            let next = pending.iter().position(|(_, name, _, revision, _, edge)| {
                edge.is_none()
                    || (!valid_commit(revision)
                        && (target == Some(*name) || moving.contains(*name)))
            });
            let (owner, name, repository, revision, subdir, old_edge) =
                pending.remove(next.unwrap_or(0));
            let (commit, digest, path) =
                if let (None, Some(Requirement::Git { commit, .. })) = (next, old_edge) {
                    let package = previous
                        .iter()
                        .find(|p| p.name == name)
                        .ok_or("missing Git pin")?;
                    let path = self.git_root(repository, commit, &package.sha256)?;
                    (commit.clone(), package.sha256.clone(), path)
                } else {
                    let key = (repository, revision);
                    if let std::collections::btree_map::Entry::Vacant(slot) = selected.entry(key) {
                        slot.insert(git_cache::select(
                            repository,
                            revision,
                            self.mirror("git", repository)?,
                            &self.home.join("git"),
                        )?);
                    }
                    selected[&key].clone()
                };

            self.snapshots.insert(
                (repository.clone(), commit.clone()),
                (digest.clone(), path.clone()),
            );
            let req = Requirement::Git {
                repository: repository.clone(),
                commit,
                subdir: subdir.clone(),
                reference: (!valid_commit(revision)).then(|| revision.clone()),
            };
            let packages = git_cache::catalog(&path, &req, &digest)?;
            if next.is_some() {
                for p in &packages {
                    if previous
                        .iter()
                        .any(|old| old.name == p.name && old.source != p.source)
                    {
                        moving.insert(p.name.clone());
                    }
                }
            }
            catalog.extend(packages);
            pins.insert((owner, name), req);
        }
        Ok(pins)
    }
}

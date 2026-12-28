//! Resolve one build root against an immutable local catalog. No IO or branch lookup.
use std::collections::{BTreeMap, BTreeSet};

use super::{Dependencies, Lock, Package, Requirement, Source, dependency_order, validate_package};

/// Reuse compatible pins, or prioritize the newest feasible release of one locked package.
/// The root's direct declarations are the only authority for a change of origin.
pub fn resolve(
    root: &str,
    dependencies: &Dependencies,
    catalog: &[Package],
    previous: Option<&Lock>,
    update: Option<&str>,
) -> Result<Lock, String> {
    if let Some(lock) = previous {
        lock.validate()?;
        if lock.root != root {
            return Err(format!("lock belongs to another build root: {}", lock.root));
        }
    }
    let index = Index::new(catalog, previous, dependencies)?;
    // Even a transitive update may need a different parent release. Decide the target
    // before traversal so alphabetical order cannot implicitly pin its parents first.
    let packages = if let Some(name) = update {
        let pinned = index
            .locked
            .get(name)
            .ok_or_else(|| format!("unknown update target {name:?}"))?;
        // Git object IDs have no version order. Only an explicit change to an edge
        // may move a pin, never the lexicographic order of commits in the catalog.
        let release = matches!(pinned, Source::Registry { .. })
            && !matches!(dependencies.get(name), Some(Requirement::Git { .. }));
        let selected = index
            .candidates
            .get(name)
            .into_iter()
            .flatten()
            .filter(|p| release && matches!(p.source, Source::Registry { .. }))
            .find_map(|target| index.solve(root, dependencies, Some(target)).ok());
        match selected {
            Some(found) => found,
            None => {
                // A forced pin can fail before the second requester's path is known.
                let graph = index.solve(root, dependencies, None)?;
                if !graph.iter().any(|p| p.name == name) {
                    return Err(format!("update target {name:?} is no longer reachable"));
                }
                graph
            }
        }
    } else {
        index.solve(root, dependencies, None)?
    };
    let lock = Lock {
        root: root.into(),
        dependencies: dependencies.clone(),
        packages,
    };
    lock.validate()?;
    Ok(lock)
}

struct Index<'a> {
    locked: BTreeMap<&'a str, &'a Source>,
    candidates: BTreeMap<&'a str, Vec<&'a Package>>,
}

impl<'a> Index<'a> {
    fn new(
        catalog: &'a [Package],
        previous: Option<&'a Lock>,
        direct: &Dependencies,
    ) -> Result<Self, String> {
        let old = previous.map_or(&[][..], |lock| &lock.packages[..]);
        let locked = old
            .iter()
            .map(|p| (p.name.as_str(), &p.source))
            .collect::<BTreeMap<_, _>>();
        let mut identities = BTreeMap::new();
        for p in catalog {
            validate_package(p)?;
            if let Some(other) = identities.insert((&p.name, &p.source), p)
                && other != p
            {
                return Err(format!("conflicting catalog entries for {:?}", p.name));
            }
        }
        // Protect origins only along surviving paths from an unchanged root.
        // Traverse the old lock in consumer-first order, but a mutable path
        // project cannot retain children it no longer declares.
        let mut retained = BTreeSet::new();
        for p in old.iter().rev() {
            if !retained.contains(&p.name)
                && !direct
                    .get(&p.name)
                    .is_some_and(|req| req.same_origin(&p.source))
            {
                continue;
            }
            if p.source == Source::Local {
                if let Some(current) = identities.get(&(&p.name, &p.source)) {
                    retained.extend(
                        p.dependencies
                            .keys()
                            .filter(|n| current.dependencies.contains_key(*n)),
                    );
                }
            } else {
                retained.extend(p.dependencies.keys());
            }
        }
        for p in old {
            if p.source != Source::Local
                && let Some(other) = identities.get(&(&p.name, &p.source))
                && (other.sha256 != p.sha256 || other.dependencies != p.dependencies)
            {
                return Err(format!("inconsistent immutable package {:?}", p.name));
            }
        }
        super::check_snapshots(identities.values().copied().chain(old))?;
        let mut candidates = BTreeMap::<&str, Vec<&Package>>::new();
        // Within a single registry the complete source key orders releases by SemVer.
        for p in identities.into_values().rev() {
            let pinned = locked.get(p.name.as_str()).copied();
            if p.yanked && pinned != Some(&p.source) {
                continue;
            }
            if !direct.contains_key(&p.name)
                && retained.contains(&p.name)
                && pinned.is_some_and(|old| !old.same_origin(&p.source))
            {
                continue;
            }
            candidates.entry(&p.name).or_default().push(p);
        }
        Ok(Self { locked, candidates })
    }

    fn options(&self, edge: &Edge<'_>, target: Option<&Package>) -> Vec<&'a Package> {
        let forced = target.filter(|p| p.name == edge.name);
        let mut options = self
            .candidates
            .get(edge.name)
            .into_iter()
            .flatten()
            .copied()
            .filter(|p| {
                edge.requirement.matches(&p.source) && forced.is_none_or(|t| t.source == p.source)
            })
            .collect::<Vec<_>>();
        if let Some(pin) = self.locked.get(edge.name) {
            options.sort_by_key(|p| &p.source != *pin);
        }
        options
    }

    fn solve(
        &self,
        root: &str,
        direct: &'a Dependencies,
        target: Option<&Package>,
    ) -> Result<Vec<Package>, String> {
        let mut selected = BTreeMap::<String, &Package>::new();
        let mut edges = Vec::new();
        append(&mut edges, None, direct);
        let mut choices = Vec::<Choice>::new();
        let mut cursor = 0;
        let mut changes = 0;
        let mut best = None;
        let mut failure = None;
        loop {
            // Each candidate contributes its edges once. Later edges to a chosen package
            // constrain that same identity, including dependencies in another subtree.
            let pending = (cursor..edges.len()).find(|&i| {
                let edge = &edges[i];
                selected
                    .get(edge.name)
                    .is_none_or(|p| !edge.requirement.matches(&p.source))
            });
            if let Some(index) = pending {
                let edge = &edges[index];
                let options = if edge.name == root || selected.contains_key(edge.name) {
                    Vec::new()
                } else {
                    self.options(edge, target)
                };
                if options.is_empty() {
                    failure.get_or_insert_with(|| conflict(root, &edges, edge.name));
                } else {
                    choices.push(Choice {
                        index,
                        edge_count: edges.len(),
                        changes,
                        options: options.into_iter(),
                    });
                }
            } else {
                match ordered(&selected, target) {
                    Ok(packages) if changes == 0 => return Ok(packages),
                    Ok(packages) => best = Some((changes, packages)),
                    Err(error) => {
                        failure.get_or_insert(error);
                    }
                }
            }

            // Backtrack iteratively, dropping all edges from the previous alternative.
            // Once a solution exists, only branches preserving more old pins can improve it.
            loop {
                let Some(choice) = choices.last_mut() else {
                    return best.map(|(_, packages)| packages).ok_or_else(|| {
                        failure.unwrap_or_else(|| "no compatible package graph".into())
                    });
                };
                let name = edges[choice.index].name;
                edges.truncate(choice.edge_count);
                let Some(package) = choice.options.next() else {
                    selected.remove(name);
                    choices.pop();
                    continue;
                };
                let changed = target.is_none_or(|t| t.name != name)
                    && self
                        .locked
                        .get(name)
                        .is_some_and(|old| *old != &package.source);
                changes = choice.changes + usize::from(changed);
                if best.as_ref().is_some_and(|(cost, _)| *cost <= changes) {
                    continue;
                }
                selected.insert(name.into(), package);
                append(&mut edges, Some(choice.index), &package.dependencies);
                cursor = choice.index + 1;
                break;
            }
        }
    }
}

struct Choice<'a> {
    index: usize,
    edge_count: usize,
    changes: usize,
    options: std::vec::IntoIter<&'a Package>,
}

struct Edge<'a> {
    parent: Option<usize>,
    name: &'a str,
    requirement: &'a Requirement,
}

fn append<'a>(edges: &mut Vec<Edge<'a>>, parent: Option<usize>, dependencies: &'a Dependencies) {
    edges.extend(dependencies.iter().map(|(name, requirement)| Edge {
        parent,
        name,
        requirement,
    }));
}

fn conflict(root: &str, edges: &[Edge<'_>], name: &str) -> String {
    let mut chains = Vec::new();
    for edge in edges.iter().filter(|e| e.name == name) {
        let mut chain = vec![name];
        let mut parent = edge.parent;
        while let Some(i) = parent {
            chain.push(edges[i].name);
            parent = edges[i].parent;
        }
        chain.push(root);
        chain.reverse();
        chains.push(chain.join(" -> "));
    }
    format!("no compatible package for {}", chains.join(" and "))
}

fn ordered(
    selected: &BTreeMap<String, &Package>,
    target: Option<&Package>,
) -> Result<Vec<Package>, String> {
    if let Some(t) = target
        && !selected.contains_key(&t.name)
    {
        return Err(format!("update target {:?} is no longer reachable", t.name));
    }
    let names = dependency_order(selected, |p| &p.dependencies)?;
    Ok(names
        .into_iter()
        .map(|name| {
            let mut package = selected[&name].clone();
            package.yanked = false;
            package
        })
        .collect())
}

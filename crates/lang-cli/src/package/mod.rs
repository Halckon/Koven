//! Package resolution, exact source identities and local snapshot verification.
use std::{collections::BTreeMap, fs, path::Path};

use lang_cli_kernel::project_manifest::{valid_project_name_bytes, validate_source_root_bytes};
use semver::{Version, VersionReq};
use sha2::{Digest, Sha256};

mod order;
pub use order::dependency_order;

pub mod git_cache;
mod lock;
pub mod registry;
pub mod resolve;

/// Immutable source identity, independent of any cache location.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// Live path project. The incoming edge stores the relative path.
    Local,
    /// A project in a pinned repository snapshot.
    Git {
        /// Repository URL.
        repository: String,
        /// Full object id.
        commit: String,
        /// Project directory, empty for the root.
        subdir: String,
    },
    /// Immutable release.
    Registry {
        /// Registry URL.
        registry: String,
        /// Exact release.
        version: Version,
    },
}

/// Direct edge after Git selectors have been pinned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Requirement {
    /// Mutable path relative to the declaring local manifest.
    Path(String),
    /// Exact source edge.
    Git {
        /// Original branch or tag, fully qualified. None for an exact commit.
        reference: Option<String>,
        /// Repository URL.
        repository: String,
        /// Full object id.
        commit: String,
        /// Repository-relative project directory.
        subdir: String,
    },
    /// Version constraint scoped to one registry.
    Registry {
        /// Registry URL.
        registry: String,
        /// Admissible releases.
        version: VersionReq,
    },
}

/// Keys must match declared project names.
pub type Dependencies = BTreeMap<String, Requirement>;

/// One catalog entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    /// Project name.
    pub name: String,
    /// Exact origin and revision.
    pub source: Source,
    /// Lowercase SHA-256 of the source artifact. Empty only for a live local directory.
    pub sha256: String,
    /// Direct edges.
    pub dependencies: Dependencies,
    /// Index state, never persisted.
    pub yanked: bool,
}

/// One build root's dependency closure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lock {
    /// Project selected by the build.
    pub root: String,
    /// Edges declared by that root.
    pub dependencies: Dependencies,
    /// Dependencies before consumers, in stable layers.
    pub packages: Vec<Package>,
}

impl Source {
    /// Revision updates must not implicitly change package origin.
    pub fn same_origin(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Local, Self::Local) => true,
            (Self::Registry { registry, .. }, Self::Registry { registry: b, .. }) => registry == b,
            (
                Self::Git {
                    repository, subdir, ..
                },
                Self::Git {
                    repository: b,
                    subdir: d,
                    ..
                },
            ) => repository == b && subdir == d,
            _ => false,
        }
    }
}

impl Requirement {
    pub(super) fn same_origin(&self, source: &Source) -> bool {
        match (self, source) {
            (Self::Path(_), Source::Local) => true,
            (Self::Registry { registry, .. }, Source::Registry { registry: b, .. }) => {
                registry == b
            }
            (
                Self::Git {
                    repository, subdir, ..
                },
                Source::Git {
                    repository: b,
                    subdir: d,
                    ..
                },
            ) => repository == b && subdir == d,
            _ => false,
        }
    }

    /// Check a selected edge without registry access.
    pub fn matches(&self, source: &Source) -> bool {
        self.same_origin(source)
            && match (self, source) {
                (Self::Path(_), Source::Local) => true,
                (Self::Registry { version, .. }, Source::Registry { version: v, .. }) => {
                    version.matches(v)
                }
                (Self::Git { commit, .. }, Source::Git { commit: c, .. }) => commit == c,
                _ => false,
            }
    }
}

fn valid_hex(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

pub(crate) fn valid_commit(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && valid_hex(s)
}

fn valid_digest(s: &str) -> bool {
    s.len() == 64 && valid_hex(s)
}

fn finish_digest(digest: Sha256) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in digest.finalize() {
        write!(hex, "{byte:02x}").expect("writing to a String is infallible");
    }
    hex
}

fn valid_archive_path(path: &str) -> bool {
    validate_source_root_bytes(path.as_bytes()).is_ok()
        && !path.contains(':')
        && !path.chars().any(char::is_control)
        && !path
            .split('/')
            .any(|part| part.eq_ignore_ascii_case(".git"))
}

pub(crate) fn valid_subdir(s: &str) -> bool {
    s.is_empty() || valid_archive_path(s)
}

pub(crate) fn valid_url(s: &str) -> bool {
    fluent_uri::Uri::parse(s).is_ok_and(|uri| {
        uri.scheme().is_some_and(|s| s.as_str() == "https")
            && uri
                .authority()
                .is_some_and(|a| a.userinfo().is_none() && !a.host().as_str().is_empty())
            && uri.query().is_none()
            && uri.fragment().is_none()
    })
}

fn valid_git(repository: &str, commit: &str, subdir: &str) -> bool {
    valid_url(repository) && valid_commit(commit) && valid_subdir(subdir)
}

fn validate_dependencies(deps: &Dependencies) -> Result<(), String> {
    for (name, req) in deps {
        let valid = match req {
            Requirement::Path(path) => crate::manifest::valid_dependency_path(path),
            Requirement::Git {
                repository,
                commit,
                subdir,
                reference,
            } => {
                valid_git(repository, commit, subdir)
                    && reference
                        .as_deref()
                        .is_none_or(|r| !valid_commit(r) && git_cache::valid_revision(r))
            }
            Requirement::Registry { registry, .. } => valid_url(registry),
        };
        if !valid_project_name_bytes(name.as_bytes()) || !valid {
            return Err("invalid dependency name or source".into());
        }
    }
    Ok(())
}

fn validate_package(p: &Package) -> Result<(), String> {
    let valid = match &p.source {
        Source::Local => p.sha256.is_empty() && !p.yanked,
        Source::Git {
            repository,
            commit,
            subdir,
        } => valid_git(repository, commit, subdir) && !p.yanked,
        Source::Registry { registry, .. } => valid_url(registry),
    };
    if !valid
        || !valid_project_name_bytes(p.name.as_bytes())
        || (p.source != Source::Local && !valid_digest(&p.sha256))
    {
        return Err("invalid package identity or digest".into());
    }
    validate_dependencies(&p.dependencies)
}

fn local_manifest(path: &Path) -> Result<(String, BTreeMap<String, String>), String> {
    let text = fs::read_to_string(path).map_err(|_| "cannot read project.toml")?;
    let data = crate::manifest::parse_file(path, &text).map_err(|_| "invalid project.toml")?;
    let p = data.project.ok_or("missing project in project.toml")?;
    let paths = p
        .dependencies
        .into_iter()
        .map(|(name, req)| match req {
            crate::manifest::Dependency::Path(path) => Ok((name, path)),
            _ => Err("Git projects require in-tree path dependencies".to_owned()),
        })
        .collect::<Result<_, _>>()?;
    Ok((p.name, paths))
}

fn check_snapshots<'a>(packages: impl Iterator<Item = &'a Package>) -> Result<(), String> {
    // Check immutable metadata before filtering, including obsolete lock entries.
    // Two projects in the same Git snapshot have different identities but one digest.
    let mut snapshots = BTreeMap::new();
    let mut projects = BTreeMap::new();
    for p in packages {
        if let Source::Git {
            repository, commit, ..
        } = &p.source
        {
            if snapshots
                .insert((repository, commit), &p.sha256)
                .is_some_and(|sha| sha != &p.sha256)
            {
                return Err(format!("inconsistent Git snapshot digest for {:?}", p.name));
            }
            if projects
                .insert(&p.source, &p.name)
                .is_some_and(|name| name != &p.name)
            {
                return Err(format!("inconsistent Git project name for {:?}", p.name));
            }
        }
    }
    Ok(())
}

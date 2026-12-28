//! Package resolution, exact source identities and local snapshot verification.
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

use lang_cli_kernel::project_manifest::{valid_project_name_bytes, validate_source_root_bytes};
use semver::{Version, VersionReq};
use sha2::{Digest, Sha256};

mod order;
pub use order::dependency_order;

pub mod git_cache;
mod lock;
pub mod registry;
pub mod resolve;

pub(crate) fn cache_home() -> Option<PathBuf> {
    env::var_os("KOVEN_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".koven")))
        .filter(|p| p.is_absolute())
}

/// Resolve aliases in the existing parent, never the destination itself.
pub(crate) fn export_target(output: &Path) -> Result<PathBuf, String> {
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = parent
        .canonicalize()
        .map_err(|_| "cannot access output parent")?;
    Ok(parent.join(output.file_name().ok_or("invalid output directory")?))
}

/// The protected path may be a not-yet-created test root below an existing alias.
pub(crate) fn export_overlaps(target: &Path, protected: &Path) -> Result<bool, String> {
    let overlaps = |p: &Path| {
        lang_cli_kernel::root_overlap::roots_logically_overlap_bytes(
            target.as_os_str().as_encoded_bytes(),
            p.as_os_str().as_encoded_bytes(),
        )
    };
    if overlaps(protected) {
        return Ok(true);
    }
    for ancestor in protected.ancestors() {
        let Ok(base) = ancestor.canonicalize() else {
            continue;
        };
        if ancestor == protected {
            return Ok(overlaps(&base));
        }
        let suffix = protected
            .strip_prefix(ancestor)
            .map_err(|_| "invalid protected path")?;
        if overlaps(&base.join(suffix)) {
            return Ok(true);
        }
        // The target's parent already exists. Only the first missing component
        // in that same directory can alias the proposed name. Ask the volume
        // inside a private sibling so the real destination remains unpublished.
        if target.parent() == Some(&base)
            && let Some(name) = target.file_name()
            && let Some(std::path::Component::Normal(other)) = suffix.components().next()
            && !(name.as_encoded_bytes().is_ascii() && other.as_encoded_bytes().is_ascii())
        {
            let probe = git_cache::Stage::create(&base)?;
            return fs::create_dir(probe.0.join(name))
                .and_then(|_| probe.0.join(other).try_exists())
                .map_err(|_| "cannot check output name equivalence".into());
        }
        return Ok(false);
    }
    Ok(false)
}

/// Build privately on the destination filesystem. Even an empty directory created
/// by a competing writer between preflight and publication must be preserved.
pub(crate) fn export_directory(
    output: &Path,
    populate: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    use std::{
        ffi::CString,
        io::ErrorKind,
        os::unix::{ffi::OsStrExt, fs::DirBuilderExt},
    };

    let failed = "cannot publish package directory";
    match output.symlink_metadata() {
        Ok(_) => return Err("output already exists".into()),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(_) => return Err(failed.into()),
    }
    if let Some(home) = cache_home() {
        for name in ["git", "registry", "sources.toml"] {
            if export_overlaps(output, &home.join(name))? {
                return Err("output overlaps the source cache or configuration".into());
            }
        }
    }
    let parent = output.parent().ok_or(failed)?;
    let stage = git_cache::Stage::create(parent).map_err(|_| failed)?;
    let payload = stage.0.join("payload");
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&payload)
        .map_err(|_| failed)?;
    populate(&payload)?;
    let from = CString::new(payload.as_os_str().as_bytes()).map_err(|_| failed)?;
    let to = CString::new(output.as_os_str().as_bytes()).map_err(|_| failed)?;
    #[cfg(target_os = "macos")]
    // SAFETY: both NUL-terminated path strings live through the synchronous rename.
    let rc = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    #[cfg(target_os = "linux")]
    // SAFETY: both paths are live C strings, resolved relative to the working directory.
    let rc = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    (rc == 0).then_some(()).ok_or_else(|| failed.into())
}

#[test]
fn publication_cannot_replace_an_empty_directory_created_during_export() {
    let parent = git_cache::Stage::create(&std::env::temp_dir()).unwrap();
    let target = parent.0.join("vendor");
    let result = export_directory(&target, |stage| {
        fs::write(stage.join("source"), "private").unwrap();
        fs::create_dir(&target).unwrap();
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(fs::read_dir(target).unwrap().count(), 0);
    assert_eq!(fs::read_dir(&parent.0).unwrap().count(), 1);
}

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

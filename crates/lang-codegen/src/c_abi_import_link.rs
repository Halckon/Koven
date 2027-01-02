//! Pure backend external C link-input model and linker-arg rendering (ADR-0055 I0/I1).
//!
//! Strictly `#[cfg(test)]` until `X10` / `project.toml` external-link syntax is approved.
//! Models static archives, shared libraries, and system libraries with target filtering,
//! safe name validation (rejecting linker-flag injection), and deterministic flag emission
//! for `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin`.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use super::CTarget;

/// Kind of external C library input referenced by a reverse-import plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CLinkInputKind {
    /// Prebuilt static archive (e.g. `libfoo.a`).
    StaticArchive(PathBuf),
    /// Prebuilt shared library (e.g. `libfoo.so` / `libfoo.dylib`).
    SharedLibrary(PathBuf),
    /// System library passed as `-l<name>` (e.g. `m`, `pthread`, `z`).
    SystemLibrary(String),
}

/// Target-scoped external C link declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CLinkInput {
    /// Optional target filter (`None` applies on every supported C ABI target).
    pub target: Option<CTarget>,
    /// Underlying archive, shared library, or system library input.
    pub kind: CLinkInputKind,
}

impl CLinkInput {
    /// Constructs a target-independent system library input (`-l<name>`).
    #[must_use]
    pub(crate) fn system(name: impl Into<String>) -> Self {
        Self {
            target: None,
            kind: CLinkInputKind::SystemLibrary(name.into()),
        }
    }

    /// Constructs a static archive input with optional target filter.
    #[must_use]
    pub(crate) fn static_archive(target: Option<CTarget>, path: impl Into<PathBuf>) -> Self {
        Self {
            target,
            kind: CLinkInputKind::StaticArchive(path.into()),
        }
    }

    /// Constructs a shared library input with optional target filter.
    #[must_use]
    pub(crate) fn shared_library(target: Option<CTarget>, path: impl Into<PathBuf>) -> Self {
        Self {
            target,
            kind: CLinkInputKind::SharedLibrary(path.into()),
        }
    }
}

/// Validation failure for an external C link-input specification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CLinkInputError {
    /// System library name is empty or contains disallowed characters (e.g. leading `-`, `/`, whitespace).
    InvalidSystemLibraryName(String),
    /// Archive or shared-library path is empty or contains a leading `-` (linker-flag injection).
    InvalidLibraryPath(String),
    /// Archive or shared-library path has an unexpected extension for the target platform.
    UnexpectedLibraryExtension {
        path: String,
        expected: &'static str,
    },
}

fn validate_system_library_name(name: &str) -> Result<(), CLinkInputError> {
    if name.is_empty()
        || name.starts_with('-')
        || !name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '+' | '-'))
    {
        return Err(CLinkInputError::InvalidSystemLibraryName(name.to_owned()));
    }
    Ok(())
}

fn validate_library_path(path: &Path, expected_ext: &'static str) -> Result<(), CLinkInputError> {
    let raw = path.to_string_lossy();
    if raw.is_empty() || raw.starts_with('-') || raw.contains('\0') {
        return Err(CLinkInputError::InvalidLibraryPath(raw.into_owned()));
    }
    match path.extension().and_then(|ext| ext.to_str()) {
        Some(ext) if ext == expected_ext => Ok(()),
        _ => Err(CLinkInputError::UnexpectedLibraryExtension {
            path: raw.into_owned(),
            expected: expected_ext,
        }),
    }
}

/// Filters, validates, deduplicates, and renders linker arguments for `target`.
///
/// Order is preserved per kind: prebuilt static archives, shared libraries, rpaths,
/// then system libraries (`-l<name>`).
pub(crate) fn render_c_import_linker_args(
    target: CTarget,
    inputs: &[CLinkInput],
) -> Result<Vec<String>, CLinkInputError> {
    let shared_ext = match target {
        CTarget::X86_64LinuxGnu => "so",
        CTarget::Aarch64AppleDarwin => "dylib",
    };

    let mut seen_archives = BTreeSet::new();
    let mut seen_shared = BTreeSet::new();
    let mut seen_system = BTreeSet::new();
    let mut seen_rpaths = BTreeSet::new();

    let mut archives = Vec::new();
    let mut shared = Vec::new();
    let mut rpaths = Vec::new();
    let mut system = Vec::new();

    for input in inputs {
        if let Some(filter) = input.target
            && filter != target
        {
            continue;
        }
        match &input.kind {
            CLinkInputKind::StaticArchive(path) => {
                validate_library_path(path, "a")?;
                let rendered = path.to_string_lossy().into_owned();
                if seen_archives.insert(rendered.clone()) {
                    archives.push(rendered);
                }
            }
            CLinkInputKind::SharedLibrary(path) => {
                validate_library_path(path, shared_ext)?;
                let rendered = path.to_string_lossy().into_owned();
                if seen_shared.insert(rendered.clone()) {
                    if let Some(parent) = path.parent() {
                        let parent_str = parent.to_string_lossy();
                        if !parent_str.is_empty() && seen_rpaths.insert(parent_str.to_string()) {
                            rpaths.push(format!("-Wl,-rpath,{parent_str}"));
                        }
                    }
                    shared.push(rendered);
                }
            }
            CLinkInputKind::SystemLibrary(name) => {
                validate_system_library_name(name)?;
                if seen_system.insert(name.clone()) {
                    system.push(format!("-l{name}"));
                }
            }
        }
    }

    let mut args = Vec::with_capacity(archives.len() + shared.len() + rpaths.len() + system.len());
    args.extend(archives);
    args.extend(shared);
    args.extend(rpaths);
    args.extend(system);
    Ok(args)
}

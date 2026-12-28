//! Offline koven.registry v1 validation and explicit private source preparation.
mod client;
mod publish;
pub(crate) use client::vendor;
pub use client::{catalog, fetch};
pub use publish::package;

use std::{collections::BTreeMap, path::Path};

use semver::Version;
use sha2::{Digest, Sha256};
use toml::{Table, Value};

use super::{
    Dependencies, Package, Requirement, Source, finish_digest, valid_archive_path, valid_url,
    validate_package,
};
use crate::manifest::{SUPPORTED_LANGUAGE_VERSIONS, parse_file};

const INVALID_INDEX: &str = "invalid koven.registry v1 index";
const INVALID_MANIFEST: &str = "invalid registry project.toml";
const INVALID_TAR: &str = "invalid registry source tar";

/// A single registry snapshot. Selected releases must be verified before use.
pub struct Index {
    registry: String,
    releases: BTreeMap<(String, Version), Release>,
}

struct Release {
    package: Package,
    language: String,
    download: String,
}

impl Index {
    /// Read a UTF-8 TOML snapshot bound to the caller's exact HTTPS registry URL.
    /// Each release carries a unique name/version pair and explicit registry edges.
    pub fn parse(expected_registry: &str, text: &str) -> Result<Self, String> {
        let table = text.parse::<Table>().map_err(|_| INVALID_INDEX)?;
        if table.len() != 4
            || string(&table, "schema")? != "koven.registry"
            || table.get("version").and_then(Value::as_integer) != Some(1)
            || string(&table, "registry")? != expected_registry
            || !valid_url(expected_registry)
        {
            return Err(INVALID_INDEX.into());
        }
        let rows = table
            .get("release")
            .and_then(Value::as_array)
            .ok_or(INVALID_INDEX)?;
        let mut releases = BTreeMap::new();
        for row in rows {
            let row = row.as_table().ok_or(INVALID_INDEX)?;
            let language = string(row, "language-version")?;
            let download = string(row, "download")?;
            if row.len() != 7
                || !SUPPORTED_LANGUAGE_VERSIONS.contains(&language)
                || !valid_url(download)
            {
                return Err(INVALID_INDEX.into());
            }
            let version = Version::parse(string(row, "version")?).map_err(|_| INVALID_INDEX)?;
            let package = Package {
                name: string(row, "name")?.into(),
                source: Source::Registry {
                    registry: expected_registry.into(),
                    version: version.clone(),
                },
                sha256: string(row, "sha256")?.into(),
                dependencies: dependencies(row.get("dependencies").ok_or(INVALID_INDEX)?)?,
                yanked: row
                    .get("yanked")
                    .and_then(Value::as_bool)
                    .ok_or(INVALID_INDEX)?,
            };
            validate_package(&package)?;
            let key = (package.name.clone(), version);
            let release = Release {
                package,
                language: language.into(),
                download: download.into(),
            };
            if releases.insert(key, release).is_some() {
                return Err("repeated registry release".into());
            }
        }
        Ok(Self {
            registry: expected_registry.into(),
            releases,
        })
    }

    /// Before adopting another snapshot, require every old identity to remain present.
    /// Only withdrawal status may change on existing releases.
    pub fn check_update(&self, newer: &Self) -> Result<(), String> {
        if self.registry != newer.registry {
            return Err("registry origin changed".into());
        }
        for (key, old) in &self.releases {
            let new = newer.releases.get(key).ok_or("registry release removed")?;
            if old.language != new.language
                || old.download != new.download
                || old.package.sha256 != new.package.sha256
                || old.package.dependencies != new.package.dependencies
            {
                return Err("immutable registry release changed".into());
            }
        }
        Ok(())
    }

    /// Verify the supplied download location and exact, uncompressed tar bytes.
    /// Forward withdrawal state to the resolver so previously locked pins can be reused.
    pub fn verify(
        &self,
        name: &str,
        version: &Version,
        download: &str,
        bytes: &[u8],
    ) -> Result<Package, String> {
        let release = self
            .releases
            .get(&(name.into(), version.clone()))
            .ok_or("unknown registry release")?;
        if release.download != download {
            return Err("registry download URL mismatch".into());
        }
        verify_tar(bytes, release, version)?;
        Ok(release.package.clone())
    }
}

fn string<'a>(table: &'a Table, field: &str) -> Result<&'a str, String> {
    table
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("expected registry string field {field}"))
}

fn dependencies(value: &Value) -> Result<Dependencies, String> {
    let invalid = "invalid registry dependencies";
    let mut result = Dependencies::new();
    for (name, edge) in value.as_table().ok_or(invalid)? {
        let table = edge.as_table().filter(|t| t.len() == 2).ok_or(invalid)?;
        let registry = string(table, "registry")?.into();
        let version = string(table, "version")?.parse().map_err(|_| invalid)?;
        result.insert(name.clone(), Requirement::Registry { registry, version });
    }
    Ok(result)
}

type Files<'a> = BTreeMap<String, &'a [u8]>;

// Borrow only verified regular-file bodies. The cache never reinterprets paths or tar metadata.
fn verify_tar<'a>(
    bytes: &'a [u8],
    release: &Release,
    version: &Version,
) -> Result<Files<'a>, String> {
    if finish_digest(Sha256::new_with_prefix(bytes)) != release.package.sha256 {
        return Err("registry artifact SHA-256 mismatch".into());
    }
    let mut archive = tar::Archive::new(bytes);
    let mut files = Files::new();
    // Raw iteration exposes PAX and GNU extension records so they cannot rewrite file paths.
    for entry in archive.entries().map_err(|_| INVALID_TAR)?.raw(true) {
        let entry = entry.map_err(|_| INVALID_TAR)?;
        let path = entry.path_bytes();
        let path = std::str::from_utf8(&path).map_err(|_| INVALID_TAR)?;
        let start = usize::try_from(entry.raw_file_position()).map_err(|_| INVALID_TAR)?;
        let size = usize::try_from(entry.size()).map_err(|_| INVALID_TAR)?;
        let body = bytes
            .get(start..)
            .and_then(|b| b.get(..size))
            .ok_or(INVALID_TAR)?;
        if !entry.header().entry_type().is_file()
            || !valid_archive_path(path)
            || files.insert(path.to_owned(), body).is_some()
        {
            return Err("unsafe or repeated registry archive member".into());
        }
    }
    // The iterator consumes the first zero block or accepts EOF. Require the second
    // block too, and reject concatenated archives or hidden trailing payloads.
    let tail = archive.into_inner();
    if tail.len() < 512 || !tail.len().is_multiple_of(512) || tail.iter().any(|&byte| byte != 0) {
        return Err(INVALID_TAR.into());
    }
    for file in files.keys() {
        if file
            .match_indices('/')
            .any(|(i, _)| files.contains_key(&file[..i]))
        {
            return Err("registry file also used as a directory".into());
        }
    }
    let manifest = std::str::from_utf8(files.get("project.toml").ok_or(INVALID_MANIFEST)?)
        .map_err(|_| INVALID_MANIFEST)?;
    let roots = verify_manifest(manifest, release, version)?;
    for root in &roots {
        let prefix = format!("{root}/");
        if !files
            .range(prefix.clone()..)
            .next()
            .is_some_and(|(s, _)| s.starts_with(&prefix))
        {
            return Err("missing registry source root".into());
        }
    }
    if !files.keys().any(|file| {
        let path = Path::new(file);
        path.extension().is_some_and(|ext| ext == "ko")
            && path
                .parent()
                .is_some_and(|parent| roots.iter().any(|root| parent.starts_with(root)))
    }) {
        return Err("no registry sources in declared roots".into());
    }
    Ok(files)
}

fn verify_manifest(
    text: &str,
    release: &Release,
    version: &Version,
) -> Result<Vec<String>, String> {
    let mut table = text.parse::<Table>().map_err(|_| INVALID_MANIFEST)?;
    let edges = table
        .remove("dependencies")
        .as_ref()
        .map(dependencies)
        .transpose()?
        .unwrap_or_default();
    let project = table
        .get_mut("project")
        .and_then(Value::as_table_mut)
        .ok_or(INVALID_MANIFEST)?;
    let declared = project.remove("version").ok_or(INVALID_MANIFEST)?;
    if declared.as_str() != Some(version.to_string().as_str())
        || string(project, "language-version")? != release.language
        || edges != release.package.dependencies
    {
        return Err("registry metadata disagrees with project.toml".into());
    }
    // Preserve the compiler's strict local schema after consuming publication-only fields.
    let local = toml::to_string(&table).map_err(|_| INVALID_MANIFEST)?;
    let parsed = parse_file(Path::new("project.toml"), &local).map_err(|_| INVALID_MANIFEST)?;
    let project = parsed.project.ok_or(INVALID_MANIFEST)?;
    if parsed.members.is_some() || project.name != release.package.name {
        return Err("expected a single matching registry project".into());
    }
    let roots: Vec<_> = project
        .source_roots
        .iter()
        .chain(&project.test_roots)
        .collect();
    for (i, root) in roots.iter().enumerate() {
        if roots[i + 1..].iter().any(|other| {
            lang_cli_kernel::root_overlap::roots_logically_overlap_bytes(
                root.as_bytes(),
                other.as_bytes(),
            )
        }) {
            return Err("overlapping registry source roots".into());
        }
    }
    Ok(project.source_roots)
}

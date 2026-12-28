//! Produce one reviewable release without fetching dependencies or changing a registry.
use super::{Digest, Sha256, Table, Value, Version, client, finish_digest};
use crate::{manifest, package::export_directory, project};
use std::{fs, path::Path};

const INVALID: &str = "expected a single project.toml with explicit language-version";
const ARCHIVE: &str = "cannot encode release as a portable registry tar";

/// Stage a deterministic mirror fragment. The receiver still owns authorization,
/// checking the current catalog and committing the release.
pub fn package(path: &Path, registry: &str, version: &str, output: &Path) -> Result<(), String> {
    client::validate_registry(registry)?;
    let version = Version::parse(version).map_err(|_| "expected an exact release version")?;
    if path.file_name().is_none_or(|n| n != "project.toml")
        || !path.symlink_metadata().is_ok_and(|m| m.is_file())
    {
        return Err(INVALID.into());
    }
    let input = fs::read_to_string(path).map_err(|_| "cannot read project.toml")?;
    let file = manifest::parse_file(path, &input).map_err(|_| INVALID)?;
    let project = file
        .project
        .filter(|p| file.members.is_none() && p.language_version_declared)
        .ok_or(INVALID)?;
    if project.dependencies.iter().any(|(name, dep)| {
        name == &project.name || !matches!(dep, manifest::Dependency::Registry { registry: origin, .. } if origin == registry)
    }) {
        return Err("release dependencies must be other packages in the same registry".into());
    }

    let output = crate::package::export_target(output)?;
    project::check_export_output(path, &project, &output)?;

    // Preserve the declared version constraints, without comments or test-only roots.
    let mut table = input.parse::<Table>().map_err(|_| INVALID)?;
    let metadata = table
        .get_mut("project")
        .and_then(Value::as_table_mut)
        .ok_or(INVALID)?;
    metadata.remove("test-roots");
    metadata.insert("version".into(), version.to_string().into());
    let mut row = metadata.clone();
    row.remove("source-roots");
    let edges = table
        .get("dependencies")
        .cloned()
        .unwrap_or_else(|| Table::new().into());
    row.insert("dependencies".into(), edges);
    let manifest = toml::to_string(&table).map_err(|_| INVALID)?;
    let sources = project::publication_sources(path, project).map_err(|e| e.to_string())?;
    let bytes = archive(&manifest, &sources)?;
    let sha = finish_digest(Sha256::new_with_prefix(&bytes));
    let artifact = format!("{sha}.tar");
    let download = format!("{registry}/{artifact}");
    row.insert("download".into(), download.clone().into());
    row.insert("sha256".into(), sha.into());
    row.insert("yanked".into(), false.into());
    let index = Table::from_iter([
        ("schema".to_owned(), Value::from("koven.registry")),
        ("version".to_owned(), 1.into()),
        ("registry".to_owned(), registry.into()),
        ("release".to_owned(), Value::Array(vec![row.into()])),
    ]);
    let index = toml::to_string(&index).map_err(|_| INVALID)?;
    if index.len() > client::INDEX_LIMIT {
        return Err("release metadata exceeds registry index limit".into());
    }
    client::private_index(registry, index.as_bytes())?.verify(
        sources.name(),
        &version,
        &download,
        &bytes,
    )?;
    export_directory(&output, |dir| {
        fs::write(dir.join(artifact), bytes)
            .and_then(|_| fs::write(dir.join("index.toml"), index))
            .map_err(|_| "cannot stage registry release".into())
    })
}

fn archive(manifest: &str, sources: &project::ProjectSourceSet) -> Result<Vec<u8>, String> {
    let mut tar = tar::Builder::new(Vec::new());
    // Include the two terminating zero blocks in the transport budget.
    let mut remaining = client::TAR_LIMIT - 1024;
    let mut append = |path: &str, text: &str| -> Result<(), String> {
        remaining = remaining
            .checked_sub(512 + text.len().next_multiple_of(512))
            .ok_or("release exceeds registry tar limit")?;
        let mut header = tar::Header::new_ustar();
        header.set_path(path).map_err(|_| ARCHIVE)?;
        header.set_size(text.len() as u64);
        header.set_mode(0o644);
        header.set_mtime(0);
        header.set_cksum();
        tar.append(&header, text.as_bytes())
            .map_err(|_| ARCHIVE.into())
    };
    append("project.toml", manifest)?;
    for source in sources.sources() {
        let path = format!("{}/{}", source.root_identity(), source.logical_path());
        append(&path, source.text())?;
    }
    tar.into_inner().map_err(|_| ARCHIVE.into())
}

//! G02 reads one explicit private registry. A mirror replaces all transport for that source.
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use sha2::{Digest, Sha256};

use super::{
    super::{
        Lock,
        git_cache::{Stage, snapshot_files},
    },
    Files, Index, Package, Release, Requirement, Source, finish_digest, valid_url,
    validate_package, verify_tar,
};

pub(super) const INDEX_LIMIT: usize = 8 * 1024 * 1024;
pub(super) const TAR_LIMIT: usize = 64 * 1024 * 1024;
const IO: &str = "cannot access private registry files";
const HTTPS: &str = "private registry HTTPS request failed";
const MISMATCH: &str = "registry cache disagrees with locked source";
const UNKNOWN: &str = "locked release missing from private registry";

/// Refresh one private registry without downloading any archive. The previous lock
/// protects known release identities even when this machine has no cached index yet.
pub fn catalog(
    registry: &str,
    mirror: Option<&Path>,
    cache: &Path,
    previous: Option<&Lock>,
) -> Result<Vec<Package>, String> {
    let root = registry_dir(cache, registry)?;
    let (index, bytes) = download_index(registry, mirror)?;
    publish_index(&root, &index, &bytes, previous)?;
    Ok(index.releases.into_values().map(|r| r.package).collect())
}

/// Prepare only this locked package. On a hit, verify the entire tree without consulting
/// either transport, including when online fetches would otherwise be permitted.
/// Pass the project lock when available to protect all its pins on a cold index read.
pub fn fetch(
    package: &Package,
    mirror: Option<&Path>,
    cache: &Path,
    offline: bool,
    lock: Option<&Lock>,
) -> Result<PathBuf, String> {
    validate_package(package)?;
    let Source::Registry { registry, version } = &package.source else {
        return Err("expected a locked registry package".into());
    };
    let root = registry_dir(cache, registry)?;
    let destination = root.join(&package.sha256);
    let key = (package.name.clone(), version.clone());
    let ready = directory(cache)? && directory(&root)?;
    let hit = ready && directory(&destination)?;
    if !hit && offline {
        return Err(format!(
            "missing cached registry package {} {version} from {registry}",
            package.name
        ));
    }
    let cached = if ready {
        let _guard = index_read_lock(&root)?;
        cached_index(&root, registry)?
    } else {
        None
    };
    let (index, fresh) = match cached {
        Some(index) if index.releases.contains_key(&key) => (index, None),
        _ if hit => return Err(MISMATCH.into()),
        _ => {
            let (new, bytes) = download_index(registry, mirror)?;
            (new, Some(bytes))
        }
    };
    let release = locked_release(&index, package, version)?;
    if hit {
        return verified(&destination, release, version);
    }
    if let Some(bytes) = fresh {
        publish_index(&root, &index, &bytes, lock)?;
    }

    let name = format!("{}.tar", package.sha256);
    let bytes = download(mirror, &name, &release.download, TAR_LIMIT)?;
    let files = verify_tar(&bytes, release, version)?;
    let stage = Stage::create(&root).map_err(|_| IO)?;
    let bundle = stage.0.join("package");
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&bundle)
        .map_err(|_| IO)?;
    write_new(&bundle.join("source.tar"), &bytes)?;
    let tree = bundle.join("tree");
    for (path, body) in &files {
        let target = tree.join(path);
        fs::create_dir_all(target.parent().ok_or(IO)?).map_err(|_| IO)?;
        write_new(&target, body)?;
    }
    // Recheck spellings before publication, including on case-folding filesystems.
    verify_tree(&tree, &files)?;
    match fs::rename(&bundle, &destination) {
        Ok(()) => Ok(destination.join("tree")),
        Err(_) if directory(&destination)? => verified(&destination, release, version),
        Err(_) => Err(IO.into()),
    }
}

fn locked_release<'a>(
    index: &'a Index,
    package: &Package,
    version: &semver::Version,
) -> Result<&'a Release, String> {
    let key = (package.name.clone(), version.clone());
    let release = index.releases.get(&key).ok_or(UNKNOWN)?;
    // Withdrawal only affects fresh selection. The lock still binds the original bytes and edges.
    if package.sha256 != release.package.sha256
        || package.dependencies != release.package.dependencies
    {
        return Err("immutable registry release disagrees with lock".into());
    }
    Ok(release)
}

/// Keep only locked releases. Re-serializing drops comments and copying named
/// inputs individually excludes local configuration and unrelated bundle files.
pub(crate) fn vendor(lock: &Lock, cache: &Path, output: &Path) -> Result<(), String> {
    use std::collections::BTreeMap;

    let mut registries = BTreeMap::new();
    for p in &lock.packages {
        if let Source::Registry { registry, version } = &p.source {
            registries
                .entry(registry)
                .or_insert_with(BTreeMap::new)
                .insert(p.name.as_str(), (version.to_string(), p.sha256.as_str()));
        }
    }
    for (registry, pins) in registries {
        let root = registry_dir(cache, registry)?;
        let dest = registry_dir(output, registry)?;
        let bytes = {
            let _guard = index_read_lock(&root)?;
            read_file(&root.join("index.toml"), INDEX_LIMIT)?.ok_or(MISMATCH)?
        };
        let mut table = std::str::from_utf8(&bytes)
            .map_err(|_| MISMATCH)?
            .parse::<toml::Table>()
            .map_err(|_| MISMATCH)?;
        let releases = table
            .get_mut("release")
            .and_then(toml::Value::as_array_mut)
            .ok_or(MISMATCH)?;
        releases.retain(|row| {
            row.get("name")
                .and_then(toml::Value::as_str)
                .and_then(|name| pins.get(name))
                .is_some_and(|(version, _)| {
                    row.get("version").and_then(toml::Value::as_str) == Some(version)
                })
        });
        fs::create_dir_all(&dest).map_err(|_| IO)?;
        let index = toml::to_string(&table).map_err(|_| MISMATCH)?;
        write_new(&dest.join("index.toml"), index.as_bytes())?;
        for (_, sha) in pins.into_values() {
            let bundle = root.join(sha);
            let target = dest.join(sha);
            let bytes = read_file(&bundle.join("source.tar"), TAR_LIMIT)?.ok_or(MISMATCH)?;
            fs::create_dir(&target).map_err(|_| IO)?;
            write_new(&target.join("source.tar"), &bytes)?;
            super::super::git_cache::copy_tree(&bundle.join("tree"), &target.join("tree"))?;
        }
    }
    Ok(())
}

fn verified(
    bundle: &Path,
    release: &Release,
    version: &semver::Version,
) -> Result<PathBuf, String> {
    let bytes = read_file(&bundle.join("source.tar"), TAR_LIMIT)?.ok_or(MISMATCH)?;
    let files = verify_tar(&bytes, release, version)?;
    let tree = bundle.join("tree");
    verify_tree(&tree, &files)?;
    Ok(tree)
}

fn verify_tree(tree: &Path, files: &Files<'_>) -> Result<(), String> {
    let actual = snapshot_files(tree).map_err(|_| MISMATCH)?;
    if actual.iter().ne(files.keys()) {
        return Err(MISMATCH.into());
    }
    for (path, body) in files {
        if read_file(&tree.join(path), body.len())?.as_deref() != Some(*body) {
            return Err(MISMATCH.into());
        }
    }
    Ok(())
}

fn registry_dir(cache: &Path, registry: &str) -> Result<PathBuf, String> {
    validate_registry(registry)?;
    Ok(cache.join(finish_digest(Sha256::new_with_prefix(registry))))
}

pub(super) fn validate_registry(registry: &str) -> Result<(), String> {
    let invalid = "expected a private HTTPS registry base without a trailing slash";
    let uri = fluent_uri::Uri::parse(registry).map_err(|_| invalid)?;
    let path = uri.path().as_str();
    if !valid_url(registry)
        || registry.contains('%')
        || (!path.is_empty() && !path.strip_prefix('/').is_some_and(plain_path))
    {
        return Err(invalid.into());
    }
    Ok(())
}

// Restrict the G02 transport to plain path segments. G01 can separately verify CDN addresses.
fn plain_path(path: &str) -> bool {
    path.split('/').all(|part| {
        !matches!(part, "" | "." | "..")
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-~_+".contains(&b))
    })
}

pub(super) fn private_index(registry: &str, bytes: &[u8]) -> Result<Index, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "expected a UTF-8 registry index")?;
    let index = Index::parse(registry, text)?;
    let base = format!("{registry}/");
    for release in index.releases.values() {
        if !release.download.strip_prefix(&base).is_some_and(plain_path)
            || !release.package.dependencies.values().all(|dep| {
                matches!(dep, Requirement::Registry { registry: other, .. } if other == registry)
            })
        {
            return Err("download and dependencies must stay within the private registry".into());
        }
    }
    Ok(index)
}

// A concurrent rename can drop the old index's link count to zero between
// open and metadata. Hold the writer's directory lock through each read.
fn index_read_lock(root: &Path) -> Result<File, String> {
    let guard = File::open(root).map_err(|_| IO)?;
    guard.lock_shared().map_err(|_| IO)?;
    Ok(guard)
}

fn cached_index(root: &Path, registry: &str) -> Result<Option<Index>, String> {
    read_file(&root.join("index.toml"), INDEX_LIMIT)?
        .as_deref()
        .map(|bytes| private_index(registry, bytes))
        .transpose()
}

fn download_index(registry: &str, mirror: Option<&Path>) -> Result<(Index, Vec<u8>), String> {
    let url = format!("{registry}/index.toml");
    let bytes = download(mirror, "index.toml", &url, INDEX_LIMIT)?;
    Ok((private_index(registry, &bytes)?, bytes))
}

fn publish_index(
    root: &Path,
    new: &Index,
    bytes: &[u8],
    lock: Option<&Lock>,
) -> Result<(), String> {
    // The first fetch publishes the whole index. A changed transitive pin must not become
    // the immutable baseline before the caller reaches that package.
    if let Some(lock) = lock {
        for package in &lock.packages {
            if let Source::Registry { registry, version } = &package.source
                && registry == &new.registry
            {
                locked_release(new, package, version)
                    .map_err(|e| format!("{e} for {}", package.name))?;
            }
        }
    }
    let cache = root.parent().ok_or(IO)?;
    fs::create_dir_all(cache).map_err(|_| IO)?;
    if !directory(cache)? {
        return Err(IO.into());
    }
    fs::create_dir_all(root).map_err(|_| IO)?;
    if !directory(root)? {
        return Err(IO.into());
    }
    // Lock the stable directory, not the index inode that rename replaces.
    let guard = File::open(root).map_err(|_| IO)?;
    guard.lock().map_err(|_| IO)?;
    if let Some(old) = cached_index(root, &new.registry)? {
        old.check_update(new)?;
    }
    let stage = Stage::create(root).map_err(|_| IO)?;
    let staged = stage.0.join("index.toml");
    write_new(&staged, bytes)?;
    fs::rename(staged, root.join("index.toml")).map_err(|_| IO)?;
    Ok(())
}

fn directory(path: &Path) -> Result<bool, String> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_dir() => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        _ => Err(IO.into()),
    }
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    File::create_new(path)
        .and_then(|mut out| out.write_all(bytes))
        .map_err(|_| IO.into())
}

fn read_file(path: &Path, limit: usize) -> Result<Option<Vec<u8>>, String> {
    let file = match File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(IO.into()),
    };
    let meta = file.metadata().map_err(|_| IO)?;
    if !meta.is_file() || meta.nlink() != 1 || meta.len() > limit as u64 {
        return Err(IO.into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| IO)?;
    if bytes.len() > limit {
        return Err(IO.into());
    }
    Ok(Some(bytes))
}

fn download(mirror: Option<&Path>, name: &str, url: &str, limit: usize) -> Result<Vec<u8>, String> {
    if let Some(dir) = mirror {
        if !dir.is_absolute() || !directory(dir)? {
            return Err("expected an absolute private registry mirror directory".into());
        }
        return read_file(&dir.join(name), limit)?
            .ok_or_else(|| "missing private registry mirror file".into());
    }
    // No ambient curl config, redirects, URL expansion, credential files or raw subprocess errors.
    let mut child = Command::new("curl")
        .env_clear()
        .env("PATH", std::env::var_os("PATH").ok_or(HTTPS)?)
        .args([
            "--disable",
            "--silent",
            "--fail",
            "--proto",
            "=https",
            "--globoff",
            "--max-redirs",
            "0",
            "--max-time",
            "60",
            "--max-filesize",
            &limit.to_string(),
            "--write-out",
            "%{http_code}",
            "--url",
            url,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| HTTPS)?;
    // Limit even chunked responses independently of the installed curl version.
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .ok_or(HTTPS)?
        .take(limit as u64 + 4)
        .read_to_end(&mut bytes);
    let invalid = read.is_err() || bytes.len() > limit + 3;
    if invalid {
        let _ = child.kill();
    }
    if !child.wait().map_err(|_| HTTPS)?.success() || invalid || !bytes.ends_with(b"200") {
        return Err(HTTPS.into());
    }
    bytes.truncate(bytes.len() - 3);
    Ok(bytes)
}

#[test]
fn vendor_waits_for_an_index_writer_before_reopening_the_index() {
    use std::{sync::mpsc, thread, time::Duration};
    let parent = Stage::create(&std::env::temp_dir()).unwrap();
    let registry = "https://example.org";
    let root = registry_dir(&parent.0, registry).unwrap();
    fs::create_dir(&root).unwrap();
    let writer = File::open(&root).unwrap();
    writer.lock().unwrap();
    let lock = Lock {
        root: "app".into(),
        dependencies: Default::default(),
        packages: vec![Package {
            name: "lib".into(),
            source: Source::Registry {
                registry: registry.into(),
                version: semver::Version::new(1, 0, 0),
            },
            sha256: "a".repeat(64),
            dependencies: Default::default(),
            yanked: false,
        }],
    };
    thread::scope(|scope| {
        let (tx, rx) = mpsc::channel();
        let home = &parent.0;
        scope.spawn(move || {
            tx.send(None).unwrap();
            tx.send(Some(vendor(&lock, home, &home.join("output"))))
                .unwrap();
        });
        assert_eq!(rx.recv().unwrap(), None);
        let blocked = rx.recv_timeout(Duration::from_millis(250));
        writer.unlock().unwrap();
        // A reader cannot observe the absent index until the writer has finished.
        assert_eq!(blocked, Err(mpsc::RecvTimeoutError::Timeout));
        assert_eq!(rx.recv().unwrap(), Some(Err(MISMATCH.into())));
    });
}

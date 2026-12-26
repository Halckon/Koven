//! Local Git object reader and verified, atomically published P04 source snapshots.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

use lang_cli_kernel::temp_dir_retry::TEMP_DIR_MAX_ATTEMPTS;
use sha2::{Digest, Sha256};

use super::{
    Package, Requirement, Source, finish_digest, local_manifest, valid_commit, valid_digest,
    valid_git, valid_subdir,
};

const IO: &str = "cannot read or publish Git snapshot";
const UNSAFE: &str = "unsafe entry in Git snapshot";
const MISMATCH: &str = "Git snapshot SHA-256 mismatch";

/// Hash the full tree of a pinned commit, independent of checkout, refs and archive format.
pub fn snapshot_digest(repository: &Path, commit: &str) -> Result<String, String> {
    if !valid_commit(commit) {
        return Err("expected a full Git commit".into());
    }
    let stage = Stage::create(&std::env::temp_dir())?;
    read_git(repository, commit, &stage.0, None)
}

/// Recheck cache hits offline. A cold fetch publishes only the verified full tree.
pub fn fetch(
    repository: &Path,
    commit: &str,
    expected_sha256: &str,
    cache: &Path,
) -> Result<PathBuf, String> {
    if !valid_commit(commit) || !valid_digest(expected_sha256) {
        return Err("invalid Git lock identity".into());
    }
    fs::create_dir_all(cache).map_err(|_| IO)?;
    require_directory(cache)?;
    let root = cache.join(format!("{commit}-{expected_sha256}"));
    match root.symlink_metadata() {
        Ok(_) => return verified(&root, expected_sha256),
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        Err(_) => return Err(IO.into()),
    }

    let stage = Stage::create(cache)?;
    let tree = stage.0.join("tree");
    fs::create_dir(&tree).map_err(|_| IO)?;
    if read_git(repository, commit, &stage.0, Some(&tree))? != expected_sha256 {
        return Err(MISMATCH.into());
    }
    // Reject collisions or filename transformations on the host before publication.
    verified(&tree, expected_sha256)?;
    match fs::rename(&tree, &root) {
        Ok(()) => Ok(root),
        // A competing process may have published while we were reading Git.
        Err(_) if root.exists() => verified(&root, expected_sha256),
        Err(_) => Err(IO.into()),
    }
}

pub(super) struct Stage(pub(super) PathBuf);

impl Stage {
    pub(super) fn create(parent: &Path) -> Result<Self, String> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        for _ in 0..TEMP_DIR_MAX_ATTEMPTS {
            let path = parent.join(format!(
                ".koven-git-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(_) => break,
            }
        }
        Err(IO.into())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// A fresh bare repository supplies config and refs. Only the object directory comes
// from the controlled local source, so replacement refs, hooks and filters cannot run.
fn git_command(dir: &Path, objects: Option<&Path>) -> Result<Command, String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").ok_or(IO)?)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1");
    if let Some(objects) = objects {
        cmd.env("GIT_OBJECT_DIRECTORY", objects);
    }
    Ok(cmd)
}

fn git(dir: &Path, objects: Option<&Path>, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = git_command(dir, objects)?
        .args(args)
        .output()
        .map_err(|_| IO)?;
    if !output.status.success() {
        return Err("cannot read locked Git commit or object".into());
    }
    Ok(output.stdout)
}

fn read_git(
    repository: &Path,
    commit: &str,
    stage: &Path,
    destination: Option<&Path>,
) -> Result<String, String> {
    let metadata = repository.join(".git");
    let repo = if metadata.is_dir() {
        &metadata
    } else {
        repository
    };
    let objects = repo.join("objects").canonicalize().map_err(|_| IO)?;
    let format = if commit.len() == 40 {
        "--object-format=sha1"
    } else {
        "--object-format=sha256"
    };
    git(
        stage,
        None,
        &["init", "--bare", "--template=", "--quiet", format],
    )?;
    if git(stage, Some(&objects), &["cat-file", "-t", commit])? != b"commit\n" {
        return Err("locked Git object is not a commit".into());
    }
    let listing = git(
        stage,
        Some(&objects),
        &["ls-tree", "-rz", "--full-tree", commit],
    )?;
    let mut entries = BTreeMap::new();
    for record in std::str::from_utf8(&listing)
        .map_err(|_| UNSAFE)?
        .split_terminator('\0')
    {
        let (header, path) = record.split_once('\t').ok_or(UNSAFE)?;
        let blob = header
            .strip_prefix("100644 blob ")
            .or_else(|| header.strip_prefix("100755 blob "))
            .ok_or(UNSAFE)?;
        check_path(path)?;
        if !valid_commit(blob) || entries.insert(path, blob).is_some() {
            return Err(UNSAFE.into());
        }
    }
    let mut child = git_command(stage, Some(&objects))?
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| IO)?;
    // Close both pipes on every exit, including a failed write to the staging tree.
    let result = read_batch(&mut child, entries, destination);
    if result.is_err() {
        let _ = child.kill();
    }
    if !child.wait().map_err(|_| IO)?.success() {
        return Err("cannot read locked Git object batch".into());
    }
    result
}

fn read_batch(
    child: &mut Child,
    entries: BTreeMap<&str, &str>,
    destination: Option<&Path>,
) -> Result<String, String> {
    let mut requests = child.stdin.take().ok_or(IO)?;
    let mut blobs = BufReader::new(child.stdout.take().ok_or(IO)?);
    let mut digest = start_digest();
    let mut header = String::new();
    for (path, blob) in entries {
        // Request one object at a time so neither pipe can fill while waiting for the other.
        writeln!(requests, "{blob}").map_err(|_| IO)?;
        header.clear();
        (&mut blobs)
            .take(128)
            .read_line(&mut header)
            .map_err(|_| IO)?;
        let size = header
            .strip_prefix(blob)
            .and_then(|s| s.strip_prefix(" blob "))
            .and_then(|s| s.strip_suffix('\n'))
            .and_then(|s| s.parse::<u64>().ok())
            .ok_or(IO)?;
        let output = if let Some(root) = destination {
            let file = root.join(path);
            fs::create_dir_all(file.parent().ok_or(UNSAFE)?).map_err(|_| IO)?;
            Some(fs::File::create_new(file).map_err(|_| IO)?)
        } else {
            None
        };
        hash_file(&mut digest, path, size, &mut blobs, output)?;
        let mut delimiter = [0];
        blobs.read_exact(&mut delimiter).map_err(|_| IO)?;
        if delimiter != *b"\n" {
            return Err(IO.into());
        }
    }
    drop(requests);
    if !blobs.fill_buf().map_err(|_| IO)?.is_empty() {
        return Err(IO.into());
    }
    Ok(finish_digest(digest))
}

fn check_path(path: &str) -> Result<(), String> {
    if !super::valid_archive_path(path) {
        return Err(UNSAFE.into());
    }
    Ok(())
}

fn start_digest() -> Sha256 {
    Sha256::new_with_prefix(b"koven.git.snapshot.v1\0")
}

// In UTF-8 path byte order, prefix each path and raw blob with its u64 big-endian size.
// Both regular modes normalize to source bytes only. No host metadata enters the digest.
fn hash_file(
    digest: &mut Sha256,
    path: &str,
    size: u64,
    source: &mut impl Read,
    mut output: Option<fs::File>,
) -> Result<(), String> {
    digest.update((path.len() as u64).to_be_bytes());
    digest.update(path.as_bytes());
    digest.update(size.to_be_bytes());
    let mut buffer = [0; 32 * 1024];
    let mut remaining = size;
    while remaining > 0 {
        let count = remaining.min(buffer.len() as u64) as usize;
        let chunk = &mut buffer[..count];
        source.read_exact(chunk).map_err(|_| IO)?;
        digest.update(&*chunk);
        if let Some(file) = &mut output {
            file.write_all(chunk).map_err(|_| IO)?;
        }
        remaining -= count as u64;
    }
    Ok(())
}

fn require_directory(dir: &Path) -> Result<(), String> {
    if !dir.symlink_metadata().map_err(|_| IO)?.is_dir() {
        return Err(UNSAFE.into());
    }
    Ok(())
}

/// Enumerate exact spellings and reject links, special files and unexpected empty directories.
pub(super) fn snapshot_files(root: &Path) -> Result<BTreeSet<String>, String> {
    require_directory(root)?;
    let mut pending = vec![root.to_owned()];
    let mut files = BTreeSet::new();
    while let Some(dir) = pending.pop() {
        let mut empty = true;
        for entry in fs::read_dir(&dir).map_err(|_| IO)? {
            empty = false;
            let path = entry.map_err(|_| IO)?.path();
            let relative = path
                .strip_prefix(root)
                .ok()
                .and_then(Path::to_str)
                .ok_or(UNSAFE)?;
            check_path(relative)?;
            let meta = path.symlink_metadata().map_err(|_| IO)?;
            if meta.is_dir() {
                pending.push(path);
            } else if meta.is_file() && meta.nlink() == 1 {
                files.insert(relative.to_owned());
            } else {
                return Err(UNSAFE.into());
            }
        }
        if empty && dir != root {
            return Err(UNSAFE.into());
        }
    }
    Ok(files)
}

fn verified(root: &Path, expected: &str) -> Result<PathBuf, String> {
    let mut digest = start_digest();
    for path in snapshot_files(root)? {
        let mut file = fs::File::open(root.join(&path)).map_err(|_| IO)?;
        let size = file.metadata().map_err(|_| IO)?.len();
        hash_file(&mut digest, &path, size, &mut file, None)?;
        if file.read(&mut [0]).map_err(|_| IO)? != 0 {
            return Err(MISMATCH.into());
        }
    }
    if finish_digest(digest) != expected {
        return Err(MISMATCH.into());
    }
    Ok(root.to_owned())
}

/// Locate a library inside a verified snapshot. Every reachable path edge must stay
/// in this same commit, even when a later segment would lead back into the tree.
pub fn project_dir(snapshot: &Path, subdir: &str) -> Result<PathBuf, String> {
    projects(snapshot, subdir)?;
    Ok(snapshot.join(subdir))
}

/// Bind each local path edge in a verified Git tree to the same repository and commit.
/// The local repository path is an input to the reader only; it never reaches the lock.
pub fn fetch_catalog(
    local: &Path,
    cache: &Path,
    pin: &Requirement,
    digest: &str,
) -> Result<Vec<Package>, String> {
    let Requirement::Git {
        repository,
        commit,
        subdir,
    } = pin
    else {
        return Err("expected a pinned Git dependency".into());
    };
    if !valid_git(repository, commit, subdir) {
        return Err("invalid Git identity".into());
    }
    let snapshot = fetch(local, commit, digest, cache)?;
    let relative = |path: &Path| -> Result<String, String> {
        path.strip_prefix(&snapshot)
            .ok()
            .and_then(Path::to_str)
            .map(str::to_owned)
            .ok_or_else(|| UNSAFE.into())
    };
    let mut catalog = Vec::new();
    for (dir, (name, edges)) in projects(&snapshot, subdir)? {
        let mut dependencies = BTreeMap::new();
        for (key, path) in edges {
            dependencies.insert(
                key,
                Requirement::Git {
                    repository: repository.clone(),
                    commit: commit.clone(),
                    subdir: relative(&path)?,
                },
            );
        }
        catalog.push(Package {
            name,
            dependencies,
            sha256: digest.to_owned(),
            yanked: false,
            source: Source::Git {
                repository: repository.clone(),
                commit: commit.clone(),
                subdir: relative(&dir)?,
            },
        });
    }
    Ok(catalog)
}

type Projects = BTreeMap<PathBuf, (String, BTreeMap<String, PathBuf>)>;

fn projects(snapshot: &Path, subdir: &str) -> Result<Projects, String> {
    if !valid_subdir(subdir) {
        return Err("invalid Git subdirectory".into());
    }
    require_directory(snapshot)?;
    let selected = if subdir.is_empty() {
        snapshot.to_owned()
    } else {
        descend(snapshot, snapshot, subdir)?
    };
    let mut pending = vec![(selected, None::<String>)];
    let mut projects = Projects::new();
    while let Some((dir, expected)) = pending.pop() {
        if let Some((name, _)) = projects.get(&dir) {
            if expected.as_ref() != Some(name) {
                return Err("Git dependency name mismatch".into());
            }
            continue;
        }
        let manifest = exact_child(&dir, "project.toml")?;
        if !manifest.symlink_metadata().map_err(|_| IO)?.is_file() {
            return Err(UNSAFE.into());
        }
        let (name, dependencies) = local_manifest(&manifest)?;
        if expected.is_some_and(|expected| expected != name) {
            return Err("Git dependency name mismatch".into());
        }
        let mut edges = BTreeMap::new();
        for (key, relative) in dependencies {
            let target = descend(snapshot, &dir, &relative)?;
            pending.push((target.clone(), Some(key.clone())));
            edges.insert(key, target);
        }
        projects.insert(dir, (name, edges));
    }
    Ok(projects)
}

// A case-folding filesystem can open "Codec" even if Git recorded "codec".
// Check the spelling of every component before it becomes part of a portable lock.
fn exact_child(dir: &Path, name: &str) -> Result<PathBuf, String> {
    for child in fs::read_dir(dir).map_err(|_| IO)? {
        let child = child.map_err(|_| IO)?;
        if child.file_name() == name {
            return Ok(child.path());
        }
    }
    Err("missing Git project path or incorrect spelling".into())
}

fn descend(root: &Path, dir: &Path, relative: &str) -> Result<PathBuf, String> {
    let mut current = dir.to_owned();
    for segment in relative.split('/') {
        if segment == ".." {
            if current == root || !current.pop() {
                return Err("Git dependency escapes the locked snapshot".into());
            }
        } else {
            check_path(segment)?;
            current = exact_child(&current, segment)?;
            require_directory(&current)?;
        }
    }
    Ok(current)
}

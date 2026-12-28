//! Resolve only the requested ref, or acquire an exact object without inspecting refs.
use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};

use super::{IO, directory, git, git_command, require_directory, valid_commit};
use crate::package::valid_url;

const REF: &str = "cannot resolve exact Git branch or tag";
const FETCH: &str = "cannot fetch requested Git object over HTTPS";

pub(super) enum Origin<'a> {
    Mirror(&'a Path),
    Https(&'a str),
}

impl<'a> Origin<'a> {
    pub(super) fn new(repository: &'a str, mirror: Option<&'a Path>) -> Result<Self, String> {
        if !valid_url(repository) {
            return Err("expected an HTTPS Git repository".into());
        }
        match mirror {
            Some(path) if path.is_absolute() => Ok(Self::Mirror(path)),
            Some(_) => Err("expected an absolute Git mirror directory".into()),
            None => Ok(Self::Https(repository)),
        }
    }

    pub(super) fn prepare(self, stage: &Path, revision: &str) -> Result<(PathBuf, String), String> {
        let (objects, object) = match self {
            Self::Mirror(path) => from_mirror(stage, path, revision)?,
            Self::Https(url) => from_https(stage, url, revision)?,
        };
        // Only tag names allow peeling. A literal lock ID must itself be a commit.
        let commit = if revision.starts_with("refs/tags/") {
            let peeled = git(
                stage,
                Some(&objects),
                &["rev-parse", "--verify", &format!("{object}^{{commit}}")],
            )?;
            let id = std::str::from_utf8(&peeled).map_err(|_| REF)?.trim_end();
            if !valid_commit(id) {
                return Err(REF.into());
            }
            id.to_owned()
        } else {
            object
        };
        Ok((objects, commit))
    }
}

fn init(stage: &Path, sha256: bool) -> Result<(), String> {
    let format = if sha256 {
        "--object-format=sha256"
    } else {
        "--object-format=sha1"
    };
    git(
        stage,
        None,
        &["init", "--bare", "--template=", "--quiet", format],
    )?;
    Ok(())
}

// Both ls-remote patterns and for-each-ref prefixes can match extra names.
fn exact_ref(output: &[u8], revision: &str) -> Result<String, String> {
    output
        .split(|byte| *byte == b'\n')
        .filter_map(|line| std::str::from_utf8(line).ok()?.split_once('\t'))
        .find(|(id, name)| *name == revision && valid_commit(id))
        .map(|(id, _)| id.to_owned())
        .ok_or_else(|| REF.into())
}

fn from_mirror(stage: &Path, path: &Path, revision: &str) -> Result<(PathBuf, String), String> {
    require_directory(path)?;
    let metadata = path.join(".git");
    let repo = if directory(&metadata)? {
        &metadata
    } else {
        path
    };
    let objects = repo.join("objects");
    require_directory(&objects)?;
    let objects = objects.canonicalize().map_err(|_| IO)?;
    match objects.join("info/alternates").symlink_metadata() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
        _ => return Err("Git mirror must have its own objects".into()),
    }
    if valid_commit(revision) {
        init(stage, revision.len() == 64)?;
        return Ok((objects, revision.to_owned()));
    }

    // Read only the format field, without following includes. Git resolves loose and packed
    // refs in a fresh bare view. The mirror's config, hooks and replacement refs stay inactive.
    require_directory(&repo.join("refs"))?;
    let format = git_command(stage, None)?
        .args(["config", "--no-includes", "--file"])
        .arg(repo.join("config"))
        .args(["--get", "extensions.objectFormat"])
        .output()
        .map_err(|_| IO)?;
    let sha256 = match (format.status.code(), format.stdout.as_slice()) {
        (Some(0), b"sha256\n") => true,
        (Some(0), b"sha1\n") | (Some(1), b"") => false,
        _ => return Err("cannot read Git mirror object format".into()),
    };
    init(stage, sha256)?;
    fs::rename(stage.join("refs"), stage.join("empty-refs")).map_err(|_| IO)?;
    for name in ["refs", "packed-refs"] {
        symlink(repo.join(name), stage.join(name)).map_err(|_| IO)?;
    }
    let refs = git(
        stage,
        Some(&objects),
        &[
            "for-each-ref",
            "--format=%(objectname)%09%(refname)",
            "--",
            revision,
        ],
    )?;
    Ok((objects, exact_ref(&refs, revision)?))
}

fn https(stage: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = git_command(stage, None)?
        .env("GIT_ALLOW_PROTOCOL", "https")
        .args([
            "-c",
            "http.followRedirects=false",
            "-c",
            "credential.helper=",
        ])
        .args(args)
        .output()
        .map_err(|_| FETCH)?;
    if !output.status.success() {
        return Err(FETCH.into());
    }
    Ok(output.stdout)
}

fn from_https(stage: &Path, url: &str, revision: &str) -> Result<(PathBuf, String), String> {
    let object = if valid_commit(revision) {
        revision.to_owned()
    } else {
        let refs = https(
            stage,
            &["ls-remote", "--refs", "--exit-code", "--", url, revision],
        )?;
        exact_ref(&refs, revision)?
    };
    init(stage, object.len() == 64)?;
    // Fetch the advertised ID, not a moving ref. Never populate a checkout or follow submodules.
    https(
        stage,
        &[
            "fetch",
            "--quiet",
            "--depth=1",
            "--no-tags",
            "--no-recurse-submodules",
            "--no-auto-maintenance",
            "--no-write-fetch-head",
            "--",
            url,
            &object,
        ],
    )?;
    Ok((
        stage.join("objects").canonicalize().map_err(|_| IO)?,
        object,
    ))
}

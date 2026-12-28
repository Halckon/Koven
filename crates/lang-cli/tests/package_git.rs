//! Git snapshots come from immutable objects, even when a branch moves or a checkout changes.
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Barrier,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

use lang_cli::package::git_cache::{ensure, fetch, project_dir, select, snapshot_digest};

const ORIGIN: &str = "https://git.example.invalid/tools.git";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        Self::with_format("sha1")
    }

    fn with_format(format: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "koven-package-git-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let fixture = Self(root);
        fs::create_dir(fixture.repo()).unwrap();
        fixture.git(&[
            "init",
            "-q",
            "--template=",
            "--initial-branch=main",
            &format!("--object-format={format}"),
        ]);
        fixture
    }

    fn repo(&self) -> PathBuf {
        self.0.join("upstream")
    }

    fn cache(&self) -> PathBuf {
        self.0.join("cache")
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(self.repo())
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_AUTHOR_NAME", "Test")
            .env("GIT_COMMITTER_NAME", "Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.org")
            .env("GIT_COMMITTER_EMAIL", "test@example.org")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn write(&self, relative: &str, bytes: impl AsRef<[u8]>) {
        let path = self.repo().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn project(&self, dir: &str, name: &str, deps: &str) {
        self.write(&format!("{dir}/project.toml"),format!(
            "schema = 'koven.project'\nversion = 1\n[project]\nname = '{name}'\nsource-roots = ['src']\n[dependencies]\n{deps}\n"
        ));
    }

    fn commit(&self) -> String {
        self.git(&["add", "--all"]);
        self.git(&["commit", "-qm", "fixture"]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn snapshot(&self) -> PathBuf {
        let commit = self.commit();
        let sha = snapshot_digest(&self.repo(), &commit).unwrap();
        fetch(&self.repo(), &commit, &sha, &self.cache()).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn portable_digest_covers_raw_blobs_outside_the_selected_package() {
    let f = Fixture::new();
    f.write("z", []);
    f.write("a/n", b"hello\r\n");
    f.write("a-", [255, 0]);
    fs::set_permissions(f.repo().join("a/n"), fs::Permissions::from_mode(0o755)).unwrap();
    let pinned = f.commit();
    // Independent v1 vector: a-, a/n, z in UTF-8 byte order, with binary, CRLF and an empty file.
    let expected = "71ee5f175cd48657d1ea27e8a4fb948c14591a5b8648d66e46b54f0de713d5e0";
    assert_eq!(snapshot_digest(&f.repo(), &pinned).unwrap(), expected);
    f.write("z", "later");
    let next = f.commit();
    assert_ne!(snapshot_digest(&f.repo(), &next).unwrap(), expected);
    // Replacement refs and a moved main must not redirect a full locked commit.
    f.git(&["replace", &pinned, &next]);
    let root = fetch(&f.repo(), &pinned, expected, &f.cache()).unwrap();
    assert_eq!(fs::read(root.join("z")).unwrap(), b"");
    assert_eq!(fs::read(root.join("a/n")).unwrap(), b"hello\r\n");
    assert_eq!(fs::read(root.join("a-")).unwrap(), [255, 0]);
    assert!(!root.join(".git").exists());
}

#[test]
fn streams_multiple_blocks_without_losing_the_last_byte_or_the_next_blob() {
    let f = Fixture::new();
    let bytes: Vec<_> = (0..=255u8).cycle().take(131_073).collect();
    f.write("a", &bytes);
    f.write("z", b"tail\n");
    let commit = f.commit();
    // Independent v1 vector with a partial final block and an embedded NUL before the delimiter.
    let sha = "a86a1662a64bde1be310dd761e29a5212b8bbeb143503b076abd8adb7d564b68";
    assert_eq!(snapshot_digest(&f.repo(), &commit).unwrap(), sha);
    let root = fetch(&f.repo(), &commit, sha, &f.cache()).unwrap();
    assert_eq!(fs::read(root.join("a")).unwrap(), bytes);
    assert_eq!(fs::read(root.join("z")).unwrap(), b"tail\n");
    fs::write(root.join("a"), &bytes[..bytes.len() - 1]).unwrap();
    assert!(fetch(&f.repo(), &commit, sha, &f.cache()).is_err());
}

#[test]
fn truncated_object_aborts_the_batch_without_publishing_earlier_files() {
    let f = Fixture::new();
    f.write("a", "complete");
    f.write("z", vec![42; 131_073]);
    let commit = f.commit();
    let sha = snapshot_digest(&f.repo(), &commit).unwrap();
    let blob = f.git(&["rev-parse", "HEAD:z"]);
    let object = f
        .repo()
        .join(".git/objects")
        .join(&blob[..2])
        .join(&blob[2..]);
    let mut compressed = fs::read(&object).unwrap();
    compressed.truncate(compressed.len() / 2);
    fs::remove_file(&object).unwrap();
    fs::write(&object, compressed).unwrap();
    assert!(snapshot_digest(&f.repo(), &commit).is_err());
    assert!(fetch(&f.repo(), &commit, &sha, &f.cache()).is_err());
    assert_eq!(fs::read_dir(f.cache()).unwrap().count(), 0);
}

#[test]
fn two_build_roots_and_sibling_projects_share_a_verified_snapshot_offline() {
    let f = Fixture::new();
    f.project("libs/textkit", "textkit", "codec = { path = '../codec' }");
    f.project("libs/codec", "codec", "");
    f.write("README", "outside either package");
    let commit = f.commit();
    let sha = snapshot_digest(&f.repo(), &commit).unwrap();
    let report = fetch(&f.repo(), &commit, &sha, &f.cache()).unwrap();
    fs::rename(f.repo(), f.0.join("offline")).unwrap();
    let audit = fetch(&f.repo(), &commit, &sha, &f.cache()).unwrap();
    assert_eq!(report, audit);
    assert_eq!(
        project_dir(&report, "libs/textkit").unwrap(),
        report.join("libs/textkit")
    );
    assert_eq!(
        project_dir(&audit, "libs/codec").unwrap(),
        audit.join("libs/codec")
    );
    assert_eq!(fs::read_dir(f.cache()).unwrap().count(), 1);

    fs::write(report.join("README"), "changed").unwrap();
    assert!(fetch(&f.repo(), &commit, &sha, &f.cache()).is_err());
    fs::write(report.join("README"), "outside either package").unwrap();
    symlink("README", report.join("alias")).unwrap();
    assert!(fetch(&f.repo(), &commit, &sha, &f.cache()).is_err());
}

#[test]
fn a_failed_fetch_never_exposes_a_partial_tree_or_local_paths() {
    let f = Fixture::new();
    f.write("a", "present");
    f.write("b", "lost");
    let commit = f.commit();
    let sha = snapshot_digest(&f.repo(), &commit).unwrap();
    let blob = f.git(&["rev-parse", "HEAD:b"]);
    for invalid in ["main", &commit[..12], &"0".repeat(40), &blob] {
        assert!(fetch(&f.repo(), invalid, &sha, &f.cache()).is_err());
    }
    assert!(fetch(&f.repo(), &commit, &"0".repeat(64), &f.cache()).is_err());
    assert!(fetch(&f.repo(), &commit, "../x", &f.cache()).is_err());
    fs::remove_file(
        f.repo()
            .join(".git/objects")
            .join(&blob[..2])
            .join(&blob[2..]),
    )
    .unwrap();
    let error = fetch(&f.repo(), &commit, &sha, &f.cache()).unwrap_err();
    assert!(!error.contains(f.0.to_str().unwrap()));
    assert_eq!(fs::read_dir(f.cache()).unwrap().count(), 0);
}

#[test]
fn concurrent_writers_publish_only_one_complete_tree() {
    let f = Fixture::new();
    f.write("x", "complete");
    let commit = f.commit();
    let sha = snapshot_digest(&f.repo(), &commit).unwrap();
    let start = Barrier::new(4);
    thread::scope(|scope| {
        let writers: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    let root = fetch(&f.repo(), &commit, &sha, &f.cache()).unwrap();
                    assert_eq!(fs::read(root.join("x")).unwrap(), b"complete");
                    root
                })
            })
            .collect();
        let roots: Vec<_> = writers.into_iter().map(|w| w.join().unwrap()).collect();
        assert!(roots.iter().all(|root| root == &roots[0]));
    });
    assert_eq!(fs::read_dir(f.cache()).unwrap().count(), 1);
}

#[test]
fn rejects_symlink_and_gitlink_even_outside_the_selected_subdir() {
    let f = Fixture::new();
    f.project("lib", "lib", "");
    symlink("../outside", f.repo().join("outside")).unwrap();
    let link = f.commit();
    assert!(snapshot_digest(&f.repo(), &link).is_err());
    fs::remove_file(f.repo().join("outside")).unwrap();
    f.git(&["add", "--all"]);
    f.git(&[
        "update-index",
        "--add",
        "--cacheinfo",
        "160000",
        &link,
        "submodule",
    ]);
    f.git(&["commit", "-qm", "gitlink"]);
    assert!(snapshot_digest(&f.repo(), &f.git(&["rev-parse", "HEAD"])).is_err());
}

#[test]
fn validates_transitive_paths_and_names_before_reading_outside_the_snapshot() {
    let f = Fixture::new();
    f.project(".", "root", "textkit = { path = 'libs/textkit' }");
    f.project("libs/textkit", "textkit", "codec = { path = '../codec' }");
    f.project("libs/codec", "codec", "");
    let valid = f.snapshot();
    assert_eq!(project_dir(&valid, "").unwrap(), valid);
    for invalid in ["../outside", "libs/../libs", "/root", "libs\\codec"] {
        assert!(project_dir(&valid, invalid).is_err());
    }
    f.project("libs/codec", "other", "");
    assert!(project_dir(&f.snapshot(), "").is_err());
    f.project(
        "libs/codec",
        "codec",
        "outside = { path = '../../../outside' }",
    );
    let bad = f.snapshot();
    fs::create_dir(f.cache().join("outside")).unwrap();
    fs::write(
        f.cache().join("outside/project.toml"),
        fs::read_to_string(valid.join("libs/codec/project.toml"))
            .unwrap()
            .replace("codec", "outside"),
    )
    .unwrap();
    assert!(project_dir(&bad, "").is_err());
    symlink(Path::new("libs/codec"), valid.join("alias")).unwrap();
    assert!(project_dir(&valid, "alias").is_err());
}

#[test]
fn one_git_snapshot_pins_sibling_edges_without_persisting_machine_paths() {
    use lang_cli::package::{Dependencies, Lock, Requirement, Source, git_cache::fetch_catalog};
    let f = Fixture::new();
    f.project("libs/textkit", "textkit", "codec = { path = '../codec' }");
    f.project("libs/codec", "codec", "");
    let commit = f.commit();
    let digest = snapshot_digest(&f.repo(), &commit).unwrap();
    let direct = Requirement::Git {
        repository: "https://example.org/tools.git".into(),
        commit,
        subdir: "libs/textkit".into(),
        reference: None,
    };
    let catalog = fetch_catalog(&f.repo(), &f.cache(), &direct, &digest).unwrap();
    let edges = Dependencies::from([("textkit".to_owned(), direct)]);
    let lock = Lock::update(&f.0, "report", &edges, &catalog, None).unwrap();
    assert_eq!(lock.packages.len(), 2);
    assert_eq!(lock.packages[0].name, "codec");
    assert!(matches!(&lock.packages[0].source,Source::Git {subdir,..} if subdir=="libs/codec"));
    assert!(lock.packages[1].dependencies["codec"].matches(&lock.packages[0].source));
    let content = fs::read_to_string(f.0.join("koven.lock")).unwrap();
    assert_eq!(Lock::parse(&content).unwrap(), lock);
    assert!(!content.contains(f.0.to_str().unwrap()));
}

#[test]
fn project_and_edge_spellings_must_match_the_git_tree_even_on_case_folding_hosts() {
    let f = Fixture::new();
    f.project("libs/codec", "codec", "");
    f.project("libs/textkit", "textkit", "codec = { path = '../Codec' }");
    f.write(
        "other/Project.toml",
        fs::read(f.repo().join("libs/codec/project.toml")).unwrap(),
    );
    let snapshot = f.snapshot();
    for subdir in ["libs/Codec", "Libs/codec", "libs/textkit", "other"] {
        assert!(project_dir(&snapshot, subdir).is_err(), "{subdir}");
    }
}

#[test]
fn only_explicit_selection_follows_refs_and_peels_annotated_tags() {
    let f = Fixture::new();
    f.write("a", "old");
    let old = f.commit();
    let old_digest = snapshot_digest(&f.repo(), &old).unwrap();
    f.git(&["tag", "-a", "main", "-m", "release"]);
    f.git(&["tag", "release/v1"]);
    f.git(&["tag", "blob", "HEAD:a"]);
    let tag_object = f.git(&["rev-parse", "refs/tags/main"]);
    f.git(&["pack-refs", "--all"]);
    f.write("a", "new");
    let new = f.commit();
    f.git(&["replace", &old, &new]);
    f.write("a", "checkout");

    let resolve = |revision: &str| select(ORIGIN, revision, Some(&f.repo()), &f.cache());
    let pinned = resolve(&old).unwrap();
    assert_eq!(pinned.0, old);
    assert_eq!(pinned.1, old_digest);
    assert_eq!(fs::read(pinned.2.join("a")).unwrap(), b"old");
    assert_eq!(resolve("refs/tags/main").unwrap(), pinned);
    assert_eq!(resolve("refs/tags/release/v1").unwrap(), pinned);
    assert!(resolve(&tag_object).is_err(), "a tag id is not a commit id");
    let branch = resolve("refs/heads/main").unwrap();
    assert_eq!(branch.0, new);
    assert_eq!(fs::read(branch.2.join("a")).unwrap(), b"new");
    assert!(resolve("refs/heads/Main").is_err());
    assert!(resolve("refs/tags/release").is_err());
    assert!(resolve("refs/tags/blob").is_err());
    assert!(resolve("refs/tags/missing").is_err());
    assert_eq!(fs::read_dir(f.cache()).unwrap().count(), 2);
}

#[test]
fn offline_misses_do_not_write_and_locked_misses_fetch_only_the_pin() {
    let f = Fixture::new();
    f.write("a", "old");
    let commit = f.commit();
    let digest = snapshot_digest(&f.repo(), &commit).unwrap();
    f.write("a", "moved branch");
    f.commit();
    let load = |offline| {
        ensure(
            ORIGIN,
            &commit,
            &digest,
            Some(&f.repo()),
            &f.cache(),
            offline,
        )
    };
    assert!(load(true).is_err());
    assert!(!f.cache().exists());
    assert!(
        ensure(
            ORIGIN,
            &commit,
            &"0".repeat(64),
            Some(&f.repo()),
            &f.cache(),
            false
        )
        .is_err()
    );
    assert_eq!(fs::read_dir(f.cache()).unwrap().count(), 0);
    let root = load(false).unwrap();
    assert_eq!(fs::read(root.join("a")).unwrap(), b"old");
    fs::rename(f.repo(), f.0.join("offline")).unwrap();
    assert_eq!(load(false).unwrap(), root);
    assert_eq!(
        ensure(ORIGIN, &commit, &digest, None, &f.cache(), true).unwrap(),
        root
    );
    fs::rename(f.0.join("offline"), f.repo()).unwrap();
    fs::write(root.join("a"), "tampered").unwrap();
    assert!(load(true).is_err());
    assert!(load(false).is_err());
    assert!(select(ORIGIN, &commit, Some(&f.repo()), &f.cache()).is_err());
    assert_eq!(fs::read(root.join("a")).unwrap(), b"tampered");
}

#[test]
fn invalid_selectors_addresses_and_mirror_paths_fail_before_cache_creation() {
    let f = Fixture::new();
    f.write("a", "source");
    let commit = f.commit();
    for invalid in [
        "main",
        "HEAD",
        &commit[..12],
        "refs/remotes/origin/main",
        "refs/heads/",
        "refs/heads//main",
        "refs/heads/main^",
        "refs/heads/main~1",
        "refs/heads/main:dst",
        "refs/heads/main@{0}",
        "refs/tags/.bad",
        "refs/tags/x.lock/y",
        "refs/tags/..",
        "refs/tags/v*",
        "refs/tags/a b",
        "refs/tags/bad.",
        "refs/heads/a\nb",
    ] {
        assert!(
            select(ORIGIN, invalid, Some(&f.repo()), &f.cache()).is_err(),
            "{invalid}"
        );
    }
    for invalid in [
        "http://example.org/repo",
        "file:///tmp/dir",
        "https://user@example.org/repo",
        "https://example.org/repo?key=value",
        "git@example.org:repo",
    ] {
        assert!(select(invalid, &commit, Some(&f.repo()), &f.cache()).is_err());
    }
    assert!(select(ORIGIN, &commit, Some(Path::new(".")), &f.cache()).is_err());
    assert!(!f.cache().exists());
}

#[test]
fn bare_mirror_resolves_packed_branches_without_loading_repository_configuration() {
    let f = Fixture::new();
    f.write("a", "source");
    let commit = f.commit();
    f.git(&["pack-refs", "--all"]);
    let bare = f.0.join("bare");
    fs::rename(f.repo().join(".git"), &bare).unwrap();
    fs::write(bare.join("forbidden"), "invalid config\n").unwrap();
    fs::write(bare.join("config"), "[include]\npath = forbidden\n").unwrap();
    let selected = select(ORIGIN, "refs/heads/main", Some(&bare), &f.cache()).unwrap();
    assert_eq!(selected.0, commit);
    assert_eq!(fs::read(selected.2.join("a")).unwrap(), b"source");
}

#[test]
fn sha256_mirrors_resolve_tags_and_pin_full_object_ids() {
    let f = Fixture::with_format("sha256");
    f.write("a", "source");
    let commit = f.commit();
    assert_eq!(commit.len(), 64);
    f.git(&["tag", "-am", "release", "v1"]);
    let resolve = |revision: &str| select(ORIGIN, revision, Some(&f.repo()), &f.cache());
    let selected = resolve("refs/tags/v1").unwrap();
    assert_eq!(selected.0, commit);
    assert_eq!(resolve(&commit).unwrap(), selected);
    assert_eq!(resolve("refs/heads/main").unwrap(), selected);
}

#[test]
fn mirror_aliases_and_alternate_object_databases_cannot_redirect_the_source() {
    let f = Fixture::new();
    f.write("a", "source");
    let commit = f.commit();
    let alias = f.0.join("alias");
    symlink(f.repo(), &alias).unwrap();
    assert!(select(ORIGIN, &commit, Some(&alias), &f.cache()).is_err());
    fs::write(f.repo().join(".git/objects/info/alternates"), "../other\n").unwrap();
    assert!(select(ORIGIN, &commit, Some(&f.repo()), &f.cache()).is_err());
    assert_eq!(fs::read_dir(f.cache()).unwrap().count(), 0);
}

#[test]
fn https_selection_fetches_only_the_exact_object_and_hits_never_spawn_git() {
    // Keep the transport shim confined to one process. Use real git-upload-pack locally.
    if std::env::var_os("KOVEN_TEST_GIT_TRANSPORT").is_some() {
        let (id, sha, tree) = select(ORIGIN, "refs/tags/v1", None, Path::new("selected")).unwrap();
        assert_eq!(fs::read(tree.join("a")).unwrap(), b"old");
        let cache = Path::new("cold");
        let read = |offline| ensure(ORIGIN, &id, &sha, None, cache, offline);
        let calls = || fs::read_to_string("calls").unwrap();
        let first = calls();
        assert!(read(true).is_err());
        let missing = std::env::current_dir().unwrap().join("missing");
        assert!(ensure(ORIGIN, &id, &sha, Some(&missing), cache, false).is_err());
        assert_eq!(calls(), first);
        let root = read(false).unwrap();
        assert_eq!(fs::read(root.join("a")).unwrap(), b"old");
        let before_hits = calls();
        assert_eq!(read(false).unwrap(), root);
        assert_eq!(read(true).unwrap(), root);
        assert_eq!(calls(), before_hits);
        return;
    }

    let f = Fixture::new();
    f.write("a", "old");
    let commit = f.commit();
    f.git(&["tag", "-a", "v1", "-m", "release"]);
    let tag = f.git(&["rev-parse", "refs/tags/v1"]);
    f.write("a", "new");
    f.commit();
    let shim = f.0.join("git");
    fs::write(
        &shim,
        r#"#!/bin/sh
set -eu
fixture=${0%/*}
PATH=${PATH#*:}
printf '%s\n' "$*" >> "$fixture/calls"
[ "$GIT_ALLOW_PROTOCOL" = https ] || exec git "$@"
[ "$GIT_CONFIG_NOSYSTEM" = 1 ] && [ "$GIT_CONFIG_GLOBAL" = /dev/null ] || exit 1
[ "$GIT_TERMINAL_PROMPT" = 0 ] && [ "$GIT_NO_REPLACE_OBJECTS" = 1 ] || exit 1
[ -z "${GIT_ASKPASS-}" ] && [ -z "${GIT_SSL_NO_VERIFY-}" ] || exit 1
printf '%s\n' "$*" >> "$fixture/requests"
export GIT_ALLOW_PROTOCOL=file
exec git -c "url.file://$fixture/upstream.insteadOf=https://git.example.invalid/tools.git" "$@"
"#,
    )
    .unwrap();
    fs::set_permissions(&shim, fs::Permissions::from_mode(0o700)).unwrap();
    let system = std::env::var_os("PATH").unwrap();
    let path =
        std::env::join_paths(std::iter::once(f.0.clone()).chain(std::env::split_paths(&system)))
            .unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", thread::current().name().unwrap()])
        .current_dir(&f.0)
        .env("KOVEN_TEST_GIT_TRANSPORT", "1")
        .env("GIT_ASKPASS", "unused")
        .env("GIT_SSL_NO_VERIFY", "1")
        .env("PATH", path)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let requests = fs::read_to_string(f.0.join("requests")).unwrap();
    let calls: Vec<_> = requests.lines().collect();
    assert_eq!(calls.len(), 3);
    assert!(calls[0].ends_with(&format!(
        "ls-remote --refs --exit-code -- {ORIGIN} refs/tags/v1"
    )));
    for line in &calls {
        assert!(line.contains("http.followRedirects=false"));
        assert!(line.contains("credential.helper="));
    }
    for (line, id) in calls[1..].iter().zip([tag, commit]) {
        assert!(line.contains("fetch --quiet --depth=1 --no-tags --no-recurse-submodules"));
        assert!(line.ends_with(&format!("-- {ORIGIN} {id}")));
    }
}

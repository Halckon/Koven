//! P04 uses local repositories only. Git's working tree is never the source of snapshot bytes.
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

use lang_cli::package::git_cache::{fetch, project_dir, snapshot_digest};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "koven-package-git-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let fixture = Self(root);
        fs::create_dir(fixture.repo()).unwrap();
        fixture.git(&["init", "-q", "--template=", "--initial-branch=main"]);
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

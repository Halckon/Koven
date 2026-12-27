//! Registry acceptance uses a fixed index, real tar bytes and the P03 resolver.
use std::{
    fmt::Write,
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use lang_cli::package::{
    Dependencies, Package, Requirement,
    registry::{Index, catalog, fetch},
    resolve::resolve,
};
use sha2::{Digest, Sha256};
use tar::{Builder, EntryType, Header};

const REGISTRY: &str = "https://packages.example.org";
const OTHER: &str = "https://private.example.org";
const DOWNLOAD: &str = "https://cdn.example.org/codec.tar";
const MANIFEST: &str = "schema = 'koven.project'
version = 1
[project]
name = 'codec'
version = '1.2.0'
language-version = '1'
source-roots = ['src']
";
const SOURCE: &str = "package codec\n";
// Independent SHA-256 vector for the two UStar members below, including both end blocks.
const SHA: &str = "f96644fcf7fe25f6e482c78b937e514561f32b37f944be5d273a6d8dd045c621";
const INDEX: &str = "schema = 'koven.registry'
version = 1
registry = 'https://packages.example.org'
[[release]]
name = 'codec'
version = '1.2.0'
language-version = '1'
sha256 = 'f96644fcf7fe25f6e482c78b937e514561f32b37f944be5d273a6d8dd045c621'
download = 'https://cdn.example.org/codec.tar'
yanked = false
dependencies = {}
";

fn archive(files: &[(&str, EntryType, &str)]) -> Vec<u8> {
    let mut builder = Builder::new(Vec::new());
    for &(name, kind, data) in files {
        let mut header = Header::new_ustar();
        // Preserve deliberately invalid path segments that set_path would reject or normalize.
        header.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
        header.set_entry_type(kind);
        header.set_size(data.len() as u64);
        header.set_cksum();
        builder.append(&header, data.as_bytes()).unwrap();
    }
    builder.into_inner().unwrap()
}

fn tar(manifest: &str) -> Vec<u8> {
    archive(&[
        ("project.toml", EntryType::Regular, manifest),
        ("src/lib.ko", EntryType::Regular, SOURCE),
    ])
}

fn rehash(index: &str, bytes: &[u8]) -> String {
    let mut hex = String::new();
    for byte in Sha256::digest(bytes) {
        write!(hex, "{byte:02x}").unwrap();
    }
    index.replace(SHA, &hex)
}

fn verify(index: &str, bytes: &[u8]) -> Result<Package, String> {
    Index::parse(REGISTRY, index)?.verify("codec", &"1.2.0".parse().unwrap(), DOWNLOAD, bytes)
}

#[test]
fn verified_edges_select_only_the_declared_registry_and_respect_yanking() {
    let bytes = tar(MANIFEST);
    let codec = verify(INDEX, &bytes).unwrap();
    let private = Index::parse(OTHER, &INDEX.replace(REGISTRY, OTHER))
        .unwrap()
        .verify("codec", &"1.2.0".parse().unwrap(), DOWNLOAD, &bytes)
        .unwrap();
    let edge = format!("codec = {{ registry = '{REGISTRY}', version = '^1' }}");
    let lib_manifest = format!(
        "{}[dependencies]\n{edge}\n",
        MANIFEST.replace("codec", "lib")
    );
    let lib_tar = archive(&[
        ("project.toml", EntryType::Regular, &lib_manifest),
        ("src/lib.ko", EntryType::Regular, "package lib\n"),
    ]);
    let lib_index = INDEX
        .replace("codec", "lib")
        .replace("{}", &format!("{{ {edge} }}"));
    let lib = Index::parse(REGISTRY, &rehash(&lib_index, &lib_tar))
        .unwrap()
        .verify(
            "lib",
            &"1.2.0".parse().unwrap(),
            "https://cdn.example.org/lib.tar",
            &lib_tar,
        )
        .unwrap();
    let direct = Dependencies::from([(
        "lib".to_owned(),
        Requirement::Registry {
            registry: REGISTRY.into(),
            version: "1".parse().unwrap(),
        },
    )]);
    let mut catalog = [lib, private, codec];
    let locked = resolve("report", &direct, &catalog, None, None).unwrap();
    assert_eq!(locked.packages, [catalog[2].clone(), catalog[0].clone()]);
    catalog[2] = verify(&INDEX.replace("false", "true"), &bytes).unwrap();
    assert!(resolve("report", &direct, &catalog, None, None).is_err());
    assert_eq!(
        resolve("report", &direct, &catalog, Some(&locked), None).unwrap(),
        locked
    );
}

#[test]
fn index_is_scoped_strict_and_cannot_redefine_a_release() {
    assert!(Index::parse(OTHER, INDEX).is_err());
    let release = &INDEX[INDEX.find("[[release]]").unwrap()..];
    for invalid in [
        INDEX.replace("koven.registry", "koven.other"),
        INDEX.replace("version = 1", "version = 2"),
        INDEX.replace("1.2.0", "^1"),
        INDEX.replace("language-version = '1'", "language-version = '2'"),
        INDEX.replace(DOWNLOAD, "http://example.org"),
        INDEX.replace(SHA, &SHA.to_uppercase()),
        INDEX.replace("false", "'false'"),
        INDEX.replace("{}", "{ x = { path = '../x' } }"),
        INDEX.replace("{}", "{ x = { registry = 'https://x', version = '?' } }"),
        INDEX.replace("{}", "{ x = { registry = 'http://x', version = '*' } }"),
        INDEX.replace("dependencies = {}", ""),
        format!("{INDEX}extra = 1\n"),
        format!("{INDEX}{release}"),
        format!("{INDEX}{}", release.replace(SHA, &"a".repeat(64))),
    ] {
        assert!(Index::parse(REGISTRY, &invalid).is_err(), "{invalid}");
    }

    let old = Index::parse(REGISTRY, INDEX).unwrap();
    let other = Index::parse(OTHER, &INDEX.replace(REGISTRY, OTHER)).unwrap();
    assert!(old.check_update(&other).is_err());
    let added = release.replace("1.2.0", "1.3.0");
    let newer = Index::parse(
        REGISTRY,
        &format!("{}{added}", INDEX.replace("false", "true")),
    )
    .unwrap();
    old.check_update(&newer).unwrap();
    assert!(newer.check_update(&old).is_err());
    for changed in [
        INDEX.replace(SHA, &"a".repeat(64)),
        INDEX.replace(DOWNLOAD, OTHER),
        INDEX.replace("{}", "{ x = { registry = 'https://x', version = '*' } }"),
    ] {
        assert!(
            old.check_update(&Index::parse(REGISTRY, &changed).unwrap())
                .is_err()
        );
    }
}

#[test]
fn artifact_must_match_location_exact_identity_and_all_raw_bytes() {
    let index = Index::parse(REGISTRY, INDEX).unwrap();
    let mut bytes = tar(MANIFEST);
    let version = "1.2.0".parse().unwrap();
    assert!(index.verify("codec", &version, OTHER, &bytes).is_err());
    assert!(index.verify("lib", &version, DOWNLOAD, &bytes).is_err());
    assert!(
        index
            .verify("codec", &"1.3.0".parse().unwrap(), DOWNLOAD, &bytes)
            .is_err()
    );
    bytes[1536] ^= 1;
    assert!(verify(INDEX, &bytes).unwrap_err().contains("SHA-256"));
}

#[test]
fn a_matching_digest_never_authorizes_hidden_dependencies_or_invalid_project_metadata() {
    for changed in [
        MANIFEST.replace("codec", "other"),
        MANIFEST.replace("1.2.0", "1.2.1"),
        MANIFEST.replace("language-version = '1'", ""),
        MANIFEST.replace("language-version = '1'", "language-version = '2'"),
        MANIFEST.replace("src", "../src"),
        MANIFEST.replace("src", "missing"),
        format!("{MANIFEST}extra = 1"),
        format!("{MANIFEST}[workspace]\nmembers = []"),
        format!("{MANIFEST}[dependencies]\nx = {{ path = '../x' }}"),
        format!("{MANIFEST}[dependencies]\nx = {{ registry = '{REGISTRY}', version = '1' }}"),
    ] {
        let bytes = tar(&changed);
        assert!(verify(&rehash(INDEX, &bytes), &bytes).is_err(), "{changed}");
    }
    let index = INDEX.replace("{}", "{ x = { registry = 'https://x', version = '1' } }");
    let bytes = tar(MANIFEST);
    assert!(verify(&index, &bytes).is_err());
    for edge in [
        "",
        "registry = 'https://x', version = '2'",
        "registry = 'https://y', version = '1'",
        "registry = 'https://x', version = '1', path = 'x'",
    ] {
        let bytes = tar(&format!("{MANIFEST}[dependencies]\nx = {{ {edge} }}"));
        assert!(verify(&rehash(&index, &bytes), &bytes).is_err(), "{edge}");
    }
}

#[test]
fn a_valid_manifest_cannot_hide_unsafe_members_or_a_second_archive() {
    for (path, kind) in [
        ("../lib.ko", EntryType::Regular),
        ("src/../lib.ko", EntryType::Regular),
        ("/tmp/lib.ko", EntryType::Regular),
        ("src\\lib.ko", EntryType::Regular),
        ("src/.git/config", EntryType::Regular),
        ("src/./lib.ko", EntryType::Regular),
        ("src/lib.ko", EntryType::Regular),
        ("project.toml", EntryType::Regular),
        ("src", EntryType::Regular),
        ("src/hard", EntryType::Link),
        ("src/sym", EntryType::Symlink),
        ("src/pipe", EntryType::Fifo),
        ("src/pax", EntryType::XHeader),
    ] {
        let bytes = archive(&[
            ("project.toml", EntryType::Regular, MANIFEST),
            ("src/lib.ko", EntryType::Regular, SOURCE),
            (path, kind, ""),
        ]);
        assert!(verify(&rehash(INDEX, &bytes), &bytes).is_err(), "{path}");
    }
    let bytes = tar(MANIFEST);
    let missing_manifest = archive(&[("src/lib.ko", EntryType::Regular, SOURCE)]);
    for malformed in [
        &missing_manifest[..],
        &bytes[..1537],
        &bytes[..2560],
        &[bytes.clone(), bytes.clone()].concat(),
    ] {
        assert!(verify(&rehash(INDEX, malformed), malformed).is_err());
    }
}

#[test]
fn every_production_root_exists_and_all_logical_roots_are_disjoint() {
    for invalid in [
        MANIFEST.replace("['src']", "['src', 'missing']"),
        format!("{MANIFEST}test-roots = ['SRC']"),
        format!("{MANIFEST}test-roots = ['src/nested']"),
    ] {
        let bytes = tar(&invalid);
        assert!(verify(&rehash(INDEX, &bytes), &bytes).is_err(), "{invalid}");
    }
    let nested = MANIFEST.replace("['src']", "['src', 'src/extra']");
    let bytes = archive(&[
        ("project.toml", EntryType::Regular, &nested),
        ("src/extra/lib.ko", EntryType::Regular, SOURCE),
    ]);
    assert!(verify(&rehash(INDEX, &bytes), &bytes).is_err());
    let bytes = tar(&format!("{MANIFEST}test-roots = ['tests']"));
    verify(&rehash(INDEX, &bytes), &bytes).unwrap();
}

const PRIVATE: &str = "https://private.example.org/team";
const TARBALL: &str = "https://private.example.org/team/dist/codec-1.2.0.tar";

fn private_index() -> String {
    INDEX.replace(REGISTRY, PRIVATE).replace(DOWNLOAD, TARBALL)
}

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "koven-private-registry-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let f = Self(root);
        fs::create_dir(&f.0).unwrap();
        fs::create_dir(f.mirror()).unwrap();
        f.index(&private_index());
        f
    }

    fn mirror(&self) -> PathBuf {
        self.0.join("mirror")
    }

    fn cache(&self) -> PathBuf {
        self.0.join("cache")
    }

    fn index(&self, text: &str) {
        fs::write(self.mirror().join("index.toml"), text).unwrap();
    }

    fn artifact(&self) -> PathBuf {
        self.mirror().join(format!("{SHA}.tar"))
    }

    fn catalog(&self) -> Result<Vec<Package>, String> {
        catalog(PRIVATE, Some(&self.mirror()), &self.cache(), None)
    }

    fn fetch(&self, pin: &Package) -> Result<PathBuf, String> {
        fetch(pin, Some(&self.mirror()), &self.cache(), false, None)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn private_catalog_selects_before_download_and_warm_reads_need_no_mirror() {
    let f = Fixture::new();
    let index = private_index();
    let newer = index[index.find("[[release]]").unwrap()..]
        .replace("1.2.0", "2.0.0")
        .replace(SHA, &"a".repeat(64));
    f.index(&format!("{index}{newer}"));
    let packages = f.catalog().unwrap();
    assert_eq!(packages.len(), 2);
    let deps = Dependencies::from([(
        "codec".to_owned(),
        Requirement::Registry {
            registry: PRIVATE.into(),
            version: "^1".parse().unwrap(),
        },
    )]);
    let lock = resolve("report", &deps, &packages, None, None).unwrap();
    let pin = &lock.packages[0];
    assert_eq!(pin.sha256, SHA);
    let empty = f.0.join("empty");
    assert!(fetch(pin, Some(&f.mirror()), &empty, true, Some(&lock)).is_err());
    assert!(!empty.exists());
    fs::remove_file(f.mirror().join("index.toml")).unwrap();
    fs::write(f.artifact(), tar(MANIFEST)).unwrap();
    let tree = f.fetch(pin).unwrap();
    assert_eq!(
        fs::read_to_string(tree.join("project.toml")).unwrap(),
        MANIFEST
    );
    assert_eq!(fs::read_to_string(tree.join("src/lib.ko")).unwrap(), SOURCE);
    fs::rename(f.mirror(), f.0.join("gone")).unwrap();
    assert_eq!(f.fetch(pin).unwrap(), tree);
    assert_eq!(
        fetch(pin, None, &f.cache(), true, Some(&lock)).unwrap(),
        tree
    );
}

#[test]
fn private_catalog_rejects_ambiguous_locations_and_cross_source_edges() {
    let f = Fixture::new();
    for url in [
        DOWNLOAD,
        "https://private.example.org/team2/a.tar",
        "https://private.example.org/team/../a.tar",
        "https://private.example.org/team/%2E%2E/a.tar",
        "https://private.example.org/team//a.tar",
        "https://private.example.org/team/a%2Fb.tar",
    ] {
        f.index(&private_index().replace(TARBALL, url));
        assert!(f.catalog().is_err(), "{url}");
    }
    for base in [
        "http://private.example.org/team",
        "https://private.example.org/team/",
        "https://private.example.org/a/../team",
        "https://private.example.org/%61",
        "https://user:password@private.example.org/team",
    ] {
        f.index(&private_index().replace(PRIVATE, base));
        let error = catalog(base, Some(&f.mirror()), &f.cache(), None).unwrap_err();
        assert!(!error.contains("password"));
    }
    f.index(&private_index().replace(
        "{}",
        "{ x = { registry = 'https://other.org', version = '1' } }",
    ));
    assert!(f.catalog().is_err());
    f.index(&private_index());
    assert!(catalog(PRIVATE, Some(Path::new("mirror")), &f.cache(), None).is_err());
    assert!(catalog(OTHER, Some(&f.mirror()), &f.cache(), None).is_err());
    assert_eq!(f.catalog().unwrap().len(), 1);
}

#[test]
fn private_refresh_preserves_release_identity_and_allows_yanked_pins() {
    let f = Fixture::new();
    let pin = f.catalog().unwrap().remove(0);
    for changed in [
        private_index().replace(SHA, &"b".repeat(64)),
        private_index().replace("1.2.0", "1.3.0"),
        private_index().replace("dist/", "replaced/"),
    ] {
        f.index(&changed);
        assert!(f.catalog().is_err());
    }
    f.index(&private_index().replace("false", "true"));
    assert!(f.catalog().unwrap()[0].yanked);
    fs::write(f.artifact(), tar(MANIFEST)).unwrap();
    let tree = f.fetch(&pin).unwrap();
    let mut changed = pin.clone();
    changed.dependencies.insert(
        "fake".into(),
        Requirement::Registry {
            registry: PRIVATE.into(),
            version: "*".parse().unwrap(),
        },
    );
    assert!(f.fetch(&changed).is_err());
    assert_eq!(fetch(&pin, None, &f.cache(), true, None).unwrap(), tree);
}

#[test]
fn private_cache_checks_original_archive_and_the_exact_extracted_tree() {
    let f = Fixture::new();
    let pin = f.catalog().unwrap().remove(0);
    fs::write(f.artifact(), b"bad bytes").unwrap();
    assert!(f.fetch(&pin).unwrap_err().contains("SHA-256"));
    fs::write(f.artifact(), tar(MANIFEST)).unwrap();
    let tree = f.fetch(&pin).unwrap();
    let file = tree.join("src/lib.ko");
    fs::write(&file, "changed").unwrap();
    assert!(f.fetch(&pin).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "changed");
    fs::write(&file, SOURCE).unwrap();
    let extra = tree.join("extra");
    fs::create_dir(&extra).unwrap();
    assert!(f.fetch(&pin).is_err());
    fs::remove_dir(&extra).unwrap();
    fs::write(&extra, "").unwrap();
    assert!(f.fetch(&pin).is_err());
    fs::remove_file(&extra).unwrap();
    let alias = f.0.join("alias");
    fs::hard_link(&file, &alias).unwrap();
    assert!(f.fetch(&pin).is_err());
    fs::remove_file(&file).unwrap();
    symlink(&alias, &file).unwrap();
    assert!(f.fetch(&pin).is_err());
    fs::remove_file(&file).unwrap();
    fs::rename(&alias, &file).unwrap();
    assert_eq!(f.fetch(&pin).unwrap(), tree);
    fs::write(tree.parent().unwrap().join("source.tar"), b"changed").unwrap();
    assert!(f.fetch(&pin).is_err());
    assert!(fetch(&pin, None, &f.cache(), true, None).is_err());
}

fn private_pin() -> Package {
    Index::parse(PRIVATE, &private_index())
        .unwrap()
        .verify("codec", &"1.2.0".parse().unwrap(), TARBALL, &tar(MANIFEST))
        .unwrap()
}

#[test]
fn cold_fetch_rejects_replaced_releases_without_poisoning_the_cache() {
    let f = Fixture::new();
    let pin = private_pin();
    f.index(&private_index().replace(SHA, &"c".repeat(64)));
    assert!(f.fetch(&pin).is_err());
    f.index(&private_index());
    fs::write(f.artifact(), tar(MANIFEST)).unwrap();
    f.fetch(&pin).unwrap();
    let other = Index::parse(OTHER, &INDEX.replace(REGISTRY, OTHER))
        .unwrap()
        .verify("codec", &"1.2.0".parse().unwrap(), DOWNLOAD, &tar(MANIFEST))
        .unwrap();
    assert!(fetch(&other, None, &f.cache(), true, None).is_err());
}

#[test]
fn a_cold_catalog_must_respect_releases_already_known_to_the_lock() {
    let f = Fixture::new();
    let deps = Dependencies::from([(
        "codec".to_owned(),
        Requirement::Registry {
            registry: PRIVATE.into(),
            version: "1".parse().unwrap(),
        },
    )]);
    let lock = resolve("report", &deps, &[private_pin()], None, None).unwrap();
    let refresh = || catalog(PRIVATE, Some(&f.mirror()), &f.cache(), Some(&lock));
    for altered in [
        private_index().replace(SHA, &"d".repeat(64)),
        private_index().replace("1.2.0", "1.3.0"),
        private_index().replace(
            "{}",
            &format!("{{ x = {{ registry = '{PRIVATE}', version = '*' }} }}"),
        ),
    ] {
        f.index(&altered);
        assert!(refresh().is_err());
        assert!(!f.cache().exists());
    }
    f.index(&private_index().replace("false", "true"));
    assert!(refresh().unwrap()[0].yanked);
}

#[test]
fn concurrent_cold_fetches_publish_one_complete_archive_and_tree() {
    let f = Fixture::new();
    let pin = private_pin();
    fs::write(f.artifact(), tar(MANIFEST)).unwrap();
    let start = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        let writers: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    let tree = f.fetch(&pin).unwrap();
                    assert_eq!(
                        fs::read(tree.join("src/lib.ko")).unwrap(),
                        SOURCE.as_bytes()
                    );
                    tree
                })
            })
            .collect();
        let tree = writers
            .into_iter()
            .map(|w| w.join().unwrap())
            .collect::<Vec<_>>();
        assert!(tree.iter().all(|t| t == &tree[0]));
        let origin = tree[0].parent().unwrap().parent().unwrap();
        assert_eq!(fs::read_dir(origin).unwrap().count(), 2);
    });
    fetch(&pin, None, &f.cache(), true, None).unwrap();
}

#[test]
fn private_https_checks_request_boundaries_and_refuses_redirects_or_denials() {
    use std::{os::unix::fs::PermissionsExt, process::Command};
    // Isolate PATH in a child test so neither this suite nor a parallel Git test can use the stub.
    if std::env::var_os("KOVEN_TEST_PRIVATE_TRANSPORT").is_some() {
        let cache = Path::new("cache");
        let pin = catalog(PRIVATE, None, cache, None).unwrap().remove(0);
        let tree = fetch(&pin, None, cache, false, None).unwrap();
        assert_eq!(fetch(&pin, None, cache, false, None).unwrap(), tree);
        fs::write("status", "302").unwrap();
        assert!(catalog(PRIVATE, None, cache, None).is_err());
        fs::write("status", "200").unwrap();
        fs::write("denied", "").unwrap();
        let error = catalog(PRIVATE, None, cache, None).unwrap_err();
        assert!(!error.contains("test-secret"));
        return;
    }

    let f = Fixture::new();
    fs::write(f.artifact(), tar(MANIFEST)).unwrap();
    fs::write(f.0.join("status"), "200").unwrap();
    let stub = f.0.join("curl");
    fs::write(
        &stub,
        r#"#!/bin/sh
printf '%s\n' "$*" >> requests
for url do :; done
case "$url" in
    */index.toml) /bin/cat mirror/index.toml ;;
    */codec-1.2.0.tar) /bin/cat mirror/*.tar ;;
    *) exit 1 ;;
esac
/bin/cat status
if [ -f denied ]; then echo test-secret >&2; exit 22; fi
"#,
    )
    .unwrap();
    fs::set_permissions(&stub, fs::Permissions::from_mode(0o700)).unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", std::thread::current().name().unwrap()])
        .current_dir(&f.0)
        .env("KOVEN_TEST_PRIVATE_TRANSPORT", "1")
        .env("PATH", &f.0)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let requests = fs::read_to_string(f.0.join("requests")).unwrap();
    let index = format!("{PRIVATE}/index.toml");
    let urls = requests
        .lines()
        .map(|line| {
            assert!(line.starts_with("--disable "));
            for option in [
                "--globoff",
                "--proto =https",
                "--max-redirs 0",
                "--max-time",
                "--max-filesize",
            ] {
                assert!(line.contains(option), "{line}");
            }
            line.split_whitespace().last().unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(urls, [index.as_str(), TARBALL, &index, &index]);
}

#[test]
fn mirror_files_must_be_bounded_regular_files_without_aliases() {
    let f = Fixture::new();
    let index = f.mirror().join("index.toml");
    let target = f.0.join("index.toml");
    fs::rename(&index, &target).unwrap();
    symlink(&target, &index).unwrap();
    assert!(f.catalog().is_err());
    fs::remove_file(&index).unwrap();
    fs::File::create(&index)
        .unwrap()
        .set_len(8 * 1024 * 1024 + 1)
        .unwrap();
    assert!(f.catalog().is_err());
    assert!(!f.cache().exists());
    f.index(&private_index());
    let pin = private_pin();
    fs::File::create(f.artifact())
        .unwrap()
        .set_len(64 * 1024 * 1024 + 1)
        .unwrap();
    assert!(f.fetch(&pin).is_err());
    fs::write(f.artifact(), tar(MANIFEST)).unwrap();
    let tree = f.fetch(&pin).unwrap();
    let cache = tree.parent().unwrap().parent().unwrap();
    fs::remove_file(cache.join("index.toml")).unwrap();
    assert!(f.fetch(&pin).is_err());
    assert!(!cache.join("index.toml").exists());
}

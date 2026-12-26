//! Offline registry acceptance uses a fixed index, real tar bytes and the P03 resolver.
use std::fmt::Write;

use lang_cli::package::{Dependencies, Package, Requirement, registry::Index, resolve::resolve};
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

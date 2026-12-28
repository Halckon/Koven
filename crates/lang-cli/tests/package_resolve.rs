//! The package catalog is a fixed input. No test reads a repository, lock or cache.
use lang_cli::package::{Dependencies, Lock, Package, Requirement, Source, resolve::resolve};

const REGISTRY: &str = "https://packages.example.org";
const OTHER: &str = "https://other.example.org";
const REPOSITORY: &str = "https://tools.example.org/libs.git";

fn requires(name: &str, registry: &str, version: &str) -> (String, Requirement) {
    (
        name.into(),
        Requirement::Registry {
            registry: registry.into(),
            version: version.parse().unwrap(),
        },
    )
}

fn deps(entries: &[(&str, &str)]) -> Dependencies {
    entries
        .iter()
        .map(|&(name, version)| requires(name, REGISTRY, version))
        .collect()
}

fn release(name: &str, version: &str, dependencies: Dependencies) -> Package {
    Package {
        name: name.into(),
        source: Source::Registry {
            registry: REGISTRY.into(),
            version: version.parse().unwrap(),
        },
        dependencies,
        sha256: "a".repeat(64),
        yanked: false,
    }
}

fn git(name: &str, rev: &str) -> ((String, Requirement), Package) {
    let commit = rev.repeat(40);
    let subdir = format!("libs/{name}");
    let edge = Requirement::Git {
        reference: None,
        repository: REPOSITORY.into(),
        commit: commit.clone(),
        subdir: subdir.clone(),
    };
    let mut package = release(name, "1.0.0", Dependencies::new());
    package.source = Source::Git {
        repository: REPOSITORY.into(),
        commit,
        subdir,
    };
    package.sha256 = rev.repeat(64);
    ((name.into(), edge), package)
}

fn source<'a>(lock: &'a Lock, name: &str) -> &'a Source {
    &lock
        .packages
        .iter()
        .find(|p| p.name == name)
        .unwrap()
        .source
}

#[test]
fn diamond_preserves_direct_edges_and_orders_complete_layers_independently_of_input() {
    let root = deps(&[("db", "1"), ("http", "1"), ("zip", "1")]);
    let mut index = [
        release("http", "1.0.0", deps(&[("json", ">=1.0.0")])),
        release("db", "1.0.0", deps(&[("json", "1")])),
        release("zip", "1.0.0", deps(&[])),
        release("json", "2.0.0", deps(&[])),
        release("json", "1.2.0", deps(&[])),
        release("json", "1.9.0-alpha.1", deps(&[])),
        release("json", "1.0.0", deps(&[])),
        release("json", "1.2.0", deps(&[])),
    ];
    let lock = resolve("report", &root, &index, None, None).unwrap();
    assert_eq!(lock.dependencies, root);
    assert_eq!(
        lock.packages,
        [
            index[4].clone(),
            index[2].clone(),
            index[1].clone(),
            index[0].clone()
        ]
    );
    index.reverse();
    assert_eq!(resolve("report", &root, &index, None, None).unwrap(), lock);
    let audit = resolve("audit", &deps(&[("json", "2")]), &index, None, None).unwrap();
    assert_eq!(source(&audit, "json"), &index[4].source);
    assert!(resolve("audit", &root, &index, Some(&lock), None).is_err());
}

#[test]
fn conflicts_show_both_requesters_for_incompatible_versions_sources_or_commits() {
    let root = deps(&[("db", "1"), ("http", "1")]);
    let (git_a, first) = git("json", "a");
    let (git_b, second) = git("json", "b");
    for (left, right) in [
        (deps(&[("json", "1")]), deps(&[("json", "2")])),
        (
            deps(&[("json", "1")]),
            Dependencies::from([requires("json", OTHER, "1")]),
        ),
        (Dependencies::from([git_a]), Dependencies::from([git_b])),
    ] {
        let index = [
            release("http", "1.0.0", left),
            release("db", "1.0.0", right),
            release("json", "1.0.0", deps(&[])),
            release("json", "2.0.0", deps(&[])),
            first.clone(),
            second.clone(),
        ];
        let err = resolve("report", &root, &index, None, None).unwrap_err();
        assert!(err.contains("report -> db -> json"), "{err}");
        assert!(err.contains("report -> http -> json"), "{err}");
    }
}

#[test]
fn pinned_git_projects_share_snapshot_bytes_but_not_identity() {
    let (text_edge, mut text) = git("textkit", "a");
    let (codec_edge, codec) = git("codec", "a");
    text.dependencies
        .insert(codec_edge.0.clone(), codec_edge.1.clone());
    let root = Dependencies::from([text_edge, codec_edge]);
    let mut index = [text, codec];
    let lock = resolve("report", &root, &index, None, None).unwrap();
    assert_eq!(lock.packages, [index[1].clone(), index[0].clone()]);
    index[1].sha256 = "b".repeat(64);
    assert!(resolve("report", &root, &index, None, None).is_err());
    index[1].sha256 = "a".repeat(64);
    index[1].name = "codec2".into();
    assert!(resolve("report", &root, &index, None, None).is_err());
}

#[test]
fn changing_immutable_metadata_cannot_be_hidden_by_a_newer_release() {
    let root = deps(&[("json", "1")]);
    let old = release("json", "1.0.0", deps(&[]));
    let lock = resolve("report", &root, std::slice::from_ref(&old), None, None).unwrap();
    let mut changed = old.clone();
    changed.sha256 = "b".repeat(64);
    let new = release("json", "1.1.0", deps(&[]));
    assert!(resolve("report", &root, &[old, changed.clone()], None, None).is_err());
    assert!(
        resolve(
            "report",
            &root,
            &[new.clone(), changed.clone()],
            Some(&lock),
            Some("json")
        )
        .is_err()
    );
    changed.sha256 = "a".repeat(64);
    changed.dependencies = deps(&[("codec", "1")]);
    assert!(resolve("report", &root, &[new, changed], Some(&lock), None).is_err());
}

#[test]
fn a_failed_new_release_backtracks_without_leaking_edges_or_accepting_cycles() {
    let root = deps(&[("codec", "1")]);
    let old = release("codec", "1.0.0", deps(&[]));
    let mut index = vec![
        release("codec", "1.1.0", deps(&[("textkit", "1")])),
        release("textkit", "1.0.0", deps(&[("codec", "1")])),
    ];
    let err = resolve("report", &root, &index, None, None).unwrap_err();
    assert!(err.contains("codec -> textkit -> codec"), "{err}");
    index.push(old.clone());
    assert_eq!(
        resolve("report", &root, &index, None, None)
            .unwrap()
            .packages,
        [old]
    );
    index[0].dependencies = deps(&[("report", "1")]);
    assert!(resolve("report", &root, &index[..1], None, None).is_err());
}

#[test]
fn targeting_one_release_unlocks_only_required_transitive_changes() {
    let root = deps(&[("http", "1"), ("db", "1"), ("codec", "*")]);
    let index = [
        release("http", "1.0.0", deps(&[("codec", "1")])),
        release("db", "1.0.0", deps(&[])),
        release("codec", "1.0.0", deps(&[])),
        release("http", "1.1.0", deps(&[("codec", "2")])),
        release("db", "1.1.0", deps(&[])),
        release("codec", "2.0.0", deps(&[])),
    ];
    let old = resolve("report", &root, &index[..3], None, None).unwrap();
    assert_eq!(
        resolve("report", &root, &index, Some(&old), None).unwrap(),
        old
    );
    for target in ["http", "codec"] {
        let new = resolve("report", &root, &index, Some(&old), Some(target)).unwrap();
        assert_eq!(source(&new, "http"), &index[3].source);
        assert_eq!(source(&new, "codec"), &index[5].source);
        assert_eq!(source(&new, "db"), &index[1].source);
    }
    assert!(resolve("report", &root, &index, Some(&old), Some("typo")).is_err());
}

#[test]
fn a_new_direct_dependency_does_not_force_an_avoidable_transitive_upgrade() {
    let index = [
        release("json", "1.0.0", deps(&[])),
        release("http", "1.0.0", deps(&[("json", "1")])),
        release("http", "1.1.0", deps(&[("json", "2")])),
        release("json", "2.0.0", deps(&[])),
    ];
    let old = resolve("report", &deps(&[("json", "*")]), &index[..1], None, None).unwrap();
    let root = deps(&[("http", "1")]);
    let first = resolve("report", &root, &index, Some(&old), None).unwrap();
    assert_eq!(first.packages, index[..2]);
    let updated = resolve("report", &root, &index, Some(&first), Some("json")).unwrap();
    assert_eq!(source(&updated, "json"), &index[3].source);
    assert_eq!(source(&updated, "http"), &index[2].source);
    assert!(resolve("report", &deps(&[]), &index, Some(&updated), Some("json")).is_err());
}

#[test]
fn only_the_root_can_opt_in_to_a_different_origin() {
    let root = deps(&[("http", "1")]);
    let index = [
        release("http", "1.0.0", deps(&[("json", "1")])),
        release("json", "1.0.0", deps(&[])),
    ];
    let old = resolve("report", &root, &index, None, None).unwrap();
    let other = requires("json", OTHER, "1");
    let mut json = index[1].clone();
    json.source = Source::Registry {
        registry: OTHER.into(),
        version: "1.0.0".parse().unwrap(),
    };
    let replacement = [
        release("http", "1.1.0", Dependencies::from([other.clone()])),
        json,
    ];
    let mut changed = deps(&[("http", "=1.1.0")]);
    assert!(resolve("report", &changed, &replacement, Some(&old), Some("http")).is_err());
    changed.insert(other.0, other.1);
    assert!(resolve("report", &changed, &replacement, Some(&old), None).is_ok());
}

#[test]
fn yanked_release_is_reusable_only_by_the_root_already_locking_that_identity() {
    let root = deps(&[("http", "1")]);
    let mut index = [
        release("http", "1.1.0", deps(&[])),
        release("http", "1.0.0", deps(&[])),
    ];
    let old = resolve("report", &root, &index, None, None).unwrap();
    index[0].yanked = true;
    assert_eq!(
        resolve("report", &root, &index, Some(&old), None).unwrap(),
        old
    );
    assert_eq!(
        resolve("audit", &root, &index, None, None)
            .unwrap()
            .packages,
        [index[1].clone()]
    );
    assert!(resolve("audit", &root, &index[..1], None, None).is_err());
    let conflicting = [index[0].clone(), old.packages[0].clone()];
    assert!(resolve("audit", &root, &conflicting, None, None).is_err());
}

#[test]
fn lock_roundtrip_preserves_exact_origins_and_only_direct_edges() {
    let (edge, codec) = git("codec", "a");
    let mut catalog = [
        release("textkit", "1.2.0", Dependencies::from([edge])),
        codec,
    ];
    let root = deps(&[("textkit", "^1")]);
    let lock = resolve("report", &root, &catalog, None, None).unwrap();
    let saved = lock.to_toml().unwrap();
    assert_eq!(Lock::parse(&saved).unwrap(), lock);
    catalog.reverse();
    assert_eq!(
        saved,
        resolve("report", &root, &catalog, None, None)
            .unwrap()
            .to_toml()
            .unwrap()
    );
    let mut graph = saved.parse::<toml::Table>().unwrap();
    graph["dependencies"]["textkit"]["id"] = 0.into();
    assert!(Lock::parse(&graph.to_string()).is_err());
    assert!(Lock::parse(&saved.replace(REPOSITORY, "https://private@example.org")).is_err());
    assert!(Lock::parse(&saved.replace("libs/codec", "../codec")).is_err());
    assert!(Lock::parse(&saved.replace("^1", "^2")).is_err());
    let mut detached = lock.clone();
    detached.dependencies.clear();
    assert!(detached.validate().is_err());
}

#[test]
fn failed_resolution_and_wrong_root_do_not_replace_the_lock() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!("koven-lock-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let direct = deps(&[("textkit", "1")]);
    let catalog = [release("textkit", "1.0.0", deps(&[]))];
    let file = dir.join("koven.lock");
    Lock::update(&dir, "report", &direct, &catalog, None).unwrap();
    let saved = fs::read(&file).unwrap();
    assert!(Lock::update(&dir, "audit", &direct, &catalog, None).is_err());
    assert!(Lock::update(&dir, "report", &direct, &[], Some("textkit")).is_err());
    assert_eq!(fs::read(&file).unwrap(), saved);
    assert!(
        !String::from_utf8(saved)
            .unwrap()
            .contains(dir.to_str().unwrap())
    );
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn updating_a_pinned_git_dependency_cannot_order_hashes_and_downgrade_its_parent() {
    let (a, newer) = git("codec", "a");
    let (b, older) = git("codec", "b");
    let root = deps(&[("textkit", "1")]);
    let catalog = [
        newer,
        older,
        release("textkit", "1.1.0", Dependencies::from([a])),
        release("textkit", "1.0.0", Dependencies::from([b])),
    ];
    let old = resolve("app", &root, &catalog, None, None).unwrap();
    assert_eq!(source(&old, "codec"), &catalog[0].source);
    assert_eq!(
        resolve("app", &root, &catalog, Some(&old), Some("codec")).unwrap(),
        old
    );
}

#[test]
fn failed_targeted_update_reports_both_requesters_not_the_last_forced_version() {
    let catalog = [
        release("http", "1.0.0", deps(&[("layer", "1")])),
        release("layer", "1.0.0", deps(&[("json", "1")])),
        release("db", "1.0.0", deps(&[("json", "2")])),
        release("json", "1.0.0", deps(&[])),
        release("json", "2.0.0", deps(&[])),
    ];
    let old = resolve("report", &deps(&[("http", "1")]), &catalog, None, None).unwrap();
    let root = deps(&[("http", "1"), ("db", "1")]);
    let err = resolve("report", &root, &catalog, Some(&old), Some("json")).unwrap_err();
    assert!(err.contains("report -> db -> json"), "{err}");
    assert!(err.contains("report -> http -> layer -> json"), "{err}");
}

#[test]
fn locked_build_checks_root_edges_without_refreshing_catalog() {
    let catalog = [
        release("http", "1.0.0", deps(&[("json", "1")])),
        release("json", "1.1.0", deps(&[])),
    ];
    let edges = deps(&[("http", "1")]);
    let lock = resolve("report", &edges, &catalog, None, None).unwrap();
    let bytes = lock.to_toml().unwrap();
    lock.check_root("report", &deps(&[("http", "=1.0.0")]))
        .unwrap();
    assert!(lock.check_root("audit", &edges).is_err());
    assert!(lock.check_root("report", &deps(&[("http", "2")])).is_err());
    assert!(lock.check_root("report", &deps(&[("json", "1")])).is_err());
    assert!(lock.check_root("report", &Dependencies::new()).is_err());
    let changed = Dependencies::from([requires("http", OTHER, "1")]);
    assert!(lock.check_root("report", &changed).is_err());
    assert_eq!(lock.to_toml().unwrap(), bytes);
}

#[test]
fn locked_root_detects_a_new_selector_even_at_the_same_commit_or_local_name() {
    let (edge, package) = git("codec", "a");
    let mut requested = Dependencies::from([edge]);
    let lock = resolve("report", &requested, &[package], None, None).unwrap();
    let Requirement::Git { reference, .. } = requested.get_mut("codec").unwrap() else {
        unreachable!()
    };
    *reference = Some("refs/heads/main".into());
    assert!(lock.check_root("report", &requested).is_err());

    let local = Package {
        name: "codec".into(),
        source: Source::Local,
        dependencies: Dependencies::new(),
        sha256: String::new(),
        yanked: false,
    };
    let paths = |p: &str| Dependencies::from([("codec".into(), Requirement::Path(p.into()))]);
    let lock = resolve("report", &paths("old"), &[local], None, None).unwrap();
    assert!(lock.check_root("report", &paths("new")).is_err());
}

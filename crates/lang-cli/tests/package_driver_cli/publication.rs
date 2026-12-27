use super::*;

fn package(app: &App, version: &str, dir: &str) -> Output {
    app.run(&[
        "package",
        "--project",
        "lib/project.toml",
        "--registry",
        PRIVATE,
        "--version",
        version,
        "-o",
        dir,
    ])
}

fn publisher(edges: &str) -> App {
    let app = App::new();
    write(
        &app.0.join("lib/project.toml"),
        library("textkit", "test-roots=['tests']\n", edges),
    );
    write(
        &app.0.join("lib/src/textkit/Lib.ko"),
        "package textkit\npublic fun message(): String = \"ok\"\n",
    );
    write(&app.0.join("lib/tests/Test.ko"), "private test");
    write(&app.0.join("lib/src/.env"), "private key");
    app
}

#[test]
fn only_production_inputs_determine_the_release() {
    let app = publisher(&format!("codec={{registry='{PRIVATE}',version='1'}}"));
    ok(package(&app, "1.0.0", "first"));
    write(&app.0.join("lib/tests/Test.ko"), "edited");
    ok(package(&app, "1.0.0", "second"));
    let index = fs::read_to_string(app.0.join("first/index.toml")).unwrap();
    assert_eq!(
        fs::read_to_string(app.0.join("second/index.toml")).unwrap(),
        index
    );
    let row = &index.parse::<toml::Table>().unwrap()["release"][0];
    assert_eq!(
        row["dependencies"]["codec"]["registry"].as_str(),
        Some(PRIVATE)
    );
    let name = format!("{}.tar", row["sha256"].as_str().unwrap());
    let bytes = fs::read(app.0.join("first").join(&name)).unwrap();
    assert_eq!(bytes, fs::read(app.0.join("second").join(name)).unwrap());
    let mut tar = tar::Archive::new(&bytes[..]);
    let paths: Vec<_> = tar
        .entries()
        .unwrap()
        .map(|e| e.unwrap().path_bytes().into_owned())
        .collect();
    assert_eq!(paths, [&b"project.toml"[..], b"src/textkit/Lib.ko"]);
    assert!(!bytes.windows(10).any(|s| s == b"test-roots"));
    fails(package(&app, "1.0.1", "first"), "already exists");
    assert!(!app.0.join("home").exists());
    assert!(!app.0.join("lib/koven.lock").exists());
}

#[test]
fn invalid_release_never_exposes_partial_output() {
    let app = publisher("");
    fails(package(&app, "1", "out"), "version");
    for edge in [
        "codec={path='../codec'}",
        "codec={git='https://example.org/g.git',branch='main'}",
        "codec={registry='https://other.example.org',version='1'}",
        "textkit={registry='https://private.example.org',version='1'}",
    ] {
        write(
            &app.0.join("lib/project.toml"),
            library("textkit", "", edge),
        );
        fails(package(&app, "1.0.0", "out"), "dependencies");
        assert!(!app.0.join("out").exists());
    }
}

// Single-release protocol fixture only. An actual registry must authenticate
// each principal and serialize changes against its durable catalog.
struct Mirror<'a> {
    root: PathBuf,
    owner: &'a str,
    pending_owner: Option<&'a str>,
    publisher: &'a str,
}

impl<'a> Mirror<'a> {
    fn publish(&self, actor: &str, candidate: &Path) -> Result<(), String> {
        if actor != self.owner && actor != self.publisher {
            return Err("forbidden".into());
        }
        if self.root.exists() {
            return Err("duplicate".into());
        }
        let text = fs::read_to_string(candidate.join("index.toml")).unwrap();
        let index = lang_cli::package::registry::Index::parse(PRIVATE, &text)?;
        let table = text.parse::<toml::Table>().unwrap();
        let url = table["release"][0]["download"].as_str().unwrap();
        let bytes = fs::read(candidate.join(url.rsplit('/').next().unwrap())).unwrap();
        index.verify("textkit", &semver::Version::new(1, 0, 0), url, &bytes)?;
        fs::rename(candidate, &self.root).unwrap();
        Ok(())
    }
    fn initiate_transfer(&mut self, actor: &str, successor: &'a str) -> Result<(), &'static str> {
        if actor != self.owner || actor == successor {
            return Err("forbidden");
        }
        self.pending_owner = Some(successor);
        Ok(())
    }
    fn accept_transfer(&mut self, actor: &'a str) -> Result<(), &'static str> {
        if self.pending_owner != Some(actor) {
            return Err("forbidden");
        }
        self.owner = actor;
        self.pending_owner = None;
        Ok(())
    }
    fn yank(&self, actor: &str) -> Result<(), &'static str> {
        if actor != self.owner {
            return Err("forbidden");
        }
        let index = self.root.join("index.toml");
        let mut table = fs::read_to_string(&index)
            .unwrap()
            .parse::<toml::Table>()
            .unwrap();
        table["release"][0]["yanked"] = true.into();
        write(&index, toml::to_string(&table).unwrap());
        Ok(())
    }
    fn consumer(&self) -> App {
        let app = App::new();
        app.declare(&format!("textkit={{registry='{PRIVATE}',version='1'}}"));
        write(
            &app.0.join("home/sources.toml"),
            format!("[registry]\n'{PRIVATE}'='{}'\n", self.root.display()),
        );
        app
    }
}

#[test]
fn a_withdrawn_release_can_still_reproduce_an_existing_lock() {
    let app = publisher("");
    let mut mirror = Mirror {
        root: app.0.join("mirror"),
        owner: "owner",
        pending_owner: None,
        publisher: "maintainer",
    };
    ok(package(&app, "1.0.0", "staging"));
    let candidate = app.0.join("staging");
    assert_eq!(
        mirror.publish("stranger", &candidate).unwrap_err(),
        "forbidden"
    );
    let path = candidate
        .read_dir()
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|p| p.extension().unwrap() == "tar")
        .unwrap();
    let good = fs::read(&path).unwrap();
    write(&path, "interrupted");
    assert!(
        mirror
            .publish("maintainer", &candidate)
            .unwrap_err()
            .contains("SHA-256")
    );
    assert!(!mirror.root.exists());
    write(&path, good);
    mirror.publish("maintainer", &candidate).unwrap();
    ok(package(&app, "1.0.0", "staging"));
    let a = mirror.consumer();
    let b = mirror.consumer();
    for consumer in [&a, &b] {
        ok(consumer.run(RESOLVE));
        ok(consumer.run(CHECK));
    }
    let lock = a.lock();
    assert_eq!(lock, b.lock());
    assert_eq!(
        mirror.initiate_transfer("maintainer", "other"),
        Err("forbidden")
    );
    assert_eq!(mirror.initiate_transfer("owner", "owner"), Err("forbidden"));
    mirror.initiate_transfer("owner", "other").unwrap();
    assert_eq!(mirror.yank("other"), Err("forbidden"));
    assert_eq!(
        mirror.publish("other", &candidate).unwrap_err(),
        "forbidden"
    );
    for actor in ["stranger", "maintainer", "owner"] {
        assert_eq!(mirror.accept_transfer(actor), Err("forbidden"));
    }
    // Only authorized publishers reach the single-release duplicate check.
    assert_eq!(
        mirror.publish("owner", &candidate).unwrap_err(),
        "duplicate"
    );
    mirror.accept_transfer("other").unwrap();
    assert_eq!(mirror.accept_transfer("other"), Err("forbidden"));
    assert_eq!(
        mirror.publish("owner", &candidate).unwrap_err(),
        "forbidden"
    );
    assert_eq!(mirror.yank("owner"), Err("forbidden"));
    assert_eq!(
        mirror.initiate_transfer("owner", "stranger"),
        Err("forbidden")
    );
    for actor in ["other", "maintainer"] {
        assert_eq!(mirror.publish(actor, &candidate).unwrap_err(), "duplicate");
    }
    assert_eq!(mirror.yank("maintainer"), Err("forbidden"));
    mirror.yank("other").unwrap();
    let c = mirror.consumer();
    fails(c.run(RESOLVE), "textkit");
    assert!(!c.0.join("report/koven.lock").exists());
    fs::remove_dir_all(a.0.join("home/registry")).unwrap();
    ok(a.run(FETCH));
    ok(a.run(CHECK));
    assert_eq!(lock, a.lock());
}

#[test]
fn packaging_cannot_claim_project_or_shared_cache_paths() {
    let app = publisher("");
    fs::create_dir_all(app.0.join("home/git/snapshot")).unwrap();
    for path in [
        "lib/src/bundle",
        "lib/tests/bundle",
        "lib/koven.lock",
        "home/git/snapshot/bundle",
        "home/sources.toml",
        "home/SOURCES.TOML",
    ] {
        fails(package(&app, "1.0.0", path), "overlap");
        assert!(!app.0.join(path).exists());
    }
}

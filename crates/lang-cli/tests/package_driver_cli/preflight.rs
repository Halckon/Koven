use super::{App, COMPILER, PROJECT, RESOLVE, fs, ok, write};

fn rejected_builds(app: &App) {
    write(&app.0.join("existing"), "keep");
    std::os::unix::fs::symlink("absent", app.0.join("dangling")).unwrap();
    #[cfg(target_os = "macos")]
    fs::create_dir(app.0.join("out.dSYM")).unwrap();
    for selection in [
        &["--project", PROJECT][..],
        &["--workspace", "project.toml", "--member", "report"],
    ] {
        for (entry, output, status, reason) in [
            ("report..main", "exe", 2, "dot-separated"),
            ("report.fun", "exe", 2, "dot-separated"),
            ("report.main", "existing", 1, "output already exists"),
            ("report.main", "dangling", 1, "output already exists"),
            (
                "report.main",
                "missing-dir/out",
                1,
                "cannot reserve build temporaries",
            ),
            #[cfg(target_os = "macos")]
            ("report.main", "out", 1, "output already exists"),
        ] {
            let mut args = vec!["build"];
            args.extend_from_slice(selection);
            args.extend(["--entry", entry, "-o", output]);
            let expected = app.invoke(COMPILER, &args);
            assert_eq!(expected.status.code(), Some(status), "{expected:?}");
            assert!(String::from_utf8_lossy(&expected.stderr).contains(reason));
            assert_eq!(app.run(&args), expected, "{args:?}");
            assert!(!app.0.join("home/git").exists(), "{args:?}");
        }
    }
    assert_eq!(fs::read(app.0.join("existing")).unwrap(), b"keep");
}

#[test]
fn missing_lock_does_not_mask_compiler_preflight() {
    let app = App::new();
    rejected_builds(&app);
    assert!(!app.0.join("home").exists());
    assert!(!app.0.join("report/koven.lock").exists());
}

#[test]
fn rejected_build_does_not_populate_cold_cache() {
    let app = App::new();
    app.upstream();
    ok(app.run(RESOLVE));
    let lock = app.lock();
    fs::remove_dir_all(app.0.join("home/git")).unwrap();
    rejected_builds(&app);
    assert_eq!(app.lock(), lock);
}

#[test]
fn denied_staging_directory_preserves_the_compiler_error() {
    use std::os::unix::fs::PermissionsExt;
    let app = App::new();
    app.upstream();
    ok(app.run(RESOLVE));
    fs::remove_dir_all(app.0.join("home/git")).unwrap();
    let dir = app.0.join("readonly");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
    // Privileged containers can still create staging directories.
    let denied = match fs::create_dir(dir.join("probe")) {
        Ok(()) => false,
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => true,
        Err(e) => panic!("unexpected staging error: {e}"),
    };
    let args = [
        "build",
        "--project",
        PROJECT,
        "--entry",
        "report.main",
        "-o",
        "readonly/out",
    ];
    let expected = app.invoke(COMPILER, &args);
    let actual = app.run(&args);
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    if denied {
        assert!(
            String::from_utf8_lossy(&expected.stderr).contains("cannot reserve build temporaries")
        );
        assert_eq!(actual, expected);
        assert!(!app.0.join("home/git").exists());
    } else {
        assert!(actual.status.success(), "{actual:?}");
    }
}

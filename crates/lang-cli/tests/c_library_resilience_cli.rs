//! End-to-end resilience tests for C ABI library builds:
//! - Output directories containing commas, spaces, and parentheses build & link verbatim
//! - Existing directories at target header or artifact paths fail fast before compiling
//! - Project/workspace conflicting or empty flag combinations fail cleanly without touching dist

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn create(prefix: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "{prefix}-{}-{}",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn kovenc() -> Command {
    Command::new(env!("CARGO_BIN_EXE_kovenc"))
}

fn run_ok(mut cmd: Command, label: &str) -> Output {
    let out = cmd
        .output()
        .unwrap_or_else(|e| panic!("spawn {label}: {e}"));
    assert!(
        out.status.success(),
        "{label} failed (code={:?}):\nstdout:\n{}\nstderr:\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    out
}

#[test]
fn cli_builds_and_links_verbatim_when_out_dir_contains_commas_and_spaces() {
    let temp = TempDir::create("koven-c-res-comma");
    let src = temp.path().join("comma,src (v1).ko");
    fs::write(&src, "fun compute(x: Int): Int { return x * 6 + 12 }\n").expect("write source");

    for (kind, lib_name, subdir) in [
        ("static", "comma_st", "dist,v1 (static)"),
        ("shared", "comma_sh", "dist,v1 (shared)"),
    ] {
        let out_dir = temp.path().join(subdir);
        let build = run_ok(
            {
                let mut cmd = kovenc();
                cmd.args([
                    "build",
                    src.to_str().unwrap(),
                    "--lib-kind",
                    kind,
                    "--lib-name",
                    lib_name,
                    "--export",
                    &format!("compute:{lib_name}_compute"),
                    "--out-dir",
                    out_dir.to_str().unwrap(),
                ]);
                cmd
            },
            &format!("build into comma/space dir ({kind})"),
        );

        let stdout = String::from_utf8(build.stdout).expect("utf-8 stdout");
        let link_cmd = stdout
            .lines()
            .find_map(|line| line.strip_prefix("link: "))
            .map(str::trim)
            .expect("missing link: line");
        if kind == "shared" {
            assert!(
                link_cmd.contains("-Xlinker -rpath -Xlinker "),
                "shared link command for comma path should use -Xlinker -rpath: {link_cmd}"
            );
        }

        let client_dir = temp.path().join(format!("client,{kind}"));
        fs::create_dir_all(&client_dir).expect("create client dir");
        fs::write(
            client_dir.join("client.c"),
            format!(
                "#include \"{lib_name}.h\"\n#include <stdio.h>\nint main(void) {{ int32_t v = {lib_name}_compute(5); if (v != 42) return 1; printf(\"comma_ok:%d\\n\", v); return 0; }}\n"
            ),
        )
        .expect("write client.c");

        run_ok(
            {
                let mut cmd = Command::new("/bin/sh");
                cmd.current_dir(&client_dir).args(["-c", link_cmd]);
                cmd
            },
            &format!("verbatim link command ({kind})"),
        );
        let run = run_ok(
            {
                let mut cmd = Command::new(client_dir.join("client"));
                cmd.current_dir(&client_dir);
                cmd
            },
            &format!("run client ({kind})"),
        );
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "comma_ok:42");
    }
}

#[test]
fn cli_rejects_existing_directory_at_header_or_artifact_output_path_before_compiling() {
    let temp = TempDir::create("koven-c-res-dir-collision");
    let src = temp.path().join("entry.ko");
    fs::write(&src, "fun f(x: Int): Int { return x }\n").expect("write entry.ko");

    let shared_name = if cfg!(target_os = "macos") {
        "libdemo.dylib"
    } else {
        "libdemo.so"
    };

    for (subdir, kind, blocking_dir, expected_msg) in [
        ("header_dir", "static", "demo.h", "header output path"),
        ("static_dir", "static", "libdemo.a", "library artifact path"),
        ("shared_dir", "shared", shared_name, "library artifact path"),
    ] {
        let dist = temp.path().join(subdir);
        let blocker = dist.join(blocking_dir);
        fs::create_dir_all(&blocker).expect("create blocking directory");

        let out = kovenc()
            .args([
                "build",
                src.to_str().unwrap(),
                "--lib-kind",
                kind,
                "--lib-name",
                "demo",
                "--export",
                "f",
                "--out-dir",
                dist.to_str().unwrap(),
            ])
            .output()
            .expect("spawn kovenc with directory collision");
        assert_eq!(out.status.code(), Some(2), "case={subdir}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(expected_msg) && stderr.contains("points to an existing directory"),
            "case={subdir}, stderr:\n{stderr}"
        );
        assert!(blocker.is_dir(), "blocking directory must remain intact");
        let leftovers: Vec<_> = fs::read_dir(&dist)
            .expect("read dist")
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with(".koven-stage-"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "case={subdir} left stage dirs: {leftovers:?}"
        );
    }
}

#[test]
fn cli_rejects_project_source_root_conflict_and_empty_workspace_member_flags_cleanly() {
    let temp = TempDir::create("koven-c-res-flags");
    let manifest = temp.path().join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"p\"\nsource-roots = [\"src\"]\n",
    )
    .expect("write project.toml");
    let dist = temp.path().join("dist");

    for args in [
        vec![
            "build".to_owned(),
            "--project".to_owned(),
            manifest.display().to_string(),
            "--source-root".to_owned(),
            temp.path().display().to_string(),
            "--lib-kind".to_owned(),
            "static".to_owned(),
            "--lib-name".to_owned(),
            "demo".to_owned(),
            "--export".to_owned(),
            "p.f:demo_f".to_owned(),
            "--out-dir".to_owned(),
            dist.display().to_string(),
        ],
        vec![
            "build".to_owned(),
            format!("--project={}", manifest.display()),
            format!("--source-root={}", temp.path().display()),
            "--lib-kind=static".to_owned(),
            "--lib-name=demo".to_owned(),
            "--export=p.f:demo_f".to_owned(),
            format!("--out-dir={}", dist.display()),
        ],
    ] {
        let out = kovenc()
            .args(&args)
            .output()
            .expect("spawn kovenc --project + --source-root");
        assert_eq!(out.status.code(), Some(2), "args={args:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("cannot be combined with `--project`"),
            "args={args:?}, stderr:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    for args in [
        vec![
            "build".to_owned(),
            "--workspace=".to_owned(),
            "--member=app".to_owned(),
            "--lib-kind=static".to_owned(),
            "--lib-name=demo".to_owned(),
            "--export=app.f:demo_f".to_owned(),
            format!("--out-dir={}", dist.display()),
        ],
        vec![
            "build".to_owned(),
            format!("--workspace={}", manifest.display()),
            "--member=".to_owned(),
            "--lib-kind=static".to_owned(),
            "--lib-name=demo".to_owned(),
            "--export=app.f:demo_f".to_owned(),
            format!("--out-dir={}", dist.display()),
        ],
    ] {
        let out = kovenc()
            .args(&args)
            .output()
            .expect("spawn kovenc empty workspace/member");
        assert_eq!(out.status.code(), Some(2), "args={args:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("--lib-kind"),
            "args={args:?}, stderr:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    assert!(!dist.exists(), "invalid invocations must not create dist");
}

#[cfg(unix)]
#[test]
fn cli_rejects_empty_positional_source_and_symlink_to_file_or_dir_collisions() {
    use std::os::unix::fs::symlink;

    let temp = TempDir::create("koven-c-res-symlinks");
    let src = temp.path().join("entry.ko");
    fs::write(&src, "fun f(x: Int): Int { return x + 1 }\n").expect("write entry.ko");
    let unused_dist = temp.path().join("unused_dist");

    // 1. Empty positional source path fails fast with exit code 2.
    let empty_src = kovenc()
        .args([
            "build",
            "",
            "--lib-kind",
            "static",
            "--lib-name",
            "demo",
            "--export",
            "f",
            "--out-dir",
            unused_dist.to_str().unwrap(),
        ])
        .output()
        .expect("spawn kovenc with empty positional source");
    assert_eq!(empty_src.status.code(), Some(2));
    assert!(
        !unused_dist.exists(),
        "empty source must not create out_dir"
    );

    // 2. `--out-dir` pointing to a symlink to a regular file fails fast.
    let regular_file = temp.path().join("real_file.txt");
    fs::write(&regular_file, b"sentinel").expect("write regular file");
    let out_link = temp.path().join("out_file_link");
    symlink(&regular_file, &out_link).expect("create symlink to file");

    let file_out = kovenc()
        .args([
            "build",
            src.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            "demo",
            "--export",
            "f",
            "--out-dir",
            out_link.to_str().unwrap(),
        ])
        .output()
        .expect("spawn kovenc with symlink-to-file out_dir");
    assert_eq!(file_out.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&file_out.stderr).contains("points to an existing file"),
        "stderr:\n{}",
        String::from_utf8_lossy(&file_out.stderr)
    );
    assert_eq!(fs::read(&regular_file).expect("read sentinel"), b"sentinel");

    // 3. Target header path pointing to a symlink to an existing directory fails fast.
    let dist = temp.path().join("dist_dir_link");
    let target_dir = temp.path().join("target_dir");
    fs::create_dir_all(&dist).expect("create dist");
    fs::create_dir_all(&target_dir).expect("create target_dir");
    symlink(&target_dir, dist.join("demo.h")).expect("create symlink to dir");

    let dir_link_out = kovenc()
        .args([
            "build",
            src.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            "demo",
            "--export",
            "f",
            "--out-dir",
            dist.to_str().unwrap(),
        ])
        .output()
        .expect("spawn kovenc with symlink-to-dir header");
    assert_eq!(dir_link_out.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&dir_link_out.stderr).contains("points to an existing directory"),
        "stderr:\n{}",
        String::from_utf8_lossy(&dir_link_out.stderr)
    );
}

#[cfg(unix)]
#[test]
fn cli_replaces_dangling_symlinks_at_header_and_artifact_paths_atomically() {
    use std::os::unix::fs::symlink;

    let temp = TempDir::create("koven-c-res-dangling");
    let src = temp.path().join("entry.ko");
    fs::write(&src, "fun inc(x: Int): Int { return x + 1 }\n").expect("write entry.ko");

    let dist = temp.path().join("dist");
    fs::create_dir_all(&dist).expect("create dist");
    let missing_target = temp.path().join("nonexistent_target");
    symlink(&missing_target, dist.join("dangle.h")).expect("create dangling header symlink");
    symlink(&missing_target, dist.join("libdangle.a")).expect("create dangling archive symlink");

    run_ok(
        {
            let mut cmd = kovenc();
            cmd.args([
                "build",
                src.to_str().unwrap(),
                "--lib-kind=static",
                "--lib-name=dangle",
                "--export=inc:dangle_inc",
                &format!("--out-dir={}", dist.display()),
            ]);
            cmd
        },
        "build over dangling symlinks",
    );

    assert!(
        !fs::symlink_metadata(dist.join("dangle.h"))
            .expect("header meta")
            .file_type()
            .is_symlink(),
        "dangling header symlink must be replaced with regular file"
    );
    assert!(
        !fs::symlink_metadata(dist.join("libdangle.a"))
            .expect("archive meta")
            .file_type()
            .is_symlink(),
        "dangling archive symlink must be replaced with regular file"
    );

    let host_c = temp.path().join("host.c");
    fs::write(
        &host_c,
        "#include \"dangle.h\"\n#include <stdio.h>\nint main(void) { if (dangle_inc(41) != 42) return 1; printf(\"dangle_ok\\n\"); return 0; }\n",
    )
    .expect("write host.c");
    let exe = temp.path().join("host");
    run_ok(
        {
            let mut cmd = Command::new("cc");
            cmd.args([
                "-std=c11",
                "-O0",
                "-fno-lto",
                "-Wall",
                "-Wextra",
                "-Wpedantic",
                "-Wstrict-prototypes",
                "-Werror",
                "-I",
                dist.to_str().unwrap(),
                host_c.to_str().unwrap(),
                dist.join("libdangle.a").to_str().unwrap(),
                "-o",
                exe.to_str().unwrap(),
            ]);
            cmd
        },
        "compile dangling-symlink host",
    );
    let run = run_ok(Command::new(&exe), "run dangling-symlink host");
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "dangle_ok");
}

#[test]
fn cli_preserves_existing_header_when_artifact_path_becomes_directory_on_rebuild() {
    let temp = TempDir::create("koven-c-res-keep-hdr");
    let src_v1 = temp.path().join("v1.ko");
    let src_v2 = temp.path().join("v2.ko");
    fs::write(&src_v1, "fun f1(x: Int): Int { return x + 1 }\n").expect("write v1.ko");
    fs::write(&src_v2, "fun f2(x: Int): Int { return x + 2 }\n").expect("write v2.ko");

    let dist = temp.path().join("dist");
    run_ok(
        {
            let mut cmd = kovenc();
            cmd.args([
                "build",
                src_v1.to_str().unwrap(),
                "--lib-kind=static",
                "--lib-name=keephdr",
                "--export=f1:kh_v1",
                &format!("--out-dir={}", dist.display()),
            ]);
            cmd
        },
        "initial v1 build",
    );

    let header_path = dist.join("keephdr.h");
    let archive_path = dist.join("libkeephdr.a");
    let header_before = fs::read(&header_path).expect("read v1 header");
    fs::remove_file(&archive_path).expect("remove v1 archive");
    fs::create_dir(&archive_path).expect("block archive path with dir");

    let failed = kovenc()
        .args([
            "build",
            src_v2.to_str().unwrap(),
            "--lib-kind=static",
            "--lib-name=keephdr",
            "--export=f2:kh_v2",
            &format!("--out-dir={}", dist.display()),
        ])
        .output()
        .expect("spawn blocked rebuild");
    assert_eq!(failed.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&failed.stderr).contains("points to an existing directory"),
        "stderr:\n{}",
        String::from_utf8_lossy(&failed.stderr)
    );
    assert_eq!(
        fs::read(&header_path).expect("read header after blocked rebuild"),
        header_before,
        "existing header must stay byte-for-byte intact when artifact path is blocked"
    );
}

#[test]
fn cli_rejects_ko_extension_header_name_early_in_single_and_project_modes() {
    let temp = TempDir::create("koven-c-res-ko-hdr");
    let src = temp.path().join("entry.ko");
    fs::write(&src, "fun f(x: Int): Int { return x }\n").expect("write entry.ko");

    let proj = temp.path().join("proj");
    fs::create_dir_all(proj.join("src/p")).expect("create src/p");
    let manifest = proj.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"p\"\nsource-roots = [\"src\"]\n",
    )
    .expect("write project.toml");
    fs::write(
        proj.join("src/p/Api.ko"),
        "package p\n\nfun f(x: Int): Int { return x }\n",
    )
    .expect("write Api.ko");

    let nonexistent_dist = temp.path().join("never_created/dist");
    for args in [
        vec![
            "build".to_owned(),
            src.display().to_string(),
            "--lib-kind=static".to_owned(),
            "--lib-name=demo".to_owned(),
            "--header-name=api.ko".to_owned(),
            "--export=f".to_owned(),
            format!("--out-dir={}", nonexistent_dist.display()),
        ],
        vec![
            "build".to_owned(),
            format!("--project={}", manifest.display()),
            "--lib-kind=shared".to_owned(),
            "--lib-name=demo".to_owned(),
            "--header-name=API.KO".to_owned(),
            "--export=p.f:demo_f".to_owned(),
            format!("--out-dir={}", nonexistent_dist.display()),
        ],
    ] {
        let out = kovenc()
            .args(&args)
            .output()
            .expect("spawn kovenc with .ko header name");
        assert_eq!(out.status.code(), Some(2), "args={args:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("invalid --header-name") && stderr.contains(".ko"),
            "args={args:?}, stderr:\n{stderr}"
        );
    }
    assert!(
        !nonexistent_dist.exists(),
        ".ko header rejection must not create out_dir"
    );
}

#[cfg(unix)]
struct RestoreDirMode(PathBuf);

#[cfg(unix)]
impl Drop for RestoreDirMode {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
    }
}

#[cfg(unix)]
#[test]
fn cli_preserves_existing_artifacts_when_out_dir_is_read_only_on_rebuild() {
    use std::os::unix::fs::PermissionsExt;

    let temp = TempDir::create("koven-c-res-ro-dist");
    let src_v1 = temp.path().join("v1.ko");
    let src_v2 = temp.path().join("v2.ko");
    fs::write(&src_v1, "fun f(x: Int): Int { return x + 1 }\n").expect("write v1.ko");
    fs::write(&src_v2, "fun f(x: Int): Int { return x + 2 }\n").expect("write v2.ko");

    let dist = temp.path().join("dist");
    run_ok(
        {
            let mut cmd = kovenc();
            cmd.args([
                "build",
                src_v1.to_str().unwrap(),
                "--lib-kind=static",
                "--lib-name=ro_lib",
                "--export=f:ro_f",
                &format!("--out-dir={}", dist.display()),
            ]);
            cmd
        },
        "initial static build",
    );

    let header_path = dist.join("ro_lib.h");
    let archive_path = dist.join("libro_lib.a");
    let header_before = fs::read(&header_path).expect("read v1 header");
    let archive_before = fs::read(&archive_path).expect("read v1 archive");

    fs::set_permissions(&dist, fs::Permissions::from_mode(0o555)).expect("chmod 0555 dist");
    let _restore = RestoreDirMode(dist.clone());

    let failed = kovenc()
        .args([
            "build",
            src_v2.to_str().unwrap(),
            "--lib-kind=static",
            "--lib-name=ro_lib",
            "--export=f:ro_f_v2",
            &format!("--out-dir={}", dist.display()),
        ])
        .output()
        .expect("spawn rebuild into read-only dist");
    assert!(
        !failed.status.success(),
        "rebuild into read-only dist must fail"
    );
    assert!(
        String::from_utf8_lossy(&failed.stderr).contains("library packaging failed"),
        "stderr:\n{}",
        String::from_utf8_lossy(&failed.stderr)
    );
    assert_eq!(fs::read(&header_path).expect("h"), header_before);
    assert_eq!(fs::read(&archive_path).expect("a"), archive_before);
    let leftovers: Vec<_> = fs::read_dir(&dist)
        .expect("read dist")
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with(".koven-stage-"))
        .collect();
    assert!(leftovers.is_empty(), "leftover stage dirs: {leftovers:?}");
}

#[cfg(unix)]
#[test]
fn cli_fails_cleanly_when_out_dir_parent_is_read_only_and_cannot_be_created() {
    use std::os::unix::fs::PermissionsExt;

    let temp = TempDir::create("koven-c-res-ro-parent");
    let src = temp.path().join("entry.ko");
    fs::write(&src, "fun f(x: Int): Int { return x }\n").expect("write entry.ko");

    let ro_parent = temp.path().join("ro_parent");
    fs::create_dir_all(&ro_parent).expect("create ro_parent");
    fs::set_permissions(&ro_parent, fs::Permissions::from_mode(0o555))
        .expect("chmod 0555 ro_parent");
    let _restore = RestoreDirMode(ro_parent.clone());

    let child_dist = ro_parent.join("new_dist");
    let failed = kovenc()
        .args([
            "build",
            src.to_str().unwrap(),
            "--lib-kind=static",
            "--lib-name=ro_parent_lib",
            "--export=f",
            &format!("--out-dir={}", child_dist.display()),
        ])
        .output()
        .expect("spawn build under read-only parent");
    assert!(
        !failed.status.success(),
        "build under read-only parent must fail"
    );
    assert!(
        String::from_utf8_lossy(&failed.stderr).contains("library packaging failed"),
        "stderr:\n{}",
        String::from_utf8_lossy(&failed.stderr)
    );
    assert!(!child_dist.exists(), "child_dist must not exist");
}

#[test]
fn cli_rejects_case_insensitive_header_artifact_collision_and_trailing_dot_early() {
    let temp = TempDir::create("koven-c-res-case-hdr");
    let src = temp.path().join("entry.ko");
    fs::write(&src, "fun f(x: Int): Int { return x }\n").expect("write entry.ko");
    let unused_dist = temp.path().join("never_created");

    let shared_upper = if cfg!(target_os = "macos") {
        "LIBDEMO.DYLIB"
    } else {
        "LIBDEMO.SO"
    };

    for (kind, bad_header, expected) in [
        ("static", "LIBDEMO.A", "collides with library artifact"),
        ("shared", shared_upper, "collides with library artifact"),
        ("static", "api.", "invalid --header-name"),
    ] {
        let out = kovenc()
            .args([
                "build",
                src.to_str().unwrap(),
                "--lib-kind",
                kind,
                "--lib-name",
                "demo",
                "--header-name",
                bad_header,
                "--export",
                "f",
                "--out-dir",
                unused_dist.to_str().unwrap(),
            ])
            .output()
            .expect("spawn kovenc with colliding or trailing-dot header");
        assert_eq!(out.status.code(), Some(2), "header={bad_header}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(expected),
            "header={bad_header}, expected `{expected}`, stderr:\n{stderr}"
        );
    }
    assert!(
        !unused_dist.exists(),
        "rejected header names must not create out_dir"
    );
}

#[cfg(unix)]
#[test]
fn cli_rejects_dangling_symlink_out_dir_early_before_compilation() {
    use std::os::unix::fs::symlink;

    let temp = TempDir::create("koven-c-res-dangling-out");
    let src = temp.path().join("broken.ko");
    // Deliberately invalid Koven syntax: proves rejection happens before frontend compilation.
    fs::write(&src, "fun broken( ::: invalid syntax\n").expect("write broken.ko");

    let missing_target = temp.path().join("nonexistent_dir");
    let dangling_out = temp.path().join("dangling_out");
    symlink(&missing_target, &dangling_out).expect("create dangling out_dir symlink");

    let out = kovenc()
        .args([
            "build",
            src.to_str().unwrap(),
            "--lib-kind=static",
            "--lib-name=demo",
            "--export=f",
            &format!("--out-dir={}", dangling_out.display()),
        ])
        .output()
        .expect("spawn kovenc with dangling symlink out_dir");
    assert_eq!(out.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("dangling symlink"),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !missing_target.exists(),
        "dangling symlink target must not be created"
    );
    assert!(
        fs::symlink_metadata(&dangling_out)
            .expect("dangling symlink metadata")
            .file_type()
            .is_symlink(),
        "dangling symlink itself must remain untouched"
    );
}

#[test]
fn cli_handles_unicode_output_dir_and_executes_verbatim_link_command() {
    let temp = TempDir::create("koven-c-res-unicode");
    let src = temp.path().join("算法.ko");
    fs::write(&src, "fun calc(x: Int): Int { return x * 3 + 7 }\n").expect("write unicode source");

    for (kind, lib_name, subdir) in [
        ("static", "uni_st", "输出_αβ_static"),
        ("shared", "uni_sh", "输出_αβ_shared"),
    ] {
        let out_dir = temp.path().join(subdir);
        let build = run_ok(
            {
                let mut cmd = kovenc();
                cmd.args([
                    "build",
                    src.to_str().unwrap(),
                    "--lib-kind",
                    kind,
                    "--lib-name",
                    lib_name,
                    "--export",
                    &format!("calc:{lib_name}_calc"),
                    "--out-dir",
                    out_dir.to_str().unwrap(),
                ]);
                cmd
            },
            &format!("build into unicode dir ({kind})"),
        );

        let stdout = String::from_utf8(build.stdout).expect("utf-8 stdout");
        let link_cmd = stdout
            .lines()
            .find_map(|line| line.strip_prefix("link: "))
            .map(str::trim)
            .expect("missing link: line");

        let client_dir = temp.path().join(format!("宿主_{kind}"));
        fs::create_dir_all(&client_dir).expect("create unicode client dir");
        fs::write(
            client_dir.join("client.c"),
            format!(
                "#include \"{lib_name}.h\"\n#include <stdio.h>\nint main(void) {{ int32_t v = {lib_name}_calc(10); if (v != 37) return 1; printf(\"uni_ok:%d\\n\", v); return 0; }}\n"
            ),
        )
        .expect("write client.c");

        run_ok(
            {
                let mut cmd = Command::new("/bin/sh");
                cmd.current_dir(&client_dir).args(["-c", link_cmd]);
                cmd
            },
            &format!("execute verbatim link command in unicode dir ({kind})"),
        );
        let run = run_ok(
            {
                let mut cmd = Command::new(client_dir.join("client"));
                cmd.current_dir(&client_dir);
                cmd
            },
            &format!("run unicode host client ({kind})"),
        );
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "uni_ok:37");
    }
}

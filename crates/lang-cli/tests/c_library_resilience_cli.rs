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

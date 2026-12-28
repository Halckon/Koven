//! End-to-end edge-case tests for C ABI library builds:
//! - Verbatim execution of `kovenc` stdout `link:` instructions (static + shared) with `--flag=value`
//! - Malformed `--export`, missing manifest, malformed project selectors, and missing input rejection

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

fn parse_stdout_field(stdout: &str, key: &str) -> String {
    let prefix = format!("{key}: ");
    stdout
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .map(str::trim)
        .unwrap_or_else(|| panic!("missing `{key}:` line in stdout:\n{stdout}"))
        .to_owned()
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
fn cli_emitted_stdout_link_instructions_compile_and_run_verbatim_for_static_and_shared() {
    let temp = TempDir::create("koven-c-edge-link");
    let src = temp.path().join("arith.ko");
    fs::write(
        &src,
        r#"fun scale_add(a: Int, b: Int): Int {
    return a * 3 + b
}

fun sum_u64(x: ULong, y: ULong): ULong {
    return x + y
}
"#,
    )
    .expect("write arith.ko");

    for (kind, lib_name, out_subdir) in [
        ("static", "edge_static", "dist_static"),
        ("shared", "edge_shared", "dist_shared"),
    ] {
        let out_dir = temp.path().join(out_subdir);
        let build = run_ok(
            {
                let mut cmd = kovenc();
                cmd.arg("build")
                    .arg(&src)
                    .arg(format!("--lib-kind={kind}"))
                    .arg(format!("--lib-name={lib_name}"))
                    .arg(format!("--export=scale_add:{lib_name}_scale_add"))
                    .arg(format!("--export=sum_u64:{lib_name}_sum_u64"))
                    .arg(format!("--out-dir={}", out_dir.display()));
                cmd
            },
            &format!("kovenc build --lib-kind={kind}"),
        );

        let stdout = String::from_utf8(build.stdout).expect("utf-8 stdout");
        let artifact = PathBuf::from(parse_stdout_field(&stdout, "artifact"));
        let header = PathBuf::from(parse_stdout_field(&stdout, "header"));
        let link_cmd = parse_stdout_field(&stdout, "link");
        assert!(
            artifact.is_file(),
            "artifact must exist: {}",
            artifact.display()
        );
        assert!(header.is_file(), "header must exist: {}", header.display());

        let client_dir = temp.path().join(format!("client_{kind}"));
        fs::create_dir_all(&client_dir).expect("create client dir");
        fs::write(
            client_dir.join("client.c"),
            format!(
                r#"#include <inttypes.h>
#include <stdio.h>
#include "{lib_name}.h"

int main(void) {{
    int32_t s = {lib_name}_scale_add(14, 5);
    uint64_t u = {lib_name}_sum_u64(UINT64_C(4000000000), UINT64_C(294967296));
    if (s != 47 || u != UINT64_C(4294967296)) {{
        return 1;
    }}
    printf("%" PRId32 ":%" PRIu64 "\n", s, u);
    return 0;
}}
"#
            ),
        )
        .expect("write client.c");

        run_ok(
            {
                let mut cmd = Command::new("/bin/sh");
                cmd.current_dir(&client_dir).args(["-c", &link_cmd]);
                cmd
            },
            &format!("verbatim link command for {kind}: {link_cmd}"),
        );

        let run = run_ok(
            {
                let mut cmd = Command::new(client_dir.join("client"));
                cmd.current_dir(&client_dir);
                cmd
            },
            &format!("run client for {kind}"),
        );
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "47:4294967296");
    }
}

#[test]
fn cli_rejects_malformed_exports_missing_manifest_and_missing_input_cleanly() {
    let temp = TempDir::create("koven-c-edge-reject");
    let src = temp.path().join("ok.ko");
    fs::write(&src, "fun f(x: Int): Int { return x }\n").expect("write ok.ko");

    let project_dir = temp.path().join("proj");
    fs::create_dir_all(project_dir.join("src/api")).expect("create project src");
    fs::write(
        project_dir.join("project.toml"),
        "name = \"edge_proj\"\nsource_roots = [\"src\"]\n",
    )
    .expect("write project.toml");
    fs::write(
        project_dir.join("src/api/ops.ko"),
        "package api\n\nfun f(x: Int): Int { return x }\n",
    )
    .expect("write ops.ko");

    let dist = temp.path().join("dist_should_stay_empty");

    let cases: Vec<(&str, Vec<String>, &str)> = vec![
        (
            "trailing colon export",
            vec![
                "build".into(),
                src.display().to_string(),
                "--lib-kind=static".into(),
                "--lib-name=bad1".into(),
                "--export=f:".into(),
                format!("--out-dir={}", dist.display()),
            ],
            "invalid --export",
        ),
        (
            "leading colon export",
            vec![
                "build".into(),
                src.display().to_string(),
                "--lib-kind=static".into(),
                "--lib-name=bad2".into(),
                "--export=:c_f".into(),
                format!("--out-dir={}", dist.display()),
            ],
            "invalid --export",
        ),
        (
            "empty space-separated export",
            vec![
                "build".into(),
                src.display().to_string(),
                "--lib-kind".into(),
                "static".into(),
                "--lib-name".into(),
                "bad3".into(),
                "--export".into(),
                String::new(),
                "--out-dir".into(),
                dist.display().to_string(),
            ],
            "empty --export value",
        ),
        (
            "empty inline export",
            vec![
                "build".into(),
                src.display().to_string(),
                "--lib-kind=static".into(),
                "--lib-name=bad4".into(),
                "--export=".into(),
                format!("--out-dir={}", dist.display()),
            ],
            "missing value for `--export`",
        ),
        (
            "missing input source or project",
            vec![
                "build".into(),
                "--lib-kind=static".into(),
                "--lib-name=bad5".into(),
                "--export=f".into(),
                format!("--out-dir={}", dist.display()),
            ],
            "usage:",
        ),
        (
            "missing project manifest file",
            vec![
                "build".into(),
                format!(
                    "--project={}",
                    temp.path().join("does_not_exist.toml").display()
                ),
                "--lib-kind=static".into(),
                "--lib-name=bad6".into(),
                "--export=api.f:c_f".into(),
                format!("--out-dir={}", dist.display()),
            ],
            "error:",
        ),
        (
            "malformed project selector double dot",
            vec![
                "build".into(),
                format!("--project={}", project_dir.join("project.toml").display()),
                "--lib-kind=static".into(),
                "--lib-name=bad7".into(),
                "--export=api..f:c_f".into(),
                format!("--out-dir={}", dist.display()),
            ],
            "error:",
        ),
        (
            "malformed project selector leading dot",
            vec![
                "build".into(),
                format!("--project={}", project_dir.join("project.toml").display()),
                "--lib-kind=static".into(),
                "--lib-name=bad8".into(),
                "--export=.f:c_f".into(),
                format!("--out-dir={}", dist.display()),
            ],
            "error:",
        ),
    ];

    for (label, args, expected_stderr) in cases {
        let out = kovenc().args(&args).output().expect("spawn kovenc");
        assert_eq!(
            out.status.code(),
            Some(2),
            "case `{label}` expected exit 2, got {:?}\nstdout:\n{}\nstderr:\n{}",
            out.status.code(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(expected_stderr),
            "case `{label}` stderr missing `{expected_stderr}`:\n{stderr}"
        );
    }

    assert!(
        !dist.exists(),
        "rejected invocations must not create output directory `{}`",
        dist.display()
    );
}

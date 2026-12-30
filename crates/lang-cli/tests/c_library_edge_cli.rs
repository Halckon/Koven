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
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"edge_proj\"\nsource-roots = [\"src\"]\n",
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

#[test]
fn cli_project_library_exercises_bitwise_shifts_when_and_cross_package_calls() {
    let temp = TempDir::create("koven-c-edge-ctrlflow");
    let project_dir = temp.path().join("ctrl_proj");
    fs::create_dir_all(project_dir.join("src/bitops")).expect("create bitops dir");
    fs::create_dir_all(project_dir.join("src/api")).expect("create api dir");

    fs::write(
        project_dir.join("project.toml"),
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"ctrl_proj\"\nsource-roots = [\"src\"]\n",
    )
    .expect("write project.toml");

    fs::write(
        project_dir.join("src/bitops/ops.ko"),
        r#"package bitops

fun mix_u32(a: UInt, b: UInt): UInt {
    val left: UInt = a shl 4u
    val right: UInt = b shr 2u
    return (left xor right) or (a and b)
}

fun sum_range(limit: Int): Int {
    var i: Int = 0
    var acc: Int = 0
    while (i < limit) {
        acc = acc + i
        i = i + 1
    }
    return acc
}
"#,
    )
    .expect("write ops.ko");

    fs::write(
        project_dir.join("src/api/dispatch.ko"),
        r#"package api

import bitops.mix_u32
import bitops.sum_range

fun dispatch_op(op: Int, a: UInt, b: UInt): UInt {
    return when (op) {
        0 -> mix_u32(a, b)
        1 -> a + b
        2 -> a xor b
        else -> a and b
    }
}

fun triangular(n: Int): Int {
    return sum_range(n + 1)
}
"#,
    )
    .expect("write dispatch.ko");

    let manifest = project_dir.join("project.toml");
    for (kind, lib_name, out_subdir) in [
        ("static", "ctrl_static", "dist_static"),
        ("shared", "ctrl_shared", "dist_shared"),
    ] {
        let out_dir = temp.path().join(out_subdir);
        let build = run_ok(
            {
                let mut cmd = kovenc();
                cmd.arg("build")
                    .arg(format!("--project={}", manifest.display()))
                    .arg(format!("--lib-kind={kind}"))
                    .arg(format!("--lib-name={lib_name}"))
                    .arg(format!("--export=api.dispatch_op:{lib_name}_dispatch"))
                    .arg(format!("--export=api.triangular:{lib_name}_triangular"))
                    .arg(format!("--out-dir={}", out_dir.display()));
                cmd
            },
            &format!("kovenc build --project --lib-kind={kind}"),
        );

        let stdout = String::from_utf8(build.stdout).expect("utf-8 stdout");
        let link_cmd = parse_stdout_field(&stdout, "link");

        let client_dir = temp.path().join(format!("client_ctrl_{kind}"));
        fs::create_dir_all(&client_dir).expect("create client dir");
        fs::write(
            client_dir.join("client.c"),
            format!(
                r#"#include <stdint.h>
#include <stdio.h>
#include "{lib_name}.h"

int main(void) {{
    uint32_t r0 = {lib_name}_dispatch(0, 0x1234u, 0x00F0u);
    uint32_t r1 = {lib_name}_dispatch(1, 100u, 250u);
    uint32_t r2 = {lib_name}_dispatch(2, 0xFF00u, 0x0FF0u);
    uint32_t r3 = {lib_name}_dispatch(99, 0xFF00u, 0x0FF0u);
    int32_t t0 = {lib_name}_triangular(0);
    int32_t t10 = {lib_name}_triangular(10);
    int32_t t100 = {lib_name}_triangular(100);
    if (r0 != 0x1237Cu || r1 != 350u || r2 != 0xF0F0u || r3 != 0x0F00u) {{
        fprintf(stderr, "dispatch mismatch: %x %u %x %x\n", r0, r1, r2, r3);
        return 1;
    }}
    if (t0 != 0 || t10 != 55 || t100 != 5050) {{
        fprintf(stderr, "triangular mismatch: %d %d %d\n", t0, t10, t100);
        return 2;
    }}
    printf("ok\n");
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
            &format!("verbatim link command for ctrl {kind}"),
        );

        let run = run_ok(
            {
                let mut cmd = Command::new(client_dir.join("client"));
                cmd.current_dir(&client_dir);
                cmd
            },
            &format!("run ctrl client for {kind}"),
        );
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "ok");
    }
}

#[test]
fn cli_headers_pass_pedantic_c11_and_cpp17_double_and_multi_include_with_workspace_equals_flags() {
    let temp = TempDir::create("koven-c-edge-pedantic");

    // Library A: built via `--workspace <manifest> --member <name>` using `--flag=value` syntax.
    let ws_root = temp.path().join("ws");
    fs::create_dir_all(ws_root.join("alpha/src/alpha")).expect("create alpha dir");
    let ws_manifest = ws_root.join("project.toml");
    fs::write(
        &ws_manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[workspace]\nmembers = [\"alpha\"]\n",
    )
    .expect("write ws manifest");
    fs::write(
        ws_root.join("alpha/project.toml"),
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"alpha\"\nsource-roots = [\"src\"]\n",
    )
    .expect("write alpha manifest");
    fs::write(
        ws_root.join("alpha/src/alpha/Api.ko"),
        "package alpha\n\nfun inc(x: Int): Int { return x + 1 }\nfun ping(): Unit {}\n",
    )
    .expect("write alpha Api.ko");

    // Library B: single-file library included alongside Library A in the same C11/C++17 TU.
    let beta_src = temp.path().join("beta.ko");
    fs::write(&beta_src, "fun twice(x: Int): Int { return x * 2 }\n").expect("write beta.ko");

    let dist_a = temp.path().join("dist_alpha");
    let dist_b = temp.path().join("dist_beta");

    run_ok(
        {
            let mut cmd = kovenc();
            cmd.args([
                "build",
                "--workspace",
                ws_manifest.to_str().unwrap(),
                "--member",
                "alpha",
                "--lib-kind=static",
                "--lib-name=alpha_ws",
                "--export=alpha.inc:alpha_inc",
                "--export=alpha.ping:alpha_ping",
                &format!("--out-dir={}", dist_a.display()),
            ]);
            cmd
        },
        "workspace --member with --flag=value build",
    );

    run_ok(
        {
            let mut cmd = kovenc();
            cmd.args([
                "build",
                beta_src.to_str().unwrap(),
                "--lib-kind=static",
                "--lib-name=beta_single",
                "--export=twice:beta_twice",
                &format!("--out-dir={}", dist_b.display()),
            ]);
            cmd
        },
        "single-file beta build",
    );

    let header_a = fs::read_to_string(dist_a.join("alpha_ws.h")).expect("read alpha_ws.h");
    assert!(
        header_a.contains("#ifndef KOVEN_API"),
        "expected #ifndef KOVEN_API guard in header:\n{header_a}"
    );

    let host_c = temp.path().join("pedantic_host.c");
    fs::write(
        &host_c,
        r#"#include "alpha_ws.h"
#include "alpha_ws.h"
#include "beta_single.h"
#include "beta_single.h"
#include <stdio.h>

int main(void) {
    alpha_ping();
    int32_t v = beta_twice(alpha_inc(20));
    if (v != 42) {
        return 1;
    }
    printf("pedantic:%d\n", v);
    return 0;
}
"#,
    )
    .expect("write pedantic_host.c");

    // 1. Strict C11 (-Wpedantic -Wstrict-prototypes -Werror)
    let exe_c11 = temp.path().join("pedantic_c11");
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
                dist_a.to_str().unwrap(),
                "-I",
                dist_b.to_str().unwrap(),
                host_c.to_str().unwrap(),
                dist_a.join("libalpha_ws.a").to_str().unwrap(),
                dist_b.join("libbeta_single.a").to_str().unwrap(),
                "-o",
                exe_c11.to_str().unwrap(),
            ]);
            cmd
        },
        "compile strict C11 pedantic multi-header host",
    );
    let out_c11 = run_ok(Command::new(&exe_c11), "run strict C11 host");
    assert_eq!(
        String::from_utf8_lossy(&out_c11.stdout).trim(),
        "pedantic:42"
    );

    // 2. Strict C11 with caller-supplied -DKOVEN_API= override
    let exe_override = temp.path().join("pedantic_override");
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
                "-DKOVEN_API=",
                "-I",
                dist_a.to_str().unwrap(),
                "-I",
                dist_b.to_str().unwrap(),
                host_c.to_str().unwrap(),
                dist_a.join("libalpha_ws.a").to_str().unwrap(),
                dist_b.join("libbeta_single.a").to_str().unwrap(),
                "-o",
                exe_override.to_str().unwrap(),
            ]);
            cmd
        },
        "compile strict C11 with -DKOVEN_API= override",
    );
    let out_override = run_ok(Command::new(&exe_override), "run override host");
    assert_eq!(
        String::from_utf8_lossy(&out_override.stdout).trim(),
        "pedantic:42"
    );

    // 3. Strict C++17 (-Wpedantic -Werror)
    let host_cpp = temp.path().join("pedantic_host.cpp");
    fs::write(
        &host_cpp,
        r#"#include "alpha_ws.h"
#include "alpha_ws.h"
#include "beta_single.h"
#include "beta_single.h"
#include <cstdio>

int main() {
    alpha_ping();
    int32_t v = beta_twice(alpha_inc(20));
    if (v != 42) {
        return 1;
    }
    std::printf("pedantic_cpp:%d\n", v);
    return 0;
}
"#,
    )
    .expect("write pedantic_host.cpp");

    let exe_cpp17 = temp.path().join("pedantic_cpp17");
    run_ok(
        {
            let mut cmd = Command::new("c++");
            cmd.args([
                "-std=c++17",
                "-O0",
                "-fno-lto",
                "-Wall",
                "-Wextra",
                "-Wpedantic",
                "-Werror",
                "-I",
                dist_a.to_str().unwrap(),
                "-I",
                dist_b.to_str().unwrap(),
                host_cpp.to_str().unwrap(),
                dist_a.join("libalpha_ws.a").to_str().unwrap(),
                dist_b.join("libbeta_single.a").to_str().unwrap(),
                "-o",
                exe_cpp17.to_str().unwrap(),
            ]);
            cmd
        },
        "compile strict C++17 pedantic multi-header host",
    );
    let out_cpp17 = run_ok(Command::new(&exe_cpp17), "run strict C++17 host");
    assert_eq!(
        String::from_utf8_lossy(&out_cpp17.stdout).trim(),
        "pedantic_cpp:42"
    );
}

#[test]
fn cli_workspace_equals_syntax_numeric_lib_name_and_workspace_edge_rejections() {
    let temp = TempDir::create("koven-c-edge-wseq");
    let ws_root = temp.path().join("ws");
    fs::create_dir_all(ws_root.join("geom/src/geom")).expect("create geom dir");
    let ws_manifest = ws_root.join("project.toml");
    fs::write(
        &ws_manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[workspace]\nmembers = [\"geom\"]\n",
    )
    .expect("write ws manifest");
    fs::write(
        ws_root.join("geom/project.toml"),
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"geom\"\nsource-roots = [\"src\"]\n",
    )
    .expect("write geom manifest");
    fs::write(
        ws_root.join("geom/src/geom/Vec2.ko"),
        r#"package geom

private fun hidden_sq(v: Int): Int {
    return v * v
}

fun dot2(x1: Int, y1: Int, x2: Int, y2: Int): Int {
    return x1 * x2 + y1 * y2
}

fun norm2_sq(x: Int, y: Int): Int {
    return hidden_sq(x) + hidden_sq(y)
}
"#,
    )
    .expect("write Vec2.ko");

    // 1. Build both static & shared using full `--workspace=<manifest> --member=<name>` equals syntax
    //    and a numeric-leading `--lib-name=2d_math` (validates KOVEN_2D_MATH_H guard under -Wpedantic).
    for (kind, out_subdir) in [("static", "dist_static"), ("shared", "dist_shared")] {
        let out_dir = temp.path().join(out_subdir);
        let build = run_ok(
            {
                let mut cmd = kovenc();
                cmd.args([
                    "build",
                    &format!("--workspace={}", ws_manifest.display()),
                    "--member=geom",
                    &format!("--lib-kind={kind}"),
                    "--lib-name=2d_math",
                    "--export=geom.dot2:vec2_dot",
                    "--export=geom.norm2_sq:vec2_norm_sq",
                    &format!("--out-dir={}", out_dir.display()),
                ]);
                cmd
            },
            &format!("--workspace= --member= --lib-kind={kind}"),
        );

        let header = fs::read_to_string(out_dir.join("2d_math.h")).expect("read 2d_math.h");
        assert!(
            header.contains("#ifndef KOVEN_2D_MATH_"),
            "numeric-leading lib name must sanitize to KOVEN_2D_MATH_<HASH>_H:\n{header}"
        );

        let stdout = String::from_utf8(build.stdout).expect("utf-8 stdout");
        let link_cmd = parse_stdout_field(&stdout, "link");
        let client_dir = temp.path().join(format!("client_wseq_{kind}"));
        fs::create_dir_all(&client_dir).expect("create client dir");
        fs::write(
            client_dir.join("client.c"),
            r#"#include "2d_math.h"
#include <stdio.h>

int main(void) {
    int32_t d = vec2_dot(3, 4, 5, -2);
    int32_t n = vec2_norm_sq(3, 4);
    if (d != 7 || n != 25) {
        return 1;
    }
    printf("wseq:%d:%d\n", d, n);
    return 0;
}
"#,
        )
        .expect("write client.c");

        run_ok(
            {
                let mut cmd = Command::new("/bin/sh");
                cmd.current_dir(&client_dir).args(["-c", &link_cmd]);
                cmd
            },
            &format!("verbatim link for 2d_math {kind}"),
        );
        let run = run_ok(
            {
                let mut cmd = Command::new(client_dir.join("client"));
                cmd.current_dir(&client_dir);
                cmd
            },
            &format!("run 2d_math client {kind}"),
        );
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "wseq:7:25");
    }

    // 2. Workspace edge rejections: missing --member, empty --member=, empty --workspace=, private export.
    let bad_dist = temp.path().join("dist_must_not_exist");
    let bad_cases: Vec<(&str, Vec<String>, &str)> = vec![
        (
            "missing --member",
            vec![
                "build".into(),
                format!("--workspace={}", ws_manifest.display()),
                "--lib-kind=static".into(),
                "--lib-name=fail1".into(),
                "--export=geom.dot2:vec2_dot".into(),
                format!("--out-dir={}", bad_dist.display()),
            ],
            "error:",
        ),
        (
            "empty --member=",
            vec![
                "build".into(),
                format!("--workspace={}", ws_manifest.display()),
                "--member=".into(),
                "--lib-kind=static".into(),
                "--lib-name=fail2".into(),
                "--export=geom.dot2:vec2_dot".into(),
                format!("--out-dir={}", bad_dist.display()),
            ],
            "error:",
        ),
        (
            "empty --workspace=",
            vec![
                "build".into(),
                "--workspace=".into(),
                "--member=geom".into(),
                "--lib-kind=static".into(),
                "--lib-name=fail3".into(),
                "--export=geom.dot2:vec2_dot".into(),
                format!("--out-dir={}", bad_dist.display()),
            ],
            "error:",
        ),
        (
            "private workspace member export",
            vec![
                "build".into(),
                format!("--workspace={}", ws_manifest.display()),
                "--member=geom".into(),
                "--lib-kind=static".into(),
                "--lib-name=fail4".into(),
                "--export=geom.hidden_sq:vec2_hidden".into(),
                format!("--out-dir={}", bad_dist.display()),
            ],
            "private",
        ),
    ];

    for (label, args, expected_stderr) in bad_cases {
        let out = kovenc().args(&args).output().expect("spawn kovenc");
        assert!(
            !out.status.success(),
            "case `{label}` must fail, got exit {:?}",
            out.status.code()
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(expected_stderr),
            "case `{label}` stderr missing `{expected_stderr}`:\n{stderr}"
        );
    }

    assert!(
        !bad_dist.exists(),
        "rejected workspace builds must not create `{}`",
        bad_dist.display()
    );
}

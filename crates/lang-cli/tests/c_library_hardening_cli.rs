//! End-to-end hardening tests for C ABI library builds:
//! - Paths with spaces (source, output dir, client dir) + verbatim `link:` execution
//! - Recursive & mutually recursive Koven functions, zero-arg exports, and narrow signed checks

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
fn cli_builds_and_links_verbatim_when_source_and_out_dir_paths_contain_spaces() {
    let temp = TempDir::create("koven-c-hardening-spaces");
    let src_dir = temp.path().join("dir with spaces");
    fs::create_dir_all(&src_dir).expect("create source dir with spaces");
    let src = src_dir.join("my lib.ko");
    fs::write(
        &src,
        r#"fun weighted_sum(a: Int, b: Int): Int {
    return a * 7 + b * 3
}
"#,
    )
    .expect("write my lib.ko");

    for (kind, lib_name, out_subdir, client_subdir) in [
        (
            "static",
            "space_static",
            "out dir with spaces/dist static v1",
            "client dir with spaces/run static",
        ),
        (
            "shared",
            "space_shared",
            "out dir with spaces/dist shared v2",
            "client dir with spaces/run shared",
        ),
    ] {
        let out_dir = temp.path().join(out_subdir);
        let build = run_ok(
            {
                let mut cmd = kovenc();
                cmd.arg("build")
                    .arg(&src)
                    .arg(format!("--lib-kind={kind}"))
                    .arg(format!("--lib-name={lib_name}"))
                    .arg(format!("--export=weighted_sum:{lib_name}_wsum"))
                    .arg("--out-dir")
                    .arg(&out_dir);
                cmd
            },
            &format!("kovenc build with spaced paths ({kind})"),
        );

        let stdout = String::from_utf8(build.stdout).expect("utf-8 stdout");
        let artifact = PathBuf::from(parse_stdout_field(&stdout, "artifact"));
        let header = PathBuf::from(parse_stdout_field(&stdout, "header"));
        let link_cmd = parse_stdout_field(&stdout, "link");
        assert!(artifact.is_file(), "missing {}", artifact.display());
        assert!(header.is_file(), "missing {}", header.display());
        assert!(
            link_cmd.contains(&format!("'-I{}'", out_dir.display())),
            "expected shell-quoted -I flag in link_cmd:\n{link_cmd}"
        );

        let client_dir = temp.path().join(client_subdir);
        fs::create_dir_all(&client_dir).expect("create client dir with spaces");
        fs::write(
            client_dir.join("client.c"),
            format!(
                r#"#include "{lib_name}.h"
#include <stdio.h>

int main(void) {{
    int32_t v = {lib_name}_wsum(5, 4);
    if (v != 47) {{
        return 1;
    }}
    printf("spaced:%d\n", v);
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
            &format!("verbatim spaced link command ({kind}): {link_cmd}"),
        );

        let run = run_ok(
            {
                let mut cmd = Command::new(client_dir.join("client"));
                cmd.current_dir(&client_dir);
                cmd
            },
            &format!("run spaced client ({kind})"),
        );
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "spaced:47");
    }
}

#[test]
fn cli_handles_recursive_gcd_mutual_recursion_zero_arg_exports_and_narrow_signed_checks() {
    let temp = TempDir::create("koven-c-hardening-rec");
    let src = temp.path().join("algos.ko");
    fs::write(
        &src,
        r#"fun gcd(a: Int, b: Int): Int {
    if (b == 0) {
        return a
    }
    return gcd(b, a % b)
}

fun is_even(n: Int): Int {
    if (n == 0) {
        return 1
    }
    return is_odd(n - 1)
}

fun is_odd(n: Int): Int {
    if (n == 0) {
        return 0
    }
    return is_even(n - 1)
}

fun magic_i32(): Int {
    return 1337
}

fun magic_u64(): ULong {
    return 9007199254740993uL
}

fun noop_unit(): Unit {}

fun is_neg_i8(x: Byte): Int {
    if (x < 0) {
        return 1
    }
    return 0
}

fun is_neg_i16(x: Short): Int {
    if (x < 0) {
        return 1
    }
    return 0
}
"#,
    )
    .expect("write algos.ko");

    let dist = temp.path().join("dist");
    let exports = [
        "--export=gcd:algo_gcd",
        "--export=is_even:algo_is_even",
        "--export=is_odd:algo_is_odd",
        "--export=magic_i32:algo_magic_i32",
        "--export=magic_u64:algo_magic_u64",
        "--export=noop_unit:algo_noop_unit",
        "--export=is_neg_i8:algo_is_neg_i8",
        "--export=is_neg_i16:algo_is_neg_i16",
    ];

    for kind in ["static", "shared"] {
        run_ok(
            {
                let mut cmd = kovenc();
                cmd.arg("build")
                    .arg(&src)
                    .arg(format!("--lib-kind={kind}"))
                    .arg("--lib-name=algos")
                    .args(exports)
                    .arg(format!("--out-dir={}", dist.display()));
                cmd
            },
            &format!("build algos ({kind})"),
        );
    }

    let client_c = temp.path().join("algos_client.c");
    fs::write(
        &client_c,
        r#"#include "algos.h"
#include <stdint.h>
#include <stdio.h>

int main(void) {
    algo_noop_unit();
    if (algo_gcd(1071, 462) != 21) return 1;
    if (algo_gcd(48, 0) != 48) return 2;
    if (algo_is_even(14) != 1 || algo_is_even(15) != 0) return 3;
    if (algo_is_odd(15) != 1 || algo_is_odd(14) != 0) return 4;
    if (algo_magic_i32() != 1337) return 5;
    if (algo_magic_u64() != UINT64_C(9007199254740993)) return 6;
    if (algo_is_neg_i8(INT8_MIN) != 1 || algo_is_neg_i8(-1) != 1) return 7;
    if (algo_is_neg_i8(0) != 0 || algo_is_neg_i8(INT8_MAX) != 0) return 8;
    if (algo_is_neg_i16(INT16_MIN) != 1 || algo_is_neg_i16(-1) != 1) return 9;
    if (algo_is_neg_i16(0) != 0 || algo_is_neg_i16(INT16_MAX) != 0) return 10;
    printf("algos ok\n");
    return 0;
}
"#,
    )
    .expect("write algos_client.c");

    let dist_str = dist.to_str().unwrap();

    // Static strict C11 (-Wpedantic -Wstrict-prototypes -Werror)
    let static_exe = temp.path().join("algos_static");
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
                dist_str,
            ])
            .arg(&client_c)
            .arg(dist.join("libalgos.a"))
            .arg("-o")
            .arg(&static_exe);
            cmd
        },
        "compile algos static client",
    );
    let out_s = run_ok(Command::new(&static_exe), "run algos static");
    assert_eq!(String::from_utf8_lossy(&out_s.stdout).trim(), "algos ok");

    // Shared strict C11 (-Wpedantic -Wstrict-prototypes -Werror)
    let shared_exe = temp.path().join("algos_shared");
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
                dist_str,
            ])
            .arg(&client_c)
            .arg("-L")
            .arg(dist_str)
            .arg(format!("-Wl,-rpath,{dist_str}"))
            .arg("-lalgos")
            .arg("-o")
            .arg(&shared_exe);
            cmd
        },
        "compile algos shared client",
    );
    let out_d = run_ok(Command::new(&shared_exe), "run algos shared");
    assert_eq!(String::from_utf8_lossy(&out_d.stdout).trim(), "algos ok");
}

fn defined_global_symbol_names(artifact: &Path) -> Vec<String> {
    let out = run_ok(
        {
            let mut cmd = Command::new("nm");
            cmd.args(["-gU"]).arg(artifact);
            cmd
        },
        &format!("nm -gU {}", artifact.display()),
    );
    let mut syms: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.ends_with(':') {
                return None;
            }
            trimmed.split_whitespace().last().map(str::to_owned)
        })
        .collect();
    syms.sort();
    syms.dedup();
    syms
}

#[test]
fn cli_repeated_builds_produce_identical_headers_and_exported_symbol_tables() {
    let temp = TempDir::create("koven-c-hardening-repro");
    let proj_dir = temp.path().join("repro_proj");
    fs::create_dir_all(proj_dir.join("src/math")).expect("create src/math");
    let manifest = proj_dir.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"repro_proj\"\nsource-roots = [\"src\"]\n",
    )
    .expect("write project.toml");
    fs::write(
        proj_dir.join("src/math/Ops.ko"),
        r#"package math

private fun secret_scale(x: Int): Int {
    return x * 11
}

fun combine(a: Int, b: Int): Int {
    return secret_scale(a) + b
}

fun delta_u64(a: ULong, b: ULong): ULong {
    return a - b
}
"#,
    )
    .expect("write Ops.ko");

    let dist_a = temp.path().join("dist_a");
    let dist_b = temp.path().join("dist_b");

    for dist in [&dist_a, &dist_b] {
        for kind in ["static", "shared"] {
            run_ok(
                {
                    let mut cmd = kovenc();
                    cmd.args([
                        "build",
                        &format!("--project={}", manifest.display()),
                        &format!("--lib-kind={kind}"),
                        "--lib-name=repro_koven",
                        "--export=math.combine:repro_combine",
                        "--export=math.delta_u64:repro_delta_u64",
                        &format!("--out-dir={}", dist.display()),
                    ]);
                    cmd
                },
                &format!("repro build {kind} into {}", dist.display()),
            );
        }
    }

    // 1. Byte-for-byte identical public headers.
    let header_a = fs::read(dist_a.join("repro_koven.h")).expect("read dist_a header");
    let header_b = fs::read(dist_b.join("repro_koven.h")).expect("read dist_b header");
    assert_eq!(
        header_a, header_b,
        "generated headers must be deterministic"
    );

    // 2. Identical exported global symbol tables for both static and shared artifacts.
    let shared_name = if cfg!(target_os = "macos") {
        "librepro_koven.dylib"
    } else {
        "librepro_koven.so"
    };
    let expected_prefix = if cfg!(target_os = "macos") { "_" } else { "" };
    let expected_syms = vec![
        format!("{expected_prefix}repro_combine"),
        format!("{expected_prefix}repro_delta_u64"),
    ];

    for file_name in ["librepro_koven.a", shared_name] {
        let syms_a = defined_global_symbol_names(&dist_a.join(file_name));
        let syms_b = defined_global_symbol_names(&dist_b.join(file_name));
        assert_eq!(
            syms_a, syms_b,
            "exported global symbols diverged across repeated builds of {file_name}"
        );
        for expected in &expected_syms {
            assert!(
                syms_a.contains(expected),
                "{file_name} missing expected symbol `{expected}` in {syms_a:?}"
            );
        }
        assert!(
            !syms_a.iter().any(|s| s.contains("secret_scale")),
            "{file_name} leaked private helper in {syms_a:?}"
        );
        assert!(
            !syms_a.iter().any(|s| s == "main" || s == "_main"),
            "{file_name} unexpectedly exported main in {syms_a:?}"
        );
    }

    // 3. Deterministic @rpath install_name on macOS shared libraries.
    if cfg!(target_os = "macos") {
        for dist in [&dist_a, &dist_b] {
            let otool = run_ok(
                {
                    let mut cmd = Command::new("otool");
                    cmd.args(["-D"]).arg(dist.join(shared_name));
                    cmd
                },
                "otool -D",
            );
            let out_str = String::from_utf8_lossy(&otool.stdout);
            assert!(
                out_str
                    .lines()
                    .any(|line| line.trim() == format!("@rpath/{shared_name}")),
                "expected @rpath/{shared_name} in otool -D output:\n{out_str}"
            );
        }
    }
}

//! End-to-end regression tests for PR #1010 independent review findings:
//! - P1 #1: Concurrent same-name builds serialize commits and never interleave header/artifact versions
//! - P1 #2: Custom `--header-name exports.lst` / `exports.map` on shared libraries are not overwritten
//!   by linker export control files and compile cleanly in C11 and C++17
//! - P2 #3: `<stdint.h>` typedefs and macros (e.g. `intmax_t`, `INT32_MAX`, `UINT64_C`, `SIZE_MAX`)
//!   are rejected early before compilation
//! - P2 #4: `foo-bar` and `foo_bar` produce distinct header guards and co-include in the same TU

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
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
fn cli_concurrent_same_name_builds_never_interleave_header_and_artifact() {
    let temp = TempDir::create("koven-c-rev-concurrent-same");
    let src_v1 = temp.path().join("v1.ko");
    let src_v2 = temp.path().join("v2.ko");
    fs::write(&src_v1, "fun ver_one(x: Int): Int { return x + 100 }\n").expect("write v1.ko");
    fs::write(&src_v2, "fun ver_two(x: Int): Int { return x + 200 }\n").expect("write v2.ko");
    let dist = temp.path().join("dist");
    fs::create_dir_all(&dist).expect("create dist");

    for kind in ["static", "shared"] {
        let child_v1 = kovenc()
            .args([
                "build",
                src_v1.to_str().unwrap(),
                "--lib-kind",
                kind,
                "--lib-name=same_lib",
                "--export=ver_one:same_v1",
                &format!("--out-dir={}", dist.display()),
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn v1 build");
        let child_v2 = kovenc()
            .args([
                "build",
                src_v2.to_str().unwrap(),
                "--lib-kind",
                kind,
                "--lib-name=same_lib",
                "--export=ver_two:same_v2",
                &format!("--out-dir={}", dist.display()),
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn v2 build");

        let out_v1 = child_v1.wait_with_output().expect("wait v1");
        let out_v2 = child_v2.wait_with_output().expect("wait v2");
        assert!(
            out_v1.status.success(),
            "v1 ({kind}) failed:\n{}",
            String::from_utf8_lossy(&out_v1.stderr)
        );
        assert!(
            out_v2.status.success(),
            "v2 ({kind}) failed:\n{}",
            String::from_utf8_lossy(&out_v2.stderr)
        );

        // Verify the committed header and committed library belong to the exact same version.
        let header = fs::read_to_string(dist.join("same_lib.h")).expect("read same_lib.h");
        let (call_expr, expected_val) = if header.contains("same_v1(") {
            assert!(
                !header.contains("same_v2("),
                "corrupted mixed header:\n{header}"
            );
            ("same_v1(5)", 105)
        } else {
            assert!(
                header.contains("same_v2("),
                "unexpected header contents:\n{header}"
            );
            ("same_v2(5)", 205)
        };

        let host_c = temp.path().join(format!("host_{kind}.c"));
        let exe = temp.path().join(format!("host_{kind}"));
        fs::write(
            &host_c,
            format!(
                "#include \"same_lib.h\"\n#include <stdio.h>\nint main(void) {{ int32_t v = {call_expr}; if (v != {expected_val}) return 1; printf(\"consistent:%d\\n\", v); return 0; }}\n"
            ),
        )
        .expect("write host.c");

        let mut cc = Command::new("cc");
        cc.args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Wpedantic",
            "-Werror",
            "-I",
            dist.to_str().unwrap(),
            host_c.to_str().unwrap(),
        ]);
        if kind == "static" {
            cc.arg(dist.join("libsame_lib.a"));
        } else {
            cc.args([
                "-L",
                dist.to_str().unwrap(),
                &format!("-Wl,-rpath,{}", dist.display()),
                "-lsame_lib",
            ]);
        }
        cc.arg("-o").arg(&exe);
        run_ok(cc, &format!("link consistent {kind} host"));
        let run = run_ok(Command::new(&exe), &format!("run consistent {kind} host"));
        assert_eq!(
            String::from_utf8_lossy(&run.stdout).trim(),
            format!("consistent:{expected_val}")
        );
    }

    let leftovers: Vec<_> = fs::read_dir(&dist)
        .expect("read dist")
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with(".koven-stage-"))
        .collect();
    assert!(leftovers.is_empty(), "leftover stage dirs: {leftovers:?}");
}

#[test]
fn cli_shared_library_with_exports_lst_and_exports_map_header_names_compiles_in_c11_and_cpp17() {
    let temp = TempDir::create("koven-c-rev-control-headers");
    let src = temp.path().join("api.ko");
    fs::write(&src, "fun tri(x: Int): Int { return x * 3 }\n").expect("write api.ko");

    for (header_name, lib_name) in [
        ("exports.lst", "hdr_lst"),
        ("exports.map", "hdr_map"),
        ("control", "hdr_ctrl"),
        ("backup", "hdr_bak"),
    ] {
        let dist = temp.path().join(format!("dist_{lib_name}"));
        run_ok(
            {
                let mut cmd = kovenc();
                cmd.args([
                    "build",
                    src.to_str().unwrap(),
                    "--lib-kind=shared",
                    &format!("--lib-name={lib_name}"),
                    &format!("--header-name={header_name}"),
                    &format!("--export=tri:{lib_name}_tri"),
                    &format!("--out-dir={}", dist.display()),
                ]);
                cmd
            },
            &format!("build shared library with --header-name={header_name}"),
        );

        let delivered = fs::read_to_string(dist.join(header_name)).expect("read delivered header");
        assert!(
            delivered.contains("#ifndef KOVEN_")
                && delivered.contains("KOVEN_API")
                && delivered.contains(&format!("{lib_name}_tri(")),
            "delivered {header_name} was overwritten or malformed:\n{delivered}"
        );

        // Compile and run in strict C11
        let c_host = temp.path().join(format!("c_{lib_name}.c"));
        let c_exe = temp.path().join(format!("c_{lib_name}"));
        fs::write(
            &c_host,
            format!(
                "#include \"{header_name}\"\n#include <stdio.h>\nint main(void) {{ int32_t v = {lib_name}_tri(14); if (v != 42) return 1; printf(\"c11:%d\\n\", v); return 0; }}\n"
            ),
        )
        .expect("write C host");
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
                    c_host.to_str().unwrap(),
                    "-L",
                    dist.to_str().unwrap(),
                    &format!("-Wl,-rpath,{}", dist.display()),
                    &format!("-l{lib_name}"),
                    "-o",
                    c_exe.to_str().unwrap(),
                ]);
                cmd
            },
            &format!("compile C11 host including {header_name}"),
        );
        let c_out = run_ok(Command::new(&c_exe), "run C11 host");
        assert_eq!(String::from_utf8_lossy(&c_out.stdout).trim(), "c11:42");

        // Compile and run in strict C++17
        let cpp_host = temp.path().join(format!("cpp_{lib_name}.cpp"));
        let cpp_exe = temp.path().join(format!("cpp_{lib_name}"));
        fs::write(
            &cpp_host,
            format!(
                "#include \"{header_name}\"\n#include <cstdio>\nint main() {{ int32_t v = {lib_name}_tri(15); if (v != 45) return 1; std::printf(\"cpp17:%d\\n\", v); return 0; }}\n"
            ),
        )
        .expect("write C++ host");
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
                    dist.to_str().unwrap(),
                    cpp_host.to_str().unwrap(),
                    "-L",
                    dist.to_str().unwrap(),
                    &format!("-Wl,-rpath,{}", dist.display()),
                    &format!("-l{lib_name}"),
                    "-o",
                    cpp_exe.to_str().unwrap(),
                ]);
                cmd
            },
            &format!("compile C++17 host including {header_name}"),
        );
        let cpp_out = run_ok(Command::new(&cpp_exe), "run C++17 host");
        assert_eq!(String::from_utf8_lossy(&cpp_out.stdout).trim(), "cpp17:45");
    }
}

#[test]
fn cli_rejects_stdint_typedefs_and_macros_early_before_compilation() {
    let temp = TempDir::create("koven-c-rev-stdint");
    let src = temp.path().join("ok.ko");
    fs::write(&src, "fun f(x: Int): Int { return x }\n").expect("write ok.ko");
    let dist = temp.path().join("untouched_dist");

    for reserved in [
        "intmax_t",
        "uintmax_t",
        "int_least32_t",
        "uint_fast64_t",
        "INT32_MAX",
        "INT8_MIN",
        "UINT64_C",
        "INTMAX_C",
        "SIZE_MAX",
        "PTRDIFF_MIN",
        "NULL",
        "__GNUC__",
        "__clang__",
        "__cplusplus",
        "_LP64",
        "_STDINT_H",
    ] {
        let out = kovenc()
            .args([
                "build",
                src.to_str().unwrap(),
                "--lib-kind=static",
                "--lib-name=demo",
                "--export",
                &format!("f:{reserved}"),
                &format!("--out-dir={}", dist.display()),
            ])
            .output()
            .expect("spawn kovenc stdint reserved");
        assert_eq!(
            out.status.code(),
            Some(2),
            "reserved={reserved} must fail with exit 2"
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("conflicts with Koven runtime"),
            "reserved={reserved}, stderr:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert!(
        !dist.exists(),
        "rejected stdint names must not create output directory"
    );
}

#[test]
fn cli_coincludes_foo_dash_bar_and_foo_underscore_bar_headers_in_same_tu() {
    let temp = TempDir::create("koven-c-rev-distinct-guards");
    let src_dash = temp.path().join("dash.ko");
    let src_under = temp.path().join("under.ko");
    fs::write(&src_dash, "fun from_dash(x: Int): Int { return x + 10 }\n").expect("write dash.ko");
    fs::write(
        &src_under,
        "fun from_under(x: Int): Int { return x + 20 }\n",
    )
    .expect("write under.ko");
    let dist = temp.path().join("dist");

    run_ok(
        {
            let mut cmd = kovenc();
            cmd.args([
                "build",
                src_dash.to_str().unwrap(),
                "--lib-kind=static",
                "--lib-name=foo-bar",
                "--export=from_dash:dash_fn",
                &format!("--out-dir={}", dist.display()),
            ]);
            cmd
        },
        "build foo-bar",
    );
    run_ok(
        {
            let mut cmd = kovenc();
            cmd.args([
                "build",
                src_under.to_str().unwrap(),
                "--lib-kind=static",
                "--lib-name=foo_bar",
                "--export=from_under:under_fn",
                &format!("--out-dir={}", dist.display()),
            ]);
            cmd
        },
        "build foo_bar",
    );

    let h_dash = fs::read_to_string(dist.join("foo-bar.h")).expect("read foo-bar.h");
    let h_under = fs::read_to_string(dist.join("foo_bar.h")).expect("read foo_bar.h");
    let guard_dash = h_dash
        .lines()
        .find_map(|l| l.strip_prefix("#ifndef "))
        .expect("guard in foo-bar.h");
    let guard_under = h_under
        .lines()
        .find_map(|l| l.strip_prefix("#ifndef "))
        .expect("guard in foo_bar.h");
    assert_ne!(
        guard_dash, guard_under,
        "foo-bar and foo_bar must have distinct header guards"
    );

    // Co-include both headers in the exact same C11 and C++17 translation units.
    let c_host = temp.path().join("coinclude.c");
    let c_exe = temp.path().join("coinclude_c");
    fs::write(
        &c_host,
        "#include \"foo-bar.h\"\n#include \"foo_bar.h\"\n#include <stdio.h>\nint main(void) { int32_t v = dash_fn(5) + under_fn(7); if (v != 42) return 1; printf(\"c11_co:%d\\n\", v); return 0; }\n",
    )
    .expect("write coinclude.c");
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
                c_host.to_str().unwrap(),
                dist.join("libfoo-bar.a").to_str().unwrap(),
                dist.join("libfoo_bar.a").to_str().unwrap(),
                "-o",
                c_exe.to_str().unwrap(),
            ]);
            cmd
        },
        "compile C11 host co-including foo-bar.h and foo_bar.h",
    );
    let c_run = run_ok(Command::new(&c_exe), "run C11 co-include host");
    assert_eq!(String::from_utf8_lossy(&c_run.stdout).trim(), "c11_co:42");

    let cpp_host = temp.path().join("coinclude.cpp");
    let cpp_exe = temp.path().join("coinclude_cpp");
    fs::write(
        &cpp_host,
        "#include \"foo-bar.h\"\n#include \"foo_bar.h\"\n#include <cstdio>\nint main() { int32_t v = dash_fn(1) + under_fn(2); if (v != 33) return 1; std::printf(\"cpp17_co:%d\\n\", v); return 0; }\n",
    )
    .expect("write coinclude.cpp");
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
                dist.to_str().unwrap(),
                cpp_host.to_str().unwrap(),
                dist.join("libfoo-bar.a").to_str().unwrap(),
                dist.join("libfoo_bar.a").to_str().unwrap(),
                "-o",
                cpp_exe.to_str().unwrap(),
            ]);
            cmd
        },
        "compile C++17 host co-including foo-bar.h and foo_bar.h",
    );
    let cpp_run = run_ok(Command::new(&cpp_exe), "run C++17 co-include host");
    assert_eq!(
        String::from_utf8_lossy(&cpp_run.stdout).trim(),
        "cpp17_co:33"
    );
}

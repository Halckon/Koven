//! End-to-end CLI tests for multi-alias C exports, multi-project static library
//! co-linking under C11 & C++17, executable zero-regression, and non-function export rejections.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "koven-c-lib-multi-{label}-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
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

fn cc_path() -> &'static str {
    if Path::new("/usr/bin/cc").exists() {
        "/usr/bin/cc"
    } else {
        "cc"
    }
}

fn cxx_path() -> &'static str {
    if Path::new("/usr/bin/c++").exists() {
        "/usr/bin/c++"
    } else {
        "c++"
    }
}

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, content).expect("write file");
}

fn defined_global_text_symbols(binary: &Path) -> Vec<String> {
    let nm = Command::new("nm")
        .args(["-gU", binary.to_str().unwrap()])
        .output()
        .expect("run nm -gU");
    assert!(
        nm.status.success(),
        "nm -gU failed:\n{}",
        String::from_utf8_lossy(&nm.stderr)
    );
    let mut symbols: Vec<String> = String::from_utf8_lossy(&nm.stdout)
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let first = parts.next()?;
            let second = parts.next()?;
            let third = parts.next()?;
            if second == "T" || first == "T" {
                Some(third.trim_start_matches('_').to_owned())
            } else {
                None
            }
        })
        .collect();
    symbols.sort();
    symbols
}

#[test]
fn cli_exports_same_koven_function_under_multiple_c_aliases() {
    let temp = TempDir::new("multi-alias");
    let source = temp.path().join("alias.ko");
    let dist = temp.path().join("dist");
    write_file(&source, "fun compute(a: Int, b: Int): Int = a * 10 + b\n");

    for kind in ["static", "shared"] {
        let out = kovenc()
            .args([
                "build",
                source.to_str().unwrap(),
                "--lib-kind",
                kind,
                "--lib-name",
                "aliaslib",
                "--export",
                "compute:alias_compute_v1",
                "--export",
                "compute:alias_compute_v2",
                "--out-dir",
                dist.to_str().unwrap(),
            ])
            .output()
            .expect("run kovenc multi-alias build");
        assert!(
            out.status.success(),
            "multi-alias {kind} build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let archive = dist.join("libaliaslib.a");
    let shared = dist.join(if cfg!(target_os = "macos") {
        "libaliaslib.dylib"
    } else {
        "libaliaslib.so"
    });
    let header = fs::read_to_string(dist.join("aliaslib.h")).expect("read aliaslib.h");
    assert!(header.contains("KOVEN_API int32_t alias_compute_v1(int32_t arg0, int32_t arg1);"));
    assert!(header.contains("KOVEN_API int32_t alias_compute_v2(int32_t arg0, int32_t arg1);"));

    let expected = vec!["alias_compute_v1".to_owned(), "alias_compute_v2".to_owned()];
    assert_eq!(defined_global_text_symbols(&archive), expected);
    assert_eq!(defined_global_text_symbols(&shared), expected);

    let host_c = temp.path().join("alias_host.c");
    write_file(
        &host_c,
        r#"#include <stdio.h>
#include "aliaslib.h"

int main(void) {
    int32_t v1 = alias_compute_v1(4, 2);
    int32_t v2 = alias_compute_v2(4, 2);
    if (v1 != 42 || v2 != 42) {
        fprintf(stderr, "unexpected: v1=%d v2=%d\n", v1, v2);
        return 1;
    }
    printf("alias:%d:%d\n", v1, v2);
    return 0;
}
"#,
    );

    let exe_static = temp.path().join("alias_static");
    let cc_static = Command::new(cc_path())
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            dist.to_str().unwrap(),
            host_c.to_str().unwrap(),
            archive.to_str().unwrap(),
            "-o",
            exe_static.to_str().unwrap(),
        ])
        .output()
        .expect("link static alias host");
    assert!(
        cc_static.status.success(),
        "static alias link failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_static = Command::new(&exe_static).output().expect("run static");
    assert!(run_static.status.success());
    assert_eq!(String::from_utf8_lossy(&run_static.stdout), "alias:42:42\n");

    let exe_shared = temp.path().join("alias_shared");
    let rpath = format!("-Wl,-rpath,{}", dist.display());
    let cc_shared = Command::new(cc_path())
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            dist.to_str().unwrap(),
            host_c.to_str().unwrap(),
            "-L",
            dist.to_str().unwrap(),
            "-laliaslib",
            &rpath,
            "-o",
            exe_shared.to_str().unwrap(),
        ])
        .output()
        .expect("link shared alias host");
    assert!(
        cc_shared.status.success(),
        "shared alias link failed:\n{}",
        String::from_utf8_lossy(&cc_shared.stderr)
    );
    let run_shared = Command::new(&exe_shared).output().expect("run shared");
    assert!(run_shared.status.success());
    assert_eq!(String::from_utf8_lossy(&run_shared.stdout), "alias:42:42\n");
}

fn create_colink_project(root: &Path, name: &str, seed: i32, mult: i32) -> PathBuf {
    let manifest = root.join("project.toml");
    write_file(
        &manifest,
        &format!(
            "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"{name}\"\nsource-roots = [\"src\"]\n"
        ),
    );
    write_file(
        &root.join("src/common/Helper.ko"),
        &format!(
            "package common\n\nconst val SEED: Int = {seed}\n\nfun helper(x: Int): Int {{\n    return x + SEED\n}}\n"
        ),
    );
    write_file(
        &root.join("src/api/Entry.ko"),
        &format!(
            "package api\n\nimport common.helper\n\nfun eval(x: Int): Int {{\n    return helper(x) * {mult}\n}}\n"
        ),
    );
    manifest
}

#[test]
fn cli_colinks_two_independent_koven_projects_into_single_c11_and_cpp17_host() {
    let temp = TempDir::new("colink-projects");
    let alpha_manifest = create_colink_project(&temp.path().join("alpha"), "alpha", 10, 2);
    let beta_manifest = create_colink_project(&temp.path().join("beta"), "beta", 1000, 3);
    let dist = temp.path().join("dist");

    for (manifest, lib_name, export_sym) in [
        (&alpha_manifest, "alpha", "api.eval:alpha_eval"),
        (&beta_manifest, "beta", "api.eval:beta_eval"),
    ] {
        let out = kovenc()
            .args([
                "build",
                "--project",
                manifest.to_str().unwrap(),
                "--lib-kind",
                "static",
                "--lib-name",
                lib_name,
                "--export",
                export_sym,
                "--out-dir",
                dist.to_str().unwrap(),
            ])
            .output()
            .expect("build project static library");
        assert!(
            out.status.success(),
            "project {lib_name} build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let lib_alpha = dist.join("libalpha.a");
    let lib_beta = dist.join("libbeta.a");
    assert_eq!(defined_global_text_symbols(&lib_alpha), vec!["alpha_eval"]);
    assert_eq!(defined_global_text_symbols(&lib_beta), vec!["beta_eval"]);

    // 1. C11 host linking both independent project static libraries simultaneously.
    let host_c = temp.path().join("colink_host.c");
    write_file(
        &host_c,
        r#"#include <stdio.h>
#include "alpha.h"
#include "beta.h"

int main(void) {
    int32_t a = alpha_eval(5);
    int32_t b = beta_eval(5);
    if (a != 30 || b != 3015) {
        fprintf(stderr, "unexpected: a=%d b=%d\n", a, b);
        return 1;
    }
    printf("c11_colink:%d:%d\n", a, b);
    return 0;
}
"#,
    );
    let exe_c = temp.path().join("colink_c11");
    let cc = Command::new(cc_path())
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            dist.to_str().unwrap(),
            host_c.to_str().unwrap(),
            lib_alpha.to_str().unwrap(),
            lib_beta.to_str().unwrap(),
            "-o",
            exe_c.to_str().unwrap(),
        ])
        .output()
        .expect("compile C11 dual-project colink host");
    assert!(
        cc.status.success(),
        "C11 dual-project colink failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run_c = Command::new(&exe_c).output().expect("run C11 colink");
    assert!(run_c.status.success());
    assert_eq!(
        String::from_utf8_lossy(&run_c.stdout),
        "c11_colink:30:3015\n"
    );

    // 2. C++17 host linking both independent project static libraries simultaneously.
    let host_cpp = temp.path().join("colink_host.cpp");
    write_file(
        &host_cpp,
        r#"#include <iostream>
#include "alpha.h"
#include "beta.h"

int main() {
    int32_t a = alpha_eval(5);
    int32_t b = beta_eval(5);
    if (a != 30 || b != 3015) {
        std::cerr << "unexpected: a=" << a << " b=" << b << "\n";
        return 1;
    }
    std::cout << "cpp17_colink:" << a << ":" << b << "\n";
    return 0;
}
"#,
    );
    let exe_cpp = temp.path().join("colink_cpp17");
    let cxx = Command::new(cxx_path())
        .args([
            "-std=c++17",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            dist.to_str().unwrap(),
            host_cpp.to_str().unwrap(),
            lib_alpha.to_str().unwrap(),
            lib_beta.to_str().unwrap(),
            "-o",
            exe_cpp.to_str().unwrap(),
        ])
        .output()
        .expect("compile C++17 dual-project colink host");
    assert!(
        cxx.status.success(),
        "C++17 dual-project colink failed:\n{}",
        String::from_utf8_lossy(&cxx.stderr)
    );
    let run_cpp = Command::new(&exe_cpp).output().expect("run C++17 colink");
    assert!(run_cpp.status.success());
    assert_eq!(
        String::from_utf8_lossy(&run_cpp.stdout),
        "cpp17_colink:30:3015\n"
    );
}

#[test]
fn cli_executable_build_and_run_remain_unaffected_alongside_library_builds() {
    let temp = TempDir::new("exe-zero-regression");
    let source = temp.path().join("app.ko");
    write_file(
        &source,
        r#"fun add(a: Int, b: Int): Int = a + b

fun main(): Unit {
    val _sum = add(20, 22)
}
"#,
    );

    // 1. Standard single-file `kovenc build` and `kovenc run` continue to work.
    let exe = temp.path().join("app_exe");
    let built = kovenc()
        .args([
            "build",
            source.to_str().unwrap(),
            "-o",
            exe.to_str().unwrap(),
        ])
        .output()
        .expect("run kovenc build executable");
    assert!(
        built.status.success(),
        "single-file executable build failed:\n{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let ran_exe = Command::new(&exe).output().expect("run built executable");
    assert_eq!(ran_exe.status.code(), Some(0));

    let ran_direct = kovenc()
        .args(["run", source.to_str().unwrap()])
        .output()
        .expect("run kovenc run");
    assert_eq!(
        ran_direct.status.code(),
        Some(0),
        "kovenc run failed:\n{}",
        String::from_utf8_lossy(&ran_direct.stderr)
    );

    // 2. The same source file can also be built as a C library exporting `add` without leaking `main`.
    let lib_dist = temp.path().join("lib-dist");
    let lib_built = kovenc()
        .args([
            "build",
            source.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            "coexist",
            "--export",
            "add:coexist_add",
            "--out-dir",
            lib_dist.to_str().unwrap(),
        ])
        .output()
        .expect("build library from file that also defines main");
    assert!(
        lib_built.status.success(),
        "coexist library build failed:\n{}",
        String::from_utf8_lossy(&lib_built.stderr)
    );
    assert_eq!(
        defined_global_text_symbols(&lib_dist.join("libcoexist.a")),
        vec!["coexist_add"]
    );

    // 3. Project executable `kovenc build --project ... --entry ... -o ...` continues to work.
    let proj_root = temp.path().join("proj-exe");
    let manifest = proj_root.join("project.toml");
    write_file(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"exeapp\"\nsource-roots = [\"src\"]\n",
    );
    write_file(
        &proj_root.join("src/app/Main.ko"),
        "package app\n\nfun main(): Unit {}\n",
    );
    let proj_exe = temp.path().join("proj_app_exe");
    let proj_built = kovenc()
        .args([
            "build",
            "--project",
            manifest.to_str().unwrap(),
            "--entry",
            "app.main",
            "-o",
            proj_exe.to_str().unwrap(),
        ])
        .output()
        .expect("run kovenc build --project --entry");
    assert!(
        proj_built.status.success(),
        "project executable build failed:\n{}",
        String::from_utf8_lossy(&proj_built.stderr)
    );
    let ran_proj = Command::new(&proj_exe)
        .output()
        .expect("run project executable");
    assert_eq!(ran_proj.status.code(), Some(0));
}

#[test]
fn cli_rejects_non_function_exports_cleanly_without_creating_artifacts() {
    let temp = TempDir::new("non-fn-export");

    // 1. Single-file `const val` cannot be exported as a C function.
    let source = temp.path().join("vals.ko");
    write_file(
        &source,
        "const val ANSWER: Int = 42\nfun ok(x: Int): Int = x\n",
    );
    let single_dist = temp.path().join("single-dist");
    let single_fail = kovenc()
        .args([
            "build",
            source.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            "nonfn",
            "--export",
            "ANSWER:c_answer",
            "--out-dir",
            single_dist.to_str().unwrap(),
        ])
        .output()
        .expect("run single-file const export attempt");
    assert_ne!(single_fail.status.code(), Some(0));
    assert!(!single_dist.join("libnonfn.a").exists());
    assert!(!single_dist.join("nonfn.h").exists());

    // 2. Project-mode `const val` cannot be exported as a C function.
    let proj_root = temp.path().join("proj-vals");
    let manifest = proj_root.join("project.toml");
    write_file(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"valsproj\"\nsource-roots = [\"src\"]\n",
    );
    write_file(
        &proj_root.join("src/vals/Defs.ko"),
        "package vals\n\nconst val ANSWER: Int = 42\nfun ok(x: Int): Int = x\n",
    );
    let proj_dist = temp.path().join("proj-dist");
    let proj_fail = kovenc()
        .args([
            "build",
            "--project",
            manifest.to_str().unwrap(),
            "--lib-kind",
            "static",
            "--lib-name",
            "nonfn",
            "--export",
            "vals.ANSWER:c_answer",
            "--out-dir",
            proj_dist.to_str().unwrap(),
        ])
        .output()
        .expect("run project const export attempt");
    assert_ne!(proj_fail.status.code(), Some(0));
    assert!(!proj_dist.join("libnonfn.a").exists());
    assert!(!proj_dist.join("nonfn.h").exists());
}

#[test]
fn cli_builds_library_with_source_root_custom_header_name_and_relative_out_dir() {
    let temp = TempDir::new("source-root-custom-header");
    let src_root = temp.path().join("src");
    let entry = src_root.join("app/Entry.ko");
    write_file(
        &entry,
        r#"package app

fun scale(x: Int): Int = x * 7

fun runScale(x: Int): Int = scale(x) + 3
"#,
    );

    for kind in ["static", "shared"] {
        let out = kovenc()
            .current_dir(temp.path())
            .args([
                "build",
                entry.to_str().unwrap(),
                "--source-root",
                src_root.to_str().unwrap(),
                "--lib-kind",
                kind,
                "--lib-name",
                "rooted",
                "--header-name",
                "public_api.h",
                "--export",
                "runScale:rooted_run_scale",
                "--out-dir",
                "rel_dist",
            ])
            .output()
            .expect("run kovenc build with --source-root and --header-name");
        assert!(
            out.status.success(),
            "--source-root {kind} build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let dist = temp.path().join("rel_dist");
    let custom_header = dist.join("public_api.h");
    assert!(custom_header.is_file(), "expected custom public_api.h");
    assert!(
        !dist.join("rooted.h").exists(),
        "default rooted.h must not be emitted when --header-name is set"
    );
    let header_text = fs::read_to_string(&custom_header).expect("read public_api.h");
    assert!(header_text.contains("#ifndef KOVEN_ROOTED_H"));
    assert!(header_text.contains("KOVEN_API int32_t rooted_run_scale(int32_t arg0);"));

    let archive = dist.join("librooted.a");
    let shared = dist.join(if cfg!(target_os = "macos") {
        "librooted.dylib"
    } else {
        "librooted.so"
    });
    assert_eq!(
        defined_global_text_symbols(&archive),
        vec!["rooted_run_scale"]
    );
    assert_eq!(
        defined_global_text_symbols(&shared),
        vec!["rooted_run_scale"]
    );

    let host_c = temp.path().join("rooted_host.c");
    write_file(
        &host_c,
        r#"#include <stdio.h>
#include "public_api.h"

int main(void) {
    int32_t v = rooted_run_scale(6);
    if (v != 45) {
        fprintf(stderr, "unexpected: %d\n", v);
        return 1;
    }
    printf("rooted:%d\n", v);
    return 0;
}
"#,
    );

    let exe_static = temp.path().join("rooted_static");
    let cc_static = Command::new(cc_path())
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            dist.to_str().unwrap(),
            host_c.to_str().unwrap(),
            archive.to_str().unwrap(),
            "-o",
            exe_static.to_str().unwrap(),
        ])
        .output()
        .expect("link rooted static host");
    assert!(
        cc_static.status.success(),
        "rooted static link failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_static = Command::new(&exe_static).output().expect("run static");
    assert!(run_static.status.success());
    assert_eq!(String::from_utf8_lossy(&run_static.stdout), "rooted:45\n");

    let exe_shared = temp.path().join("rooted_shared");
    let rpath = format!("-Wl,-rpath,{}", dist.display());
    let cc_shared = Command::new(cc_path())
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            dist.to_str().unwrap(),
            host_c.to_str().unwrap(),
            "-L",
            dist.to_str().unwrap(),
            "-lrooted",
            &rpath,
            "-o",
            exe_shared.to_str().unwrap(),
        ])
        .output()
        .expect("link rooted shared host");
    assert!(
        cc_shared.status.success(),
        "rooted shared link failed:\n{}",
        String::from_utf8_lossy(&cc_shared.stderr)
    );
    let run_shared = Command::new(&exe_shared).output().expect("run shared");
    assert!(run_shared.status.success());
    assert_eq!(String::from_utf8_lossy(&run_shared.stdout), "rooted:45\n");
}

#[test]
fn cli_builds_transitive_workspace_dependency_chain_and_loads_via_dlopen() {
    let temp = TempDir::new("ws-transitive-chain");
    let ws_manifest = temp.path().join("project.toml");
    write_file(
        &ws_manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[workspace]\nmembers = [\"leaf\", \"mid\", \"app\"]\n",
    );
    write_file(
        &temp.path().join("leaf/project.toml"),
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"leaf\"\nsource-roots = [\"src\"]\n",
    );
    write_file(
        &temp.path().join("leaf/src/leaf/Core.ko"),
        "package leaf\n\nconst val FACTOR: Int = 5\n\npublic fun mulLeaf(x: Int): Int {\n    return x * FACTOR\n}\n",
    );
    write_file(
        &temp.path().join("mid/project.toml"),
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"mid\"\nsource-roots = [\"src\"]\n\n[dependencies]\nleaf = { path = \"../leaf\" }\n",
    );
    write_file(
        &temp.path().join("mid/src/mid/Layer.ko"),
        "package mid\n\nimport leaf.mulLeaf\n\npublic fun wrapMid(x: Int): Int {\n    return mulLeaf(x) + 10\n}\n",
    );
    write_file(
        &temp.path().join("app/project.toml"),
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"app\"\nsource-roots = [\"src\"]\n\n[dependencies]\nmid = { path = \"../mid\" }\n",
    );
    write_file(
        &temp.path().join("app/src/app/Facade.ko"),
        "package app\n\nimport mid.wrapMid\n\nfun computeApp(x: Int): Int {\n    return wrapMid(x) * 2\n}\n",
    );

    let dist = temp.path().join("dist");
    for kind in ["static", "shared"] {
        let out = kovenc()
            .args([
                "build",
                "--workspace",
                ws_manifest.to_str().unwrap(),
                "--member",
                "app",
                "--lib-kind",
                kind,
                "--lib-name",
                "chainapp",
                "--export",
                "app.computeApp:chain_compute",
                "--out-dir",
                dist.to_str().unwrap(),
            ])
            .output()
            .expect("build transitive workspace member library");
        assert!(
            out.status.success(),
            "transitive workspace {kind} build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let archive = dist.join("libchainapp.a");
    let shared = dist.join(if cfg!(target_os = "macos") {
        "libchainapp.dylib"
    } else {
        "libchainapp.so"
    });
    assert_eq!(defined_global_text_symbols(&archive), vec!["chain_compute"]);
    assert_eq!(defined_global_text_symbols(&shared), vec!["chain_compute"]);

    // 1. Static link C11 host.
    let static_c = temp.path().join("chain_static.c");
    write_file(
        &static_c,
        r#"#include <stdio.h>
#include "chainapp.h"
int main(void) {
    int32_t v = chain_compute(4);
    if (v != 60) { fprintf(stderr, "unexpected: %d\n", v); return 1; }
    printf("chain_static:%d\n", v);
    return 0;
}
"#,
    );
    let exe_static = temp.path().join("chain_static");
    let cc_static = Command::new(cc_path())
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            dist.to_str().unwrap(),
            static_c.to_str().unwrap(),
            archive.to_str().unwrap(),
            "-o",
            exe_static.to_str().unwrap(),
        ])
        .output()
        .expect("link chain static host");
    assert!(
        cc_static.status.success(),
        "chain static link failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_static = Command::new(&exe_static).output().expect("run static");
    assert!(run_static.status.success());
    assert_eq!(
        String::from_utf8_lossy(&run_static.stdout),
        "chain_static:60\n"
    );

    // 2. Dynamic dlopen/dlsym C11 host verifying transitive dependency symbols do not leak.
    let dlopen_c = temp.path().join("chain_dlopen.c");
    write_file(
        &dlopen_c,
        r#"#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef int32_t (*compute_fn)(int32_t);

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    void *h = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    if (!h) { fprintf(stderr, "dlopen: %s\n", dlerror()); return 1; }
    void *raw = dlsym(h, "chain_compute");
    if (!raw) { fprintf(stderr, "missing chain_compute\n"); dlclose(h); return 1; }
    if (dlsym(h, "mulLeaf") != NULL || dlsym(h, "wrapMid") != NULL || dlsym(h, "main") != NULL) {
        fprintf(stderr, "unexpected leaked symbol\n");
        dlclose(h);
        return 1;
    }
    compute_fn fn = NULL;
    memcpy(&fn, &raw, sizeof(fn));
    int32_t v = fn(4);
    dlclose(h);
    if (v != 60) { fprintf(stderr, "unexpected: %d\n", v); return 1; }
    printf("chain_dlopen:%d\n", v);
    return 0;
}
"#,
    );
    let exe_dlopen = temp.path().join("chain_dlopen");
    let mut cc_dl = Command::new(cc_path());
    cc_dl.args([
        "-std=c11",
        "-O0",
        "-fno-lto",
        "-Wall",
        "-Wextra",
        "-Werror",
        dlopen_c.to_str().unwrap(),
        "-o",
        exe_dlopen.to_str().unwrap(),
    ]);
    if cfg!(target_os = "linux") {
        cc_dl.arg("-ldl");
    }
    let cc_dl_out = cc_dl.output().expect("compile chain dlopen host");
    assert!(
        cc_dl_out.status.success(),
        "chain dlopen compile failed:\n{}",
        String::from_utf8_lossy(&cc_dl_out.stderr)
    );
    let run_dl = Command::new(&exe_dlopen)
        .arg(&shared)
        .output()
        .expect("run chain dlopen");
    assert!(
        run_dl.status.success(),
        "chain dlopen run failed:\n{}",
        String::from_utf8_lossy(&run_dl.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run_dl.stdout), "chain_dlopen:60\n");
}

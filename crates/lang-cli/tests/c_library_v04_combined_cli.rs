//! Combined end-to-end CLI smoke test for the full C ABI v0.4 surface in a single library:
//! - Combines `String` view input, `Char` / `List<Char>`, `POD` struct with `Char` field,
//!   nullable `POD` param/return, `inout POD`, and `List<POD>` in one `.a`/`.dylib`/`.h` artifact
//! - Verifies generated `/* Contract: ... */` comments and C11/C++17 layout static assertions
//! - Consumes the combined library from both C11 (static + shared) and C++17 (shared)

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static NEXT_DIR_ID: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn create(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let id = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "koven-c-lib-v04-combined-{prefix}-{}-{nanos}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn run_kovenc(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .args(args)
        .output()
        .expect("spawn kovenc")
}

const COMBINED_KOVEN_SRC: &str = r#"
value class TagWeight(val tag: Char, val weight: Int)

fun tagBonus(entry: TagWeight, text: String): Int {
    val base = if (entry.tag >= 'A' && entry.tag <= 'Z') entry.weight * 2 else entry.weight
    return base + text.length
}

fun adjustOpt(inout entry: TagWeight, fallback: TagWeight?): TagWeight? {
    entry = TagWeight(entry.tag, entry.weight + 1)
    if (fallback == null) {
        return entry
    }
    return TagWeight(fallback.tag, entry.weight + fallback.weight)
}

fun sumCharsAndTags(chars: List<Char>, tags: List<TagWeight>): Int {
    var total = 0
    var i = 0
    while (i < chars.size) {
        if (chars[i] > ' ') {
            total = total + 1
        }
        i = i + 1
    }
    var j = 0
    while (j < tags.size) {
        total = total + tags[j].weight
        j = j + 1
    }
    return total
}
"#;

const C11_COMBINED_HOST: &str = r#"
#include "v04_combined.h"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    TagWeight t = { 'K', 10 };
    const char *msg = "hi!";
    if (c_tag_bonus(&t, (const uint8_t *)msg, strlen(msg)) != 23) return 1;

    TagWeight out = { 0, 0 };
    if (!c_adjust_opt(&t, NULL, &out)) return 2;
    if (t.weight != 11 || out.tag != 'K' || out.weight != 11) return 3;

    TagWeight fb = { 'z', 4 };
    if (!c_adjust_opt(&t, &fb, &out)) return 4;
    if (t.weight != 12 || out.tag != 'z' || out.weight != 16) return 5;

    uint32_t chars[3] = { 'A', ' ', 0x1F600u };
    TagWeight tags[2] = { t, fb };
    if (c_sum_chars_and_tags(chars, 3, tags, 2) != 18) return 6;
    if (c_sum_chars_and_tags(NULL, 0, NULL, 0) != 0) return 7;

    printf("c11_v04_combined ok\n");
    return 0;
}
"#;

const CPP17_COMBINED_HOST: &str = r#"
#include "v04_combined.h"
#include <array>
#include <iostream>
#include <string_view>

int main() {
    TagWeight t{ 'M', 5 };
    std::string_view s = "koven";
    if (c_tag_bonus(&t, reinterpret_cast<const uint8_t *>(s.data()), s.size()) != 15) return 1;

    std::array<uint32_t, 2> chars{ 'X', 0x4E2Du };
    std::array<TagWeight, 1> tags{ t };
    if (c_sum_chars_and_tags(chars.data(), chars.size(), tags.data(), tags.size()) != 7) return 2;

    std::cout << "cpp17_v04_combined ok\n";
    return 0;
}
"#;

#[test]
fn cli_builds_combined_v04_c_library_surface() {
    let dir = TempDir::create("all");
    let source = dir.path().join("v04_combined.ko");
    let dist = dir.path().join("dist");
    fs::write(&source, COMBINED_KOVEN_SRC).expect("write v04_combined.ko");

    let source_str = source.to_str().unwrap();
    let dist_str = dist.to_str().unwrap();

    for kind in ["static", "shared"] {
        let out = run_kovenc(&[
            "build",
            source_str,
            "--lib-kind",
            kind,
            "--lib-name",
            "v04_combined",
            "--out-dir",
            dist_str,
            "--export",
            "tagBonus:c_tag_bonus",
            "--export",
            "adjustOpt:c_adjust_opt",
            "--export",
            "sumCharsAndTags:c_sum_chars_and_tags",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{kind} v0.4 combined build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let header = fs::read_to_string(dist.join("v04_combined.h")).expect("read header");
    assert!(
        header.contains(
            "static_assert(sizeof(TagWeight) == 8 && alignof(TagWeight) == 4, \"TagWeight ABI layout mismatch\");"
        ),
        "{header}"
    );
    assert!(
        header.contains("/* Contract: arg0 non-null const TagWeight* (Unicode); arg1 UTF-8 view (NULL+0 allowed) */"),
        "{header}"
    );
    assert!(
        header.contains("/* Contract: arg0 non-null inout TagWeight* (Unicode); arg1 nullable TagWeight* (Unicode); returns true if written to non-null out_val */"),
        "{header}"
    );
    assert!(
        header.contains("/* Contract: arg0 aligned Unicode scalar slice (NULL+0 allowed); arg1 aligned TagWeight slice (NULL+0 allowed, Unicode) */"),
        "{header}"
    );

    let host_c = dir.path().join("host.c");
    fs::write(&host_c, C11_COMBINED_HOST).expect("write host.c");

    let c_static_exe = dir.path().join("c_static");
    let cc_static = Command::new("cc")
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wpedantic",
            "-I",
            dist_str,
        ])
        .arg(&host_c)
        .arg(dist.join("libv04_combined.a"))
        .arg("-o")
        .arg(&c_static_exe)
        .output()
        .expect("compile C11 static host");
    assert!(
        cc_static.status.success(),
        "C11 static link failed:\n{}",
        String::from_utf8_lossy(&cc_static.stderr)
    );
    let run_c_static = Command::new(&c_static_exe)
        .output()
        .expect("run C11 static");
    assert_eq!(run_c_static.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_c_static.stdout).trim(),
        "c11_v04_combined ok"
    );

    let c_shared_exe = dir.path().join("c_shared");
    let cc_shared = Command::new("cc")
        .args([
            "-std=c11",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wpedantic",
            "-I",
            dist_str,
        ])
        .arg(&host_c)
        .arg("-L")
        .arg(dist_str)
        .arg("-lv04_combined")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&c_shared_exe)
        .output()
        .expect("compile C11 shared host");
    assert!(cc_shared.status.success());
    let run_c_shared = Command::new(&c_shared_exe)
        .output()
        .expect("run C11 shared");
    assert_eq!(run_c_shared.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_c_shared.stdout).trim(),
        "c11_v04_combined ok"
    );

    let host_cpp = dir.path().join("host.cpp");
    fs::write(&host_cpp, CPP17_COMBINED_HOST).expect("write host.cpp");
    let cpp_shared_exe = dir.path().join("cpp_shared");
    let cxx_shared = Command::new("c++")
        .args([
            "-std=c++17",
            "-O0",
            "-fno-lto",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wpedantic",
            "-I",
            dist_str,
        ])
        .arg(&host_cpp)
        .arg("-L")
        .arg(dist_str)
        .arg("-lv04_combined")
        .arg(format!("-Wl,-rpath,{dist_str}"))
        .arg("-o")
        .arg(&cpp_shared_exe)
        .output()
        .expect("compile C++17 shared host");
    assert!(cxx_shared.status.success());
    let run_cpp = Command::new(&cpp_shared_exe)
        .output()
        .expect("run C++17 shared");
    assert_eq!(run_cpp.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run_cpp.stdout).trim(),
        "cpp17_v04_combined ok"
    );
}

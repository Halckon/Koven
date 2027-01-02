//! Shared helpers for `c_library_*_cli` integration tests.

use std::{
    collections::BTreeSet,
    path::Path,
    process::{Command, Output},
};

fn parse_nm_defined_symbols(stdout: &str, filter_elf_crt: bool) -> BTreeSet<String> {
    let mut symbols = BTreeSet::new();
    for line in stdout.lines() {
        let mut parts = line.split_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        let (sym_type, name) = match (parts.next(), parts.next()) {
            (Some(ty), Some(sym)) => (ty, sym),
            (Some(sym), None) => (first, sym),
            _ => continue,
        };
        // Skip undefined symbols (`U`, `u`, `w`); keep ALL defined external/weak/data symbols
        // (`T`, `D`, `B`, `R`, `S`, `W`, `V`, `C`, etc.) so unexpected exports are never masked.
        if matches!(sym_type, "U" | "u" | "w") {
            continue;
        }
        let normalized = if cfg!(target_os = "macos") {
            name.strip_prefix('_').unwrap_or(name)
        } else {
            name.split("@@").next().unwrap_or(name)
        };
        if filter_elf_crt
            && ((sym_type == "A" && normalized == "KOVEN_ABI_0_1")
                || matches!(
                    normalized,
                    "__bss_start" | "_edata" | "_end" | "_init" | "_fini"
                ))
        {
            continue;
        }
        symbols.insert(normalized.to_owned());
    }
    symbols
}

/// Returns all defined global/weak/data symbols exported by a static archive (`.a`).
#[allow(dead_code)]
pub fn exported_static_archive_symbols(path: &Path) -> BTreeSet<String> {
    let output = if cfg!(target_os = "macos") {
        Command::new("nm")
            .args(["-gU"])
            .arg(path)
            .output()
            .expect("run nm -gU")
    } else {
        Command::new("nm")
            .args(["-g", "--defined-only"])
            .arg(path)
            .output()
            .expect("run nm -g --defined-only")
    };
    assert!(
        output.status.success(),
        "nm failed for {}: {}",
        path.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    parse_nm_defined_symbols(&String::from_utf8_lossy(&output.stdout), false)
}

/// Returns all defined dynamic symbols exported by a shared library (`.dylib` / `.so`).
#[allow(dead_code)]
pub fn exported_dynamic_symbols(path: &Path) -> BTreeSet<String> {
    let output = if cfg!(target_os = "macos") {
        Command::new("nm")
            .args(["-gU"])
            .arg(path)
            .output()
            .expect("run nm -gU")
    } else {
        Command::new("nm")
            .args(["-D", "--defined-only"])
            .arg(path)
            .output()
            .expect("run nm -D --defined-only")
    };
    assert!(
        output.status.success(),
        "nm failed for {}: {}",
        path.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    let filter_elf_crt = !cfg!(target_os = "macos");
    parse_nm_defined_symbols(&String::from_utf8_lossy(&output.stdout), filter_elf_crt)
}

/// Dispatches to dynamic symbol inspection for shared libraries (`.so`/`.dylib`)
/// and static symbol inspection for archives (`.a`).
#[allow(dead_code)]
pub fn exported_global_symbols(path: &Path) -> BTreeSet<String> {
    match path.extension().and_then(|ext| ext.to_str()) {
        Some("so" | "dylib") => exported_dynamic_symbols(path),
        _ => exported_static_archive_symbols(path),
    }
}

#[allow(dead_code)]
pub fn assert_aborted_with(output: &Output, label: &str, expected_stderr: &str) {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            output.status.signal(),
            Some(6),
            "expected SIGABRT for {label}, got status={:?}, stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    #[cfg(not(unix))]
    {
        assert!(
            !output.status.success(),
            "expected abort for {label}, got status={:?}, stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(expected_stderr),
        "expected stderr containing {expected_stderr:?} for {label}, got:\n{stderr}"
    );
}

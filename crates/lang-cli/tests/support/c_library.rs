//! Shared helpers for `c_library_*_cli` integration tests.

use std::{
    collections::BTreeSet,
    path::Path,
    process::{Command, Output},
};

#[allow(dead_code)]
pub fn exported_global_symbols(path: &Path) -> BTreeSet<String> {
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
    let stdout = String::from_utf8_lossy(&output.stdout);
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
        if sym_type == "T" {
            let normalized = if cfg!(target_os = "macos") {
                name.strip_prefix('_').unwrap_or(name)
            } else {
                name.split("@@").next().unwrap_or(name)
            };
            symbols.insert(normalized.to_owned());
        }
    }
    symbols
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

//! Atomic C ABI library (`.a` / `.dylib` / `.so`) and public header packaging.

use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use crate::run_control::RunControl;

use super::{LinkerError, NATIVE_LINK_DRIVER, run_driver_command};

/// Output artifact kind for a C ABI library build.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LibraryKind {
    /// Static archive (`lib<name>.a` via `ar rcs`).
    StaticArchive,
    /// Shared library (`lib<name>.dylib` on macOS, `lib<name>.so` on Linux) with whitelist export.
    SharedLibrary,
}

/// Caller-owned configuration for atomic C ABI library + header (+ optional `.pc`) packaging.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LibraryPackageRequest<'a> {
    pub(crate) object: &'a Path,
    pub(crate) export_plan: &'a lang_codegen::c_abi::CLibraryExportPlan,
    pub(crate) library_name: &'a str,
    pub(crate) header_name: &'a str,
    pub(crate) header_guard: &'a str,
    pub(crate) output_dir: &'a Path,
    pub(crate) kind: LibraryKind,
    pub(crate) emit_pkg_config: bool,
}

/// Atomically committed C ABI library artifact + public header + optional `.pc` + link instructions.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PackagedLibrary {
    pub(crate) artifact_path: PathBuf,
    pub(crate) header_path: PathBuf,
    pub(crate) pkg_config_path: Option<PathBuf>,
    pub(crate) link_instructions: String,
}

/// Returns the platform-specific archive or shared library filename (`lib<name>.a`, `.dylib`, or `.so`).
pub(crate) fn c_library_artifact_file_name(library_name: &str, kind: LibraryKind) -> String {
    match kind {
        LibraryKind::StaticArchive => format!("lib{library_name}.a"),
        LibraryKind::SharedLibrary => {
            if cfg!(target_os = "macos") {
                format!("lib{library_name}.dylib")
            } else {
                format!("lib{library_name}.so")
            }
        }
    }
}

/// Returns the `pkg-config` metadata filename (`<name>.pc`).
pub(crate) fn c_library_pkg_config_file_name(library_name: &str) -> String {
    format!("{library_name}.pc")
}

/// Packages a PIC object and validated C ABI export plan into a static (`.a`) or
/// shared (`.dylib`/`.so`) library alongside its public `.h` header using an
/// atomic staging directory, per-output-directory commit serialization, and
/// rollback on second-rename failure. On any build/link/commit failure, existing
/// artifacts in `output_dir` remain untouched and consistent.
pub(crate) fn package_c_library(
    request: LibraryPackageRequest<'_>,
    control: Option<&RunControl>,
) -> Result<PackagedLibrary, LinkerError> {
    static NEXT_STAGE: AtomicU64 = AtomicU64::new(0);

    let artifact_file_name = c_library_artifact_file_name(request.library_name, request.kind);

    fs::create_dir_all(request.output_dir).map_err(|error| LinkerError::Launch {
        driver: request.output_dir.to_path_buf(),
        kind: error.kind(),
    })?;

    let stage_dir = request.output_dir.join(format!(
        ".koven-stage-{}-{}",
        std::process::id(),
        NEXT_STAGE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&stage_dir).map_err(|error| LinkerError::Launch {
        driver: stage_dir.clone(),
        kind: error.kind(),
    })?;

    let result = (|| -> Result<PackagedLibrary, LinkerError> {
        // Keep staged deliverables inside `stage_dir/out/` so no custom `--header-name`
        // (such as `control` or `backup`) can ever collide with internal staging subdirs.
        let staged_out_dir = stage_dir.join("out");
        fs::create_dir(&staged_out_dir).map_err(|error| LinkerError::Launch {
            driver: staged_out_dir.clone(),
            kind: error.kind(),
        })?;
        let staged_header = staged_out_dir.join(request.header_name);
        let staged_artifact = staged_out_dir.join(&artifact_file_name);

        let header_content = request.export_plan.render_c_header(request.header_guard);
        fs::write(&staged_header, header_content).map_err(|error| LinkerError::Launch {
            driver: staged_header.clone(),
            kind: error.kind(),
        })?;

        match request.kind {
            LibraryKind::StaticArchive => {
                let ar_path = Path::new("ar");
                let safe_staged_artifact = safe_tool_path(&staged_artifact);
                let args: Vec<OsString> = vec![
                    "rcs".into(),
                    safe_staged_artifact.as_os_str().to_owned(),
                    request.object.as_os_str().to_owned(),
                ];
                run_driver_command(ar_path, &args, control)?;
            }
            LibraryKind::SharedLibrary => {
                // Keep linker export control files in a dedicated subdirectory so custom
                // `--header-name` values such as `exports.lst` or `exports.map` are never overwritten.
                let control_dir = stage_dir.join("control");
                fs::create_dir(&control_dir).map_err(|error| LinkerError::Launch {
                    driver: control_dir.clone(),
                    kind: error.kind(),
                })?;

                let driver = Path::new(NATIVE_LINK_DRIVER);
                let mut args: Vec<OsString> = vec!["-shared".into()];
                if cfg!(target_os = "macos") {
                    let exports_list = control_dir.join("exports.lst");
                    fs::write(
                        &exports_list,
                        request.export_plan.render_macho_exported_symbols_list(),
                    )
                    .map_err(|error| LinkerError::Launch {
                        driver: exports_list.clone(),
                        kind: error.kind(),
                    })?;
                    args.push("-Xlinker".into());
                    args.push("-exported_symbols_list".into());
                    args.push("-Xlinker".into());
                    args.push(exports_list.as_os_str().to_owned());
                    args.push("-Xlinker".into());
                    args.push("-install_name".into());
                    args.push("-Xlinker".into());
                    args.push(format!("@rpath/{artifact_file_name}").into());
                } else {
                    let version_script = control_dir.join("exports.map");
                    fs::write(
                        &version_script,
                        request
                            .export_plan
                            .render_elf_version_script("KOVEN_ABI_0_1"),
                    )
                    .map_err(|error| LinkerError::Launch {
                        driver: version_script.clone(),
                        kind: error.kind(),
                    })?;
                    args.push("-Xlinker".into());
                    args.push(format!("--version-script={}", version_script.display()).into());
                }
                args.push(request.object.as_os_str().to_owned());
                args.push("-o".into());
                args.push(staged_artifact.as_os_str().to_owned());
                if lang_cli_kernel::linker_driver_args::needs_libm_flag(cfg!(target_os = "linux")) {
                    args.push("-lm".into());
                }
                run_driver_command(driver, &args, control)?;
            }
        }

        let staged_pc = if request.emit_pkg_config {
            let pc_name = c_library_pkg_config_file_name(request.library_name);
            let staged_pc_path = staged_out_dir.join(&pc_name);
            let pc_content =
                render_pkg_config(request.library_name, request.kind, request.output_dir);
            fs::write(&staged_pc_path, pc_content).map_err(|error| LinkerError::Launch {
                driver: staged_pc_path.clone(),
                kind: error.kind(),
            })?;
            Some((staged_pc_path, request.output_dir.join(pc_name)))
        } else {
            None
        };

        let final_header = request.output_dir.join(request.header_name);
        let final_artifact = request.output_dir.join(&artifact_file_name);
        {
            let _commit_lock = DirCommitLock::acquire(request.output_dir)?;
            let mut commit_entries: Vec<(&Path, &Path)> = vec![
                (staged_header.as_path(), final_header.as_path()),
                (staged_artifact.as_path(), final_artifact.as_path()),
            ];
            if let Some((staged_pc_path, final_pc_path)) = staged_pc.as_ref() {
                commit_entries.push((staged_pc_path.as_path(), final_pc_path.as_path()));
            }
            commit_staged_library_files(&stage_dir, &commit_entries)?;
        }

        let safe_out_dir = safe_tool_path(request.output_dir);
        let out_dir_display = safe_out_dir.display().to_string();
        let include_flag = shell_quote_if_needed(&format!("-I{out_dir_display}"));
        let link_instructions = match request.kind {
            LibraryKind::StaticArchive => format!(
                "cc {include_flag} client.c {} -o client",
                shell_quote_if_needed(&safe_tool_path(&final_artifact).display().to_string())
            ),
            LibraryKind::SharedLibrary => {
                let rpath_flag = if out_dir_display.contains(',') {
                    format!(
                        "-Xlinker -rpath -Xlinker {}",
                        shell_quote_if_needed(&out_dir_display)
                    )
                } else {
                    shell_quote_if_needed(&format!("-Wl,-rpath,{out_dir_display}"))
                };
                format!(
                    "cc {include_flag} client.c {} {rpath_flag} -l{} -o client",
                    shell_quote_if_needed(&format!("-L{out_dir_display}")),
                    request.library_name
                )
            }
        };

        Ok(PackagedLibrary {
            artifact_path: final_artifact,
            header_path: final_header,
            pkg_config_path: staged_pc.map(|(_, final_pc)| final_pc),
            link_instructions,
        })
    })();

    let _ = fs::remove_dir_all(&stage_dir);
    result
}

/// Serializes commits targeting the same output directory using an advisory `flock` on the
/// directory descriptor itself (zero extra lockfiles created in `output_dir`).
struct DirCommitLock {
    #[cfg(unix)]
    file: fs::File,
}

impl DirCommitLock {
    fn acquire(dir: &Path) -> Result<Self, LinkerError> {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;

            let file = fs::File::open(dir).map_err(|error| LinkerError::Launch {
                driver: dir.to_path_buf(),
                kind: error.kind(),
            })?;
            loop {
                // SAFETY: `file` owns a live open directory descriptor.
                let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
                if rc == 0 {
                    return Ok(Self { file });
                }
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(LinkerError::Launch {
                    driver: dir.to_path_buf(),
                    kind: err.kind(),
                });
            }
        }
        #[cfg(not(unix))]
        {
            let _ = dir;
            Ok(Self {})
        }
    }
}

#[cfg(unix)]
impl Drop for DirCommitLock {
    fn drop(&mut self) {
        use std::os::fd::AsRawFd;
        // SAFETY: `self.file` holds the locked descriptor until drop.
        unsafe {
            let _ = libc::flock(self.file.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

/// Renders a `pkg-config` `.pc` file for a packaged C ABI library.
pub(crate) fn render_pkg_config(
    library_name: &str,
    kind: LibraryKind,
    output_dir: &Path,
) -> String {
    let resolved_dir = fs::canonicalize(output_dir).unwrap_or_else(|_| output_dir.to_path_buf());
    let raw_prefix = resolved_dir.display().to_string();
    let escaped_prefix = escape_pkg_config_value(&raw_prefix);
    let libs_line = match kind {
        LibraryKind::StaticArchive => format!("${{libdir}}/lib{library_name}.a"),
        LibraryKind::SharedLibrary => {
            if raw_prefix.contains(',') {
                format!("-L${{libdir}} -Xlinker -rpath -Xlinker ${{libdir}} -l{library_name}")
            } else {
                format!("-L${{libdir}} -Wl,-rpath,${{libdir}} -l{library_name}")
            }
        }
    };
    let mut out = format!(
        "prefix={escaped_prefix}\n\
         libdir=${{prefix}}\n\
         includedir=${{prefix}}\n\
         \n\
         Name: {library_name}\n\
         Description: Koven C ABI library {library_name}\n\
         Version: 0.2.0\n\
         Libs: {libs_line}\n"
    );
    if kind == LibraryKind::StaticArchive
        && lang_cli_kernel::linker_driver_args::needs_libm_flag(cfg!(target_os = "linux"))
    {
        out.push_str("Libs.private: -lm\n");
    }
    out.push_str("Cflags: -I${includedir}\n");
    out
}

fn escape_pkg_config_value(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '$' => escaped.push_str("$$"),
            '\\' => escaped.push_str("\\\\"),
            ' ' => escaped.push_str("\\ "),
            '#' => escaped.push_str("\\#"),
            other => escaped.push(other),
        }
    }
    escaped
}

enum PriorFileBackup {
    None,
    File(PathBuf),
    #[cfg(unix)]
    Symlink {
        target: PathBuf,
        scratch: PathBuf,
    },
}

impl PriorFileBackup {
    fn capture(stage_dir: &Path, destination: &Path, slot: usize) -> Result<Self, LinkerError> {
        let Ok(meta) = fs::symlink_metadata(destination) else {
            return Ok(Self::None);
        };
        let backup_dir = stage_dir.join("backup");
        fs::create_dir_all(&backup_dir).map_err(|error| LinkerError::Launch {
            driver: backup_dir.clone(),
            kind: error.kind(),
        })?;
        let backup_path = backup_dir.join(format!("prev-{slot}"));
        if meta.file_type().is_symlink() {
            #[cfg(unix)]
            {
                let target = fs::read_link(destination).map_err(|error| LinkerError::Launch {
                    driver: destination.to_path_buf(),
                    kind: error.kind(),
                })?;
                return Ok(Self::Symlink {
                    target,
                    scratch: backup_path,
                });
            }
        }
        // Prefer hard-linking so `destination` stays continuously visible with zero ENOENT gap
        // until `fs::rename(staged, destination)` atomically swaps it.
        if fs::hard_link(destination, &backup_path).is_err() {
            fs::copy(destination, &backup_path).map_err(|error| LinkerError::Launch {
                driver: destination.to_path_buf(),
                kind: error.kind(),
            })?;
        }
        Ok(Self::File(backup_path))
    }

    fn restore(self, destination: &Path) {
        match self {
            Self::None => {
                let _ = fs::remove_file(destination);
            }
            Self::File(backup_path) => {
                let _ = fs::rename(&backup_path, destination);
            }
            #[cfg(unix)]
            Self::Symlink { target, scratch } => {
                let _ = fs::remove_file(&scratch);
                if std::os::unix::fs::symlink(&target, &scratch).is_ok() {
                    let _ = fs::rename(&scratch, destination);
                }
            }
        }
    }
}

/// Atomically commits a batch of `(staged, destination)` files with non-destructive backups
/// (zero ENOENT gap for readers) and full reverse-order rollback if any rename fails.
fn commit_staged_library_files(
    stage_dir: &Path,
    entries: &[(&Path, &Path)],
) -> Result<(), LinkerError> {
    for &(_, destination) in entries {
        if destination.is_dir() {
            return Err(LinkerError::Launch {
                driver: destination.to_path_buf(),
                kind: io::ErrorKind::IsADirectory,
            });
        }
    }

    // Back up every destination except the last (if the last rename fails, it was untouched).
    let mut backups = Vec::with_capacity(entries.len().saturating_sub(1));
    for (slot, &(_, destination)) in entries
        .iter()
        .enumerate()
        .take(entries.len().saturating_sub(1))
    {
        backups.push((
            destination,
            PriorFileBackup::capture(stage_dir, destination, slot)?,
        ));
    }

    for (idx, &(staged, destination)) in entries.iter().enumerate() {
        if let Err(error) = fs::rename(staged, destination) {
            for (prev_dest, backup) in backups.into_iter().take(idx).rev() {
                backup.restore(prev_dest);
            }
            return Err(LinkerError::Launch {
                driver: destination.to_path_buf(),
                kind: error.kind(),
            });
        }
    }

    Ok(())
}

#[cfg(test)]
fn commit_staged_library_pair(
    stage_dir: &Path,
    staged_header: &Path,
    final_header: &Path,
    staged_artifact: &Path,
    final_artifact: &Path,
) -> Result<(), LinkerError> {
    commit_staged_library_files(
        stage_dir,
        &[
            (staged_header, final_header),
            (staged_artifact, final_artifact),
        ],
    )
}

pub(super) fn safe_tool_path(path: &Path) -> PathBuf {
    if path.is_relative() && path.to_string_lossy().starts_with('-') {
        Path::new(".").join(path)
    } else {
        path.to_path_buf()
    }
}

pub(super) fn shell_quote_if_needed(arg: &str) -> String {
    if !arg.is_empty()
        && arg
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_./-:@,+".contains(&byte))
    {
        return arg.to_owned();
    }
    let mut quoted = String::with_capacity(arg.len() + 2);
    quoted.push('\'');
    for ch in arg.chars() {
        if ch == '\'' {
            quoted.push_str("'\\''");
        } else {
            quoted.push(ch);
        }
    }
    quoted.push('\'');
    quoted
}

#[cfg(test)]
mod tests {
    use std::{
        fs, io,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };

    use super::{LinkerError, commit_staged_library_pair};

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    struct ScratchDir(PathBuf);

    impl ScratchDir {
        fn create(tag: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "koven-linker-c-lib-{tag}-{}-{}",
                std::process::id(),
                NEXT_DIR.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).expect("create scratch dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for ScratchDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn commit_staged_library_pair_rolls_back_existing_header_on_second_rename_failure() {
        let scratch = ScratchDir::create("rollback-existing");
        let dist = scratch.path().join("dist");
        let stage = dist.join(".koven-stage-test");
        fs::create_dir_all(&stage).expect("create stage");

        let final_header = dist.join("demo.h");
        let final_artifact = dist.join("libdemo.a");
        fs::write(&final_header, b"/* old header v1 */\n").expect("write old header");
        fs::write(&final_artifact, b"old-archive-v1").expect("write old artifact");

        let staged_header = stage.join("demo.h");
        fs::write(&staged_header, b"/* new header v2 */\n").expect("write staged header");
        let missing_staged_artifact = stage.join("libdemo.a");

        let err = commit_staged_library_pair(
            &stage,
            &staged_header,
            &final_header,
            &missing_staged_artifact,
            &final_artifact,
        )
        .expect_err("missing staged artifact must fail second rename");
        assert!(matches!(
            err,
            LinkerError::Launch {
                kind: io::ErrorKind::NotFound,
                ..
            }
        ));
        assert_eq!(
            fs::read(&final_header).expect("read restored header"),
            b"/* old header v1 */\n",
            "existing header must be rolled back on second rename failure"
        );
        assert_eq!(
            fs::read(&final_artifact).expect("read untouched artifact"),
            b"old-archive-v1"
        );
    }

    #[test]
    fn commit_staged_library_pair_removes_new_header_on_second_rename_failure_without_prior_header()
    {
        let scratch = ScratchDir::create("rollback-fresh");
        let dist = scratch.path().join("dist");
        let stage = dist.join(".koven-stage-test");
        fs::create_dir_all(&stage).expect("create stage");

        let final_header = dist.join("fresh.h");
        let final_artifact = dist.join("libfresh.a");
        let staged_header = stage.join("fresh.h");
        fs::write(&staged_header, b"/* fresh header */\n").expect("write staged header");
        let missing_staged_artifact = stage.join("libfresh.a");

        let err = commit_staged_library_pair(
            &stage,
            &staged_header,
            &final_header,
            &missing_staged_artifact,
            &final_artifact,
        )
        .expect_err("missing staged artifact must fail second rename");
        assert!(matches!(
            err,
            LinkerError::Launch {
                kind: io::ErrorKind::NotFound,
                ..
            }
        ));
        assert!(
            !final_header.exists(),
            "newly placed header must be removed when artifact commit fails"
        );
        assert!(!final_artifact.exists());
    }

    #[cfg(unix)]
    #[test]
    fn commit_staged_library_pair_restores_prior_symlink_header_on_second_rename_failure() {
        let scratch = ScratchDir::create("rollback-symlink");
        let dist = scratch.path().join("dist");
        let stage = dist.join(".koven-stage-test");
        fs::create_dir_all(&stage).expect("create stage");

        let final_header = dist.join("link.h");
        let final_artifact = dist.join("liblink.a");
        let original_target = PathBuf::from("nonexistent-target.h");
        std::os::unix::fs::symlink(&original_target, &final_header)
            .expect("create prior dangling symlink header");

        let staged_header = stage.join("link.h");
        fs::write(&staged_header, b"/* new header */\n").expect("write staged header");
        let missing_staged_artifact = stage.join("liblink.a");

        let err = commit_staged_library_pair(
            &stage,
            &staged_header,
            &final_header,
            &missing_staged_artifact,
            &final_artifact,
        )
        .expect_err("missing staged artifact must fail second rename");
        assert!(matches!(
            err,
            LinkerError::Launch {
                kind: io::ErrorKind::NotFound,
                ..
            }
        ));
        assert_eq!(
            fs::read_link(&final_header).expect("restored header must remain original symlink"),
            original_target
        );
    }

    #[test]
    fn commit_staged_library_files_rolls_back_header_and_artifact_on_third_rename_failure() {
        use super::commit_staged_library_files;

        let scratch = ScratchDir::create("rollback-triple");
        let dist = scratch.path().join("dist");
        let stage = dist.join(".koven-stage-test");
        fs::create_dir_all(&stage).expect("create stage");

        let final_header = dist.join("demo.h");
        let final_artifact = dist.join("libdemo.a");
        let final_pc = dist.join("demo.pc");
        fs::write(&final_header, b"/* old header v1 */\n").expect("write old header");
        fs::write(&final_artifact, b"old-archive-v1").expect("write old artifact");
        fs::write(&final_pc, b"Version: 0.1.0\n").expect("write old pc");

        let staged_header = stage.join("demo.h");
        let staged_artifact = stage.join("libdemo.a");
        let missing_staged_pc = stage.join("demo.pc");
        fs::write(&staged_header, b"/* new header v2 */\n").expect("write staged header");
        fs::write(&staged_artifact, b"new-archive-v2").expect("write staged artifact");

        let err = commit_staged_library_files(
            &stage,
            &[
                (staged_header.as_path(), final_header.as_path()),
                (staged_artifact.as_path(), final_artifact.as_path()),
                (missing_staged_pc.as_path(), final_pc.as_path()),
            ],
        )
        .expect_err("missing staged pc must fail third rename");
        assert!(matches!(
            err,
            LinkerError::Launch {
                kind: io::ErrorKind::NotFound,
                ..
            }
        ));
        assert_eq!(
            fs::read(&final_header).expect("restored header"),
            b"/* old header v1 */\n"
        );
        assert_eq!(
            fs::read(&final_artifact).expect("restored artifact"),
            b"old-archive-v1"
        );
        assert_eq!(
            fs::read(&final_pc).expect("untouched pc"),
            b"Version: 0.1.0\n"
        );
    }

    #[test]
    fn render_pkg_config_escapes_special_chars_and_handles_comma_rpath() {
        use super::{LibraryKind, escape_pkg_config_value, render_pkg_config};

        assert_eq!(
            escape_pkg_config_value("/tmp/a b/$cost#1\\x"),
            "/tmp/a\\ b/$$cost\\#1\\\\x"
        );

        let scratch = ScratchDir::create("pc-render");
        let comma_dir = scratch.path().join("dist,v2");
        fs::create_dir_all(&comma_dir).expect("create comma dir");

        let static_pc = render_pkg_config("math_v2", LibraryKind::StaticArchive, &comma_dir);
        assert!(static_pc.contains("Name: math_v2\n"), "{static_pc}");
        assert!(
            static_pc.contains("Libs: ${libdir}/libmath_v2.a\n"),
            "{static_pc}"
        );
        assert!(
            static_pc.contains("Cflags: -I${includedir}\n"),
            "{static_pc}"
        );

        let shared_pc = render_pkg_config("math_v2", LibraryKind::SharedLibrary, &comma_dir);
        assert!(
            shared_pc.contains("Libs: -L${libdir} -Xlinker -rpath -Xlinker ${libdir} -lmath_v2\n"),
            "{shared_pc}"
        );
    }

    #[test]
    fn safe_tool_path_and_shell_quote_handle_leading_dash_spaces_and_single_quotes() {
        use super::{safe_tool_path, shell_quote_if_needed};

        assert_eq!(
            safe_tool_path(Path::new("-out/libfoo.a")),
            PathBuf::from("./-out/libfoo.a")
        );
        assert_eq!(
            safe_tool_path(Path::new("/abs/-out/libfoo.a")),
            PathBuf::from("/abs/-out/libfoo.a")
        );
        assert_eq!(shell_quote_if_needed("-I/tmp/dist,v1"), "-I/tmp/dist,v1");
        assert_eq!(shell_quote_if_needed("-I/tmp/a b'c"), "'-I/tmp/a b'\\''c'");
    }
}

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

/// Caller-owned configuration for atomic C ABI library + header packaging.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LibraryPackageRequest<'a> {
    pub(crate) object: &'a Path,
    pub(crate) export_plan: &'a lang_codegen::c_abi::CLibraryExportPlan,
    pub(crate) library_name: &'a str,
    pub(crate) header_name: &'a str,
    pub(crate) header_guard: &'a str,
    pub(crate) output_dir: &'a Path,
    pub(crate) kind: LibraryKind,
}

/// Atomically committed C ABI library artifact + public header + link instructions.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PackagedLibrary {
    pub(crate) artifact_path: PathBuf,
    pub(crate) header_path: PathBuf,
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

        let final_header = request.output_dir.join(request.header_name);
        let final_artifact = request.output_dir.join(&artifact_file_name);
        {
            let _commit_lock = DirCommitLock::acquire(request.output_dir)?;
            commit_staged_library_pair(
                &stage_dir,
                &staged_header,
                &final_header,
                &staged_artifact,
                &final_artifact,
            )?;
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

enum PriorHeaderBackup {
    None,
    File(PathBuf),
    #[cfg(unix)]
    Symlink {
        target: PathBuf,
        scratch: PathBuf,
    },
}

impl PriorHeaderBackup {
    fn capture(stage_dir: &Path, final_header: &Path) -> Result<Self, LinkerError> {
        let Ok(meta) = fs::symlink_metadata(final_header) else {
            return Ok(Self::None);
        };
        let backup_dir = stage_dir.join("backup");
        fs::create_dir_all(&backup_dir).map_err(|error| LinkerError::Launch {
            driver: backup_dir.clone(),
            kind: error.kind(),
        })?;
        let backup_path = backup_dir.join("prev-header");
        if meta.file_type().is_symlink() {
            #[cfg(unix)]
            {
                let target = fs::read_link(final_header).map_err(|error| LinkerError::Launch {
                    driver: final_header.to_path_buf(),
                    kind: error.kind(),
                })?;
                return Ok(Self::Symlink {
                    target,
                    scratch: backup_path,
                });
            }
        }
        // Prefer hard-linking so `final_header` stays continuously visible with zero ENOENT gap
        // until `fs::rename(staged_header, final_header)` atomically swaps it.
        if fs::hard_link(final_header, &backup_path).is_err() {
            fs::copy(final_header, &backup_path).map_err(|error| LinkerError::Launch {
                driver: final_header.to_path_buf(),
                kind: error.kind(),
            })?;
        }
        Ok(Self::File(backup_path))
    }

    fn restore(self, final_header: &Path) {
        match self {
            Self::None => {
                let _ = fs::remove_file(final_header);
            }
            Self::File(backup_path) => {
                let _ = fs::rename(&backup_path, final_header);
            }
            #[cfg(unix)]
            Self::Symlink { target, scratch } => {
                let _ = fs::remove_file(&scratch);
                if std::os::unix::fs::symlink(&target, &scratch).is_ok() {
                    let _ = fs::rename(&scratch, final_header);
                }
            }
        }
    }
}

/// Atomically commits `(staged_header, staged_artifact)` to `(final_header, final_artifact)`.
/// Captures a non-destructive backup of any prior header (zero ENOENT gap for readers) and
/// rolls back `final_header` if the second rename fails.
fn commit_staged_library_pair(
    stage_dir: &Path,
    staged_header: &Path,
    final_header: &Path,
    staged_artifact: &Path,
    final_artifact: &Path,
) -> Result<(), LinkerError> {
    for destination in [final_header, final_artifact] {
        if destination.is_dir() {
            return Err(LinkerError::Launch {
                driver: destination.to_path_buf(),
                kind: io::ErrorKind::IsADirectory,
            });
        }
    }

    let backup_header = PriorHeaderBackup::capture(stage_dir, final_header)?;

    fs::rename(staged_header, final_header).map_err(|error| LinkerError::Launch {
        driver: final_header.to_path_buf(),
        kind: error.kind(),
    })?;

    if let Err(error) = fs::rename(staged_artifact, final_artifact) {
        backup_header.restore(final_header);
        return Err(LinkerError::Launch {
            driver: final_artifact.to_path_buf(),
            kind: error.kind(),
        });
    }

    Ok(())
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
}

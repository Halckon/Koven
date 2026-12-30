//! Host-native linker driver boundary.

use crate::run_control::{RunControl, RunOutcome};

use std::{
    io,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) const NATIVE_LINK_DRIVER: &str =
    lang_cli_kernel::linker_driver_args::native_link_driver_path(cfg!(target_os = "linux"));

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum LinkerError {
    Cancelled {
        signal: i32,
    },
    Launch {
        driver: PathBuf,
        kind: io::ErrorKind,
    },
    Failure {
        status: Option<i32>,
        stderr: Vec<u8>,
    },
}

/// Links one caller-owned native object into one caller-owned executable path.
pub(crate) fn link_native_object(
    object: &Path,
    executable: &Path,
    control: Option<&RunControl>,
) -> Result<(), LinkerError> {
    link_with_driver(Path::new(NATIVE_LINK_DRIVER), object, executable, control)
}

fn link_with_driver(
    driver: &Path,
    object: &Path,
    executable: &Path,
    control: Option<&RunControl>,
) -> Result<(), LinkerError> {
    let mut arguments = vec![
        object.as_os_str().to_owned(),
        "-o".into(),
        executable.as_os_str().to_owned(),
    ];
    // LLVM lowers dynamic floating-point remainder to libm on Linux.
    if lang_cli_kernel::linker_driver_args::needs_libm_flag(cfg!(target_os = "linux")) {
        arguments.push("-lm".into());
    }
    // run owns the cancellation scope until its private artifacts are cleaned.
    // build keeps its existing driver lifecycle without installing run handlers.
    let outcome = match control {
        Some(control) => control.output(driver, &arguments),
        None => Command::new(driver)
            .args(&arguments)
            .output()
            .map(RunOutcome::Completed),
    }
    .map_err(|error| LinkerError::Launch {
        driver: driver.to_path_buf(),
        kind: error.kind(),
    })?;
    let (cancelled_before, output) = match outcome {
        RunOutcome::CancelledBeforeStart(signal) => (Some(signal), None),
        RunOutcome::Completed(output) => (None, Some(output)),
    };
    let cancelled_after = control.and_then(RunControl::cancelled);
    let process_success = output
        .as_ref()
        .is_some_and(|completed| completed.status.success());
    match lang_cli_kernel::linker_outcome::decide_linker_outcome(
        cancelled_before,
        cancelled_after,
        process_success,
    ) {
        lang_cli_kernel::linker_outcome::LinkerDecision::Ok => Ok(()),
        lang_cli_kernel::linker_outcome::LinkerDecision::Cancelled(signal) => {
            Err(LinkerError::Cancelled { signal })
        }
        lang_cli_kernel::linker_outcome::LinkerDecision::Failed => {
            let output = output.expect("completed output on non-cancelled linker failure");
            Err(LinkerError::Failure {
                status: output.status.code(),
                stderr: output.stderr,
            })
        }
    }
}

mod c_library;

pub(crate) use c_library::{
    LibraryKind, LibraryPackageRequest, c_library_artifact_file_name,
    c_library_pkg_config_file_name, package_c_library,
};
#[cfg(test)]
use c_library::{safe_tool_path, shell_quote_if_needed};

pub(super) fn run_driver_command(
    driver: &Path,
    arguments: &[std::ffi::OsString],
    control: Option<&RunControl>,
) -> Result<(), LinkerError> {
    let outcome = match control {
        Some(control) => control.output(driver, arguments),
        None => Command::new(driver)
            .args(arguments)
            .output()
            .map(RunOutcome::Completed),
    }
    .map_err(|error| LinkerError::Launch {
        driver: driver.to_path_buf(),
        kind: error.kind(),
    })?;
    let (cancelled_before, output) = match outcome {
        RunOutcome::CancelledBeforeStart(signal) => (Some(signal), None),
        RunOutcome::Completed(output) => (None, Some(output)),
    };
    let cancelled_after = control.and_then(RunControl::cancelled);
    let process_success = output
        .as_ref()
        .is_some_and(|completed| completed.status.success());
    match lang_cli_kernel::linker_outcome::decide_linker_outcome(
        cancelled_before,
        cancelled_after,
        process_success,
    ) {
        lang_cli_kernel::linker_outcome::LinkerDecision::Ok => Ok(()),
        lang_cli_kernel::linker_outcome::LinkerDecision::Cancelled(signal) => {
            Err(LinkerError::Cancelled { signal })
        }
        lang_cli_kernel::linker_outcome::LinkerDecision::Failed => {
            let output = output.expect("completed output on non-cancelled linker failure");
            Err(LinkerError::Failure {
                status: output.status.code(),
                stderr: output.stderr,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::PathBuf,
        process::Command,
        sync::atomic::{AtomicU64, Ordering},
    };

    use super::{LinkerError, NATIVE_LINK_DRIVER, link_native_object, link_with_driver};

    static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn create() -> Self {
            let path = std::env::temp_dir().join(format!(
                "koven linker test-{}-{}",
                std::process::id(),
                NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("test directory must be creatable");
            Self(path)
        }

        fn join(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).expect("owned test directory must be removable");
        }
    }

    #[test]
    fn cancellation_during_linking_stops_the_tool_before_run() {
        let _serial = crate::run_control::tests::SIGNAL_TEST.lock().unwrap();
        let control = crate::run_control::RunControl::install().unwrap();
        let directory = TestDirectory::create();
        let script = directory.join("controlled-linker.sh");
        let executable = directory.join("program");
        // Signal only after the tool starts. Its bounded fallback makes the old
        // synchronous driver fail without hanging the test harness indefinitely.
        fs::write(
            &script,
            "kill -TERM \"$PPID\"; sleep 2; printf late > \"$2\"; exit 0\n",
        )
        .unwrap();
        let result = link_with_driver(
            std::path::Path::new("/bin/sh"),
            &script,
            &executable,
            Some(&control),
        );
        assert_eq!(control.cancelled(), Some(libc::SIGTERM));
        control.finish().unwrap();
        assert!(
            matches!(
                result,
                Err(LinkerError::Cancelled {
                    signal: libc::SIGTERM
                })
            ),
            "cancelled linker must not report success: {result:?}"
        );
        assert!(!executable.exists());
    }

    #[test]
    fn pending_cancellation_survives_compilation_and_prevents_link() {
        let _serial = crate::run_control::tests::SIGNAL_TEST.lock().unwrap();
        let control = crate::run_control::RunControl::install().unwrap();
        let directory = TestDirectory::create();
        let source = directory.join("main.ko");
        let object = directory.join("program.o");
        let executable = directory.join("program");
        fs::write(&source, "fun main(): Unit {}\n").unwrap();
        // SAFETY: SIGTERM has the live RunControl handler; raise targets this
        // test process, and this test holds the shared signal-state lock.
        assert_eq!(unsafe { libc::raise(libc::SIGTERM) }, 0);
        let result = crate::bootstrap::bootstrap_build(
            crate::bootstrap::BootstrapTarget {
                source: &source,
                source_root: None,
                entry: crate::bootstrap::BootstrapEntry::ConventionalMain,
                object: &object,
                executable: &executable,
            },
            Some(&control),
        );
        control.finish().unwrap();
        assert!(matches!(
            result,
            Err(crate::bootstrap::BootstrapError::Linker(
                LinkerError::Cancelled {
                    signal: libc::SIGTERM
                }
            ))
        ));
        assert!(object.is_file(), "the synchronous compilation actually ran");
        assert!(
            !executable.exists(),
            "pending cancellation must suppress linking"
        );
    }

    #[test]
    fn system_driver_links_one_object_without_shell() {
        let directory = TestDirectory::create();
        let source = directory.join("entry.c");
        let object = directory.join("entry.o");
        let executable = directory.join("entry");
        fs::write(&source, "int main(void) { return 0; }").expect("source write");
        let compile = Command::new(NATIVE_LINK_DRIVER)
            .args(["-c", "-x", "c"])
            .arg(&source)
            .arg("-o")
            .arg(&object)
            .output()
            .expect("clang must launch");
        assert!(
            compile.status.success(),
            "clang failed: {}",
            String::from_utf8_lossy(&compile.stderr)
        );

        link_native_object(&object, &executable, None).expect("link must succeed");
        assert!(object.exists());
        assert_eq!(
            Command::new(&executable)
                .output()
                .expect("run")
                .status
                .code(),
            Some(0)
        );
    }

    #[test]
    fn launch_and_link_failures_are_distinct_and_preserve_inputs() {
        let directory = TestDirectory::create();
        let object = directory.join("invalid.o");
        let executable = directory.join("invalid");
        fs::write(&object, b"not an object").expect("object write");
        let missing = directory.join("missing-driver");
        let _serial = crate::run_control::tests::SIGNAL_TEST.lock().unwrap();
        let control = crate::run_control::RunControl::install().unwrap();
        for scope in [None, Some(&control)] {
            assert!(matches!(
                link_with_driver(&missing, &object, &executable, scope),
                Err(LinkerError::Launch { driver, .. }) if driver == missing
            ));
            assert!(object.exists());

            assert!(matches!(
                link_native_object(&object, &executable, scope),
                Err(LinkerError::Failure { status: Some(_), stderr }) if !stderr.is_empty()
            ));
            assert!(object.exists());
        }
        control.finish().unwrap();
    }

    #[test]
    fn packages_static_and_shared_c_library_atomically_and_preserves_dist_on_failure() {
        use super::{LibraryKind, LibraryPackageRequest, package_c_library};
        use lang_codegen::c_abi::{
            CArgExtension, CLibraryExportPlan, CResultPlan, CScalarType, CTarget,
        };

        let directory = TestDirectory::create();
        let dist = directory.join("dist");
        let src = directory.join("lib_demo.c");
        let obj = directory.join("lib_demo.o");
        fs::write(
            &src,
            r#"#include <stdint.h>
static int32_t hidden_helper(int32_t a, int32_t b) { (void)b; return a; }
int32_t demo_first(int32_t a, int32_t b) { return hidden_helper(a, b); }
"#,
        )
        .expect("write C source");

        let compile = Command::new(NATIVE_LINK_DRIVER)
            .args(["-std=c11", "-O0", "-fno-lto", "-fPIC", "-c", "-x", "c"])
            .arg(&src)
            .args(["-o"])
            .arg(&obj)
            .output()
            .expect("compile object");
        assert!(compile.status.success());

        let plan = CLibraryExportPlan::from_signatures(
            CTarget::host().expect("supported host"),
            &[(
                "demo_first",
                &[CScalarType::Int32, CScalarType::Int32],
                CResultPlan::Direct {
                    ty: CScalarType::Int32,
                    extension: CArgExtension::None,
                },
            )],
        )
        .expect("export plan");

        let static_pkg = package_c_library(
            LibraryPackageRequest {
                object: &obj,
                export_plan: &plan,
                library_name: "demo_koven",
                header_name: "demo_koven_abi.h",
                header_guard: "KOVEN_DEMO_C_ABI_H",
                output_dir: &dist,
                kind: LibraryKind::StaticArchive,
                emit_pkg_config: false,
            },
            None,
        )
        .expect("package static archive");
        assert!(static_pkg.artifact_path.is_file());
        assert!(static_pkg.header_path.is_file());

        let shared_pkg = package_c_library(
            LibraryPackageRequest {
                object: &obj,
                export_plan: &plan,
                library_name: "demo_koven",
                header_name: "demo_koven_abi.h",
                header_guard: "KOVEN_DEMO_C_ABI_H",
                output_dir: &dist,
                kind: LibraryKind::SharedLibrary,
                emit_pkg_config: false,
            },
            None,
        )
        .expect("package shared library");
        assert!(shared_pkg.artifact_path.is_file());
        assert!(shared_pkg.link_instructions.contains("-Wl,-rpath,"));
        assert!(shared_pkg.link_instructions.contains("-ldemo_koven"));

        // Capture committed bytes before triggering a failing rebuild.
        let header_before = fs::read(&shared_pkg.header_path).expect("read header");
        let static_before = fs::read(&static_pkg.artifact_path).expect("read static");
        let shared_before = fs::read(&shared_pkg.artifact_path).expect("read shared");

        let broken_obj = directory.join("broken.o");
        fs::write(&broken_obj, b"not a valid object file").expect("write broken obj");
        let failed = package_c_library(
            LibraryPackageRequest {
                object: &broken_obj,
                export_plan: &plan,
                library_name: "demo_koven",
                header_name: "demo_koven_abi.h",
                header_guard: "KOVEN_DEMO_C_ABI_H",
                output_dir: &dist,
                kind: LibraryKind::SharedLibrary,
                emit_pkg_config: false,
            },
            None,
        );
        assert!(matches!(failed, Err(LinkerError::Failure { .. })));

        // Existing dist/ artifacts must be byte-for-byte preserved on failed rebuild.
        assert_eq!(fs::read(&shared_pkg.header_path).expect("h"), header_before);
        assert_eq!(
            fs::read(&static_pkg.artifact_path).expect("a"),
            static_before
        );
        assert_eq!(
            fs::read(&shared_pkg.artifact_path).expect("s"),
            shared_before
        );
    }

    #[test]
    fn package_c_library_creates_nested_output_dir_cleans_stage_dirs_and_formats_link_instructions()
    {
        use super::{LibraryKind, LibraryPackageRequest, package_c_library};
        use lang_codegen::c_abi::{
            CArgExtension, CLibraryExportPlan, CResultPlan, CScalarType, CTarget,
        };

        let directory = TestDirectory::create();
        let nested_out = directory.join("nested").join("a").join("b");
        let src = directory.join("hygiene.c");
        let obj = directory.join("hygiene.o");
        fs::write(
            &src,
            "#include <stdint.h>\nint32_t hyg_inc(int32_t x) { return x + 1; }\n",
        )
        .expect("write C source");

        let compile = Command::new(NATIVE_LINK_DRIVER)
            .args(["-std=c11", "-O0", "-fno-lto", "-fPIC", "-c", "-x", "c"])
            .arg(&src)
            .args(["-o"])
            .arg(&obj)
            .output()
            .expect("compile object");
        assert!(compile.status.success());

        let plan = CLibraryExportPlan::from_signatures(
            CTarget::host().expect("supported host"),
            &[(
                "hyg_inc",
                &[CScalarType::Int32],
                CResultPlan::Direct {
                    ty: CScalarType::Int32,
                    extension: CArgExtension::None,
                },
            )],
        )
        .expect("export plan");

        let assert_no_stage_dirs = |dir: &std::path::Path| {
            let leftovers: Vec<_> = fs::read_dir(dir)
                .expect("read output dir")
                .filter_map(|entry| entry.ok())
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with(".koven-stage-")
                })
                .collect();
            assert!(
                leftovers.is_empty(),
                "found leftover staging directories: {leftovers:?}"
            );
        };

        let static_pkg = package_c_library(
            LibraryPackageRequest {
                object: &obj,
                export_plan: &plan,
                library_name: "hygiene",
                header_name: "hygiene.h",
                header_guard: "KOVEN_HYGIENE_H",
                output_dir: &nested_out,
                kind: LibraryKind::StaticArchive,
                emit_pkg_config: false,
            },
            None,
        )
        .expect("package static into nested dir");
        assert_eq!(
            static_pkg.link_instructions,
            format!(
                "cc {} client.c {} -o client",
                super::shell_quote_if_needed(&format!("-I{}", nested_out.display())),
                super::shell_quote_if_needed(&static_pkg.artifact_path.display().to_string())
            )
        );
        assert_no_stage_dirs(&nested_out);

        let shared_pkg = package_c_library(
            LibraryPackageRequest {
                object: &obj,
                export_plan: &plan,
                library_name: "hygiene",
                header_name: "hygiene.h",
                header_guard: "KOVEN_HYGIENE_H",
                output_dir: &nested_out,
                kind: LibraryKind::SharedLibrary,
                emit_pkg_config: false,
            },
            None,
        )
        .expect("package shared into nested dir");
        assert_eq!(
            shared_pkg.link_instructions,
            format!(
                "cc {} client.c {} {} -lhygiene -o client",
                super::shell_quote_if_needed(&format!("-I{}", nested_out.display())),
                super::shell_quote_if_needed(&format!("-L{}", nested_out.display())),
                super::shell_quote_if_needed(&format!("-Wl,-rpath,{}", nested_out.display()))
            )
        );
        assert_no_stage_dirs(&nested_out);

        let corrupt_obj = directory.join("corrupt.o");
        fs::write(&corrupt_obj, b"corrupt").expect("write corrupt object");
        let failed = package_c_library(
            LibraryPackageRequest {
                object: &corrupt_obj,
                export_plan: &plan,
                library_name: "hygiene",
                header_name: "hygiene.h",
                header_guard: "KOVEN_HYGIENE_H",
                output_dir: &nested_out,
                kind: LibraryKind::SharedLibrary,
                emit_pkg_config: false,
            },
            None,
        );
        assert!(matches!(failed, Err(LinkerError::Failure { .. })));
        assert_no_stage_dirs(&nested_out);
    }

    #[test]
    fn shell_quote_if_needed_preserves_safe_args_and_quotes_spaces_and_apostrophes() {
        use super::{safe_tool_path, shell_quote_if_needed};
        use std::path::Path;

        assert_eq!(shell_quote_if_needed("-I/tmp/dist"), "-I/tmp/dist");
        assert_eq!(
            shell_quote_if_needed("-Wl,-rpath,/tmp/out_v1.2+build"),
            "-Wl,-rpath,/tmp/out_v1.2+build"
        );
        assert_eq!(
            shell_quote_if_needed("-I/tmp/my build/dist"),
            "'-I/tmp/my build/dist'"
        );
        assert_eq!(
            shell_quote_if_needed("/tmp/it's dist/libmath.a"),
            "'/tmp/it'\\''s dist/libmath.a'"
        );
        assert_eq!(shell_quote_if_needed(""), "''");
        assert_eq!(
            safe_tool_path(Path::new("-dist/liba.a")),
            Path::new("./-dist/liba.a")
        );
        assert_eq!(
            safe_tool_path(Path::new("dist/liba.a")),
            Path::new("dist/liba.a")
        );
        assert_eq!(
            safe_tool_path(Path::new("/-dist/liba.a")),
            Path::new("/-dist/liba.a")
        );
    }

    #[test]
    fn package_c_library_handles_comma_in_output_dir_using_xlinker_rpath() {
        use super::{LibraryKind, LibraryPackageRequest, package_c_library};
        use lang_codegen::c_abi::{
            CArgExtension, CLibraryExportPlan, CResultPlan, CScalarType, CTarget,
        };

        let directory = TestDirectory::create();
        let comma_out = directory.join("dist,v1");
        let src = directory.join("comma.c");
        let obj = directory.join("comma.o");
        fs::write(
            &src,
            "#include <stdint.h>\nint32_t comma_add(int32_t x) { return x + 5; }\n",
        )
        .expect("write C source");

        let compile = Command::new(NATIVE_LINK_DRIVER)
            .args(["-std=c11", "-O0", "-fno-lto", "-fPIC", "-c", "-x", "c"])
            .arg(&src)
            .args(["-o"])
            .arg(&obj)
            .output()
            .expect("compile object");
        assert!(compile.status.success());

        let plan = CLibraryExportPlan::from_signatures(
            CTarget::host().expect("supported host"),
            &[(
                "comma_add",
                &[CScalarType::Int32],
                CResultPlan::Direct {
                    ty: CScalarType::Int32,
                    extension: CArgExtension::None,
                },
            )],
        )
        .expect("export plan");

        let shared_pkg = package_c_library(
            LibraryPackageRequest {
                object: &obj,
                export_plan: &plan,
                library_name: "comma_lib",
                header_name: "comma_lib.h",
                header_guard: "KOVEN_COMMA_LIB_H",
                output_dir: &comma_out,
                kind: LibraryKind::SharedLibrary,
                emit_pkg_config: false,
            },
            None,
        )
        .expect("package shared library into comma-containing dir");
        assert!(shared_pkg.artifact_path.is_file());
        assert!(shared_pkg.header_path.is_file());
        assert!(
            shared_pkg
                .link_instructions
                .contains("-Xlinker -rpath -Xlinker "),
            "expected -Xlinker rpath for comma path, got: {}",
            shared_pkg.link_instructions
        );
    }

    #[test]
    fn package_c_library_refuses_directory_destination_without_partial_commit() {
        use super::{LibraryKind, LibraryPackageRequest, package_c_library};
        use lang_codegen::c_abi::{
            CArgExtension, CLibraryExportPlan, CResultPlan, CScalarType, CTarget,
        };

        let directory = TestDirectory::create();
        let dist = directory.join("dist");
        fs::create_dir_all(dist.join("libblocked.a")).expect("create blocking artifact dir");
        let existing_header = dist.join("blocked.h");
        fs::write(&existing_header, b"/* original header */\n").expect("write sentinel header");

        let src = directory.join("blocked.c");
        let obj = directory.join("blocked.o");
        fs::write(
            &src,
            "#include <stdint.h>\nint32_t blk(int32_t x) { return x; }\n",
        )
        .expect("write C source");
        let compile = Command::new(NATIVE_LINK_DRIVER)
            .args(["-std=c11", "-O0", "-fno-lto", "-fPIC", "-c", "-x", "c"])
            .arg(&src)
            .args(["-o"])
            .arg(&obj)
            .output()
            .expect("compile object");
        assert!(compile.status.success());

        let plan = CLibraryExportPlan::from_signatures(
            CTarget::host().expect("supported host"),
            &[(
                "blk",
                &[CScalarType::Int32],
                CResultPlan::Direct {
                    ty: CScalarType::Int32,
                    extension: CArgExtension::None,
                },
            )],
        )
        .expect("export plan");

        let err = package_c_library(
            LibraryPackageRequest {
                object: &obj,
                export_plan: &plan,
                library_name: "blocked",
                header_name: "blocked.h",
                header_guard: "KOVEN_BLOCKED_H",
                output_dir: &dist,
                kind: LibraryKind::StaticArchive,
                emit_pkg_config: false,
            },
            None,
        )
        .expect_err("blocking artifact dir must fail");
        assert!(
            matches!(
                err,
                LinkerError::Launch {
                    kind: std::io::ErrorKind::IsADirectory,
                    ..
                }
            ),
            "expected IsADirectory error, got: {err:?}"
        );
        assert_eq!(
            fs::read(&existing_header).expect("read sentinel header"),
            b"/* original header */\n",
            "existing header must not be partially overwritten when artifact destination is blocked"
        );
        let leftovers: Vec<_> = fs::read_dir(&dist)
            .expect("read dist")
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".koven-stage-")
            })
            .collect();
        assert!(leftovers.is_empty(), "leftover stage dirs: {leftovers:?}");
    }
}

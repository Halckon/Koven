//! CLI orchestration for `kovenc build <source.ko>|--project <project.toml>|--workspace <project.toml> --member <name> --lib-kind static|shared ...`.

use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use crate::{
    MessageFormat,
    bootstrap::{BootstrapError, prepare_single_source},
    format::CommandOutput,
    linker::{LibraryKind, LibraryPackageRequest, c_library_artifact_file_name, package_c_library},
    project_build::{ProjectBuildError, emit_project_c_library_object},
    project_command::{TemporaryDirectory, parse_selector},
    unit_build::{UnitBuildError, emit_c_library_object},
};

const LIB_BUILD_USAGE: &str = "\
usage: kovenc build <source.ko> [--source-root <dir>] --lib-kind <static|shared> \
--lib-name <name> --export <fn[:c_name]>... [--header-name <name.h>] --out-dir <dir>
       kovenc build --project <project.toml> --lib-kind <static|shared> \
--lib-name <name> --export <qualified-name[:c_name]>... [--header-name <name.h>] --out-dir <dir>
       kovenc build --workspace <project.toml> --member <name> --lib-kind <static|shared> \
--lib-name <name> --export <qualified-name[:c_name]>... [--header-name <name.h>] --out-dir <dir>\n";

enum LibraryInput {
    SingleFile {
        source: PathBuf,
        source_root: Option<PathBuf>,
    },
    Project {
        manifest: PathBuf,
    },
}

struct LibraryBuildArgs {
    input: LibraryInput,
    kind: LibraryKind,
    lib_name: String,
    header_name: String,
    exports: Vec<(String, String)>,
    out_dir: PathBuf,
}

pub(super) fn execute_library_build(
    arguments: &[OsString],
    message_format: MessageFormat,
) -> CommandOutput {
    let parsed = match parse_library_build_args(arguments) {
        Ok(parsed) => parsed,
        Err(message) => return usage_error(&message),
    };

    if parsed.out_dir.is_file() {
        return CommandOutput::error(format!(
            "error: --out-dir `{}` points to an existing file, expected a directory\n",
            parsed.out_dir.display()
        ));
    }
    if fs::symlink_metadata(&parsed.out_dir).is_ok_and(|meta| meta.file_type().is_symlink())
        && !parsed.out_dir.is_dir()
    {
        return CommandOutput::error(format!(
            "error: --out-dir `{}` is a dangling symlink, expected a directory\n",
            parsed.out_dir.display()
        ));
    }
    for ancestor in parsed.out_dir.ancestors().skip(1) {
        if !ancestor.as_os_str().is_empty() && ancestor.is_file() {
            return CommandOutput::error(format!(
                "error: --out-dir `{}` has non-directory ancestor `{}`\n",
                parsed.out_dir.display(),
                ancestor.display()
            ));
        }
    }

    let header_output = parsed.out_dir.join(&parsed.header_name);
    if header_output.is_dir() {
        return CommandOutput::error(format!(
            "error: header output path `{}` points to an existing directory\n",
            header_output.display()
        ));
    }
    let artifact_output = parsed
        .out_dir
        .join(c_library_artifact_file_name(&parsed.lib_name, parsed.kind));
    if artifact_output.is_dir() {
        return CommandOutput::error(format!(
            "error: library artifact path `{}` points to an existing directory\n",
            artifact_output.display()
        ));
    }

    let temp_dir = match TemporaryDirectory::create() {
        Ok(dir) => dir,
        Err(error) => {
            return CommandOutput::error(format!(
                "error: cannot create temporary build directory: {error}\n"
            ));
        }
    };
    let object_path = temp_dir.path().join(format!("{}.o", parsed.lib_name));

    let export_plan = match &parsed.input {
        LibraryInput::SingleFile {
            source,
            source_root,
        } => {
            if paths_overlap_existing_input(source, &header_output)
                || paths_overlap_existing_input(source, &artifact_output)
            {
                return CommandOutput::error(format!(
                    "error: library output path would overwrite source file `{}`\n",
                    source.display()
                ));
            }
            let prepared = match prepare_single_source(source, source_root.as_deref()) {
                Ok(prepared) => prepared,
                Err(error) => return render_bootstrap_error(error, message_format),
            };
            match emit_c_library_object(
                &prepared.snapshot,
                &prepared.types,
                prepared.source,
                &parsed.exports,
                &object_path,
            ) {
                Ok(plan) => plan,
                Err(error) => return render_unit_error(error, message_format),
            }
        }
        LibraryInput::Project { manifest } => {
            let mut project_exports = Vec::with_capacity(parsed.exports.len());
            for (raw_selector, c_name) in &parsed.exports {
                let selector = match parse_selector(&OsString::from(raw_selector)) {
                    Ok(selector) => selector,
                    Err(message) => return usage_error(&format!("{message}\n{LIB_BUILD_USAGE}")),
                };
                project_exports.push((selector, c_name.clone()));
            }
            let protected = [
                object_path.as_path(),
                header_output.as_path(),
                artifact_output.as_path(),
            ];
            match emit_project_c_library_object(
                manifest,
                &project_exports,
                &object_path,
                &protected,
            ) {
                Ok(plan) => plan,
                Err(error) => return render_project_error(error, message_format),
            }
        }
    };

    let header_guard = lang_codegen::c_abi::sanitize_library_header_guard(&parsed.lib_name);
    let packaged = match package_c_library(
        LibraryPackageRequest {
            object: &object_path,
            export_plan: &export_plan,
            library_name: &parsed.lib_name,
            header_name: &parsed.header_name,
            header_guard: &header_guard,
            output_dir: &parsed.out_dir,
            kind: parsed.kind,
        },
        None,
    ) {
        Ok(packaged) => packaged,
        Err(error) => {
            return CommandOutput::error(format!("error: library packaging failed: {error:?}\n"));
        }
    };

    CommandOutput::success(
        format!(
            "artifact: {}\nheader: {}\nlink: {}\n",
            packaged.artifact_path.display(),
            packaged.header_path.display(),
            packaged.link_instructions
        )
        .into_bytes(),
    )
}

fn split_flag_and_inline_value(arg: &OsString) -> (String, Option<OsString>) {
    let lossy = arg.to_string_lossy();
    if lossy.starts_with("--")
        && let Some((flag, value)) = lossy.split_once('=')
    {
        return (flag.to_owned(), Some(OsString::from(value)));
    }
    (lossy.into_owned(), None)
}

fn parse_library_build_args(arguments: &[OsString]) -> Result<LibraryBuildArgs, String> {
    let Some(first) = arguments.first() else {
        return Err(LIB_BUILD_USAGE.to_owned());
    };
    let (is_project, manifest_or_source, mut index) = if first == "--project" {
        let manifest = arguments
            .get(1)
            .filter(|arg| !arg.is_empty() && !arg.to_string_lossy().starts_with('-'))
            .ok_or_else(|| format!("missing value for `--project`\n{LIB_BUILD_USAGE}"))?;
        (true, PathBuf::from(manifest), 2)
    } else if let Some(rest) = first.to_string_lossy().strip_prefix("--project=") {
        if rest.is_empty() {
            return Err(format!("missing value for `--project`\n{LIB_BUILD_USAGE}"));
        }
        (true, PathBuf::from(rest), 1)
    } else if first.is_empty() || first.to_string_lossy().starts_with('-') {
        return Err(LIB_BUILD_USAGE.to_owned());
    } else {
        (false, PathBuf::from(first), 1)
    };

    let mut source_root = None;
    let mut kind = None;
    let mut lib_name = None;
    let mut header_name = None;
    let mut out_dir = None;
    let mut exports = Vec::new();
    let mut seen_c_names = BTreeSet::new();

    while index < arguments.len() {
        let (flag, inline_value) = split_flag_and_inline_value(&arguments[index]);
        let mut take_value = |flag_name: &str| -> Result<OsString, String> {
            if let Some(value) = inline_value.as_ref() {
                if value.is_empty() {
                    return Err(format!(
                        "missing value for `{flag_name}`\n{LIB_BUILD_USAGE}"
                    ));
                }
                index += 1;
                Ok(value.clone())
            } else {
                let value = arguments
                    .get(index + 1)
                    .ok_or_else(|| format!("missing value for `{flag_name}`\n{LIB_BUILD_USAGE}"))?;
                index += 2;
                Ok(value.clone())
            }
        };
        match flag.as_str() {
            "--source-root" => {
                if is_project {
                    return Err(format!(
                        "`--source-root` cannot be combined with `--project`\n{LIB_BUILD_USAGE}"
                    ));
                }
                if source_root.is_some() {
                    return Err(format!(
                        "duplicate option `--source-root`\n{LIB_BUILD_USAGE}"
                    ));
                }
                let value = take_value("--source-root")?;
                if value.is_empty() {
                    return Err(format!(
                        "missing value for `--source-root`\n{LIB_BUILD_USAGE}"
                    ));
                }
                source_root = Some(PathBuf::from(value));
            }
            "--lib-kind" => {
                if kind.is_some() {
                    return Err(format!("duplicate option `--lib-kind`\n{LIB_BUILD_USAGE}"));
                }
                let value = take_value("--lib-kind")?;
                let raw = value.to_string_lossy();
                kind = Some(match raw.as_ref() {
                    "static" => LibraryKind::StaticArchive,
                    "shared" => LibraryKind::SharedLibrary,
                    other => {
                        return Err(format!(
                            "unsupported --lib-kind `{other}`; expected `static` or `shared`\n{LIB_BUILD_USAGE}"
                        ));
                    }
                });
            }
            "--lib-name" => {
                if lib_name.is_some() {
                    return Err(format!("duplicate option `--lib-name`\n{LIB_BUILD_USAGE}"));
                }
                lib_name = Some(take_value("--lib-name")?.to_string_lossy().into_owned());
            }
            "--header-name" => {
                if header_name.is_some() {
                    return Err(format!(
                        "duplicate option `--header-name`\n{LIB_BUILD_USAGE}"
                    ));
                }
                header_name = Some(take_value("--header-name")?.to_string_lossy().into_owned());
            }
            "--out-dir" | "-o" => {
                if out_dir.is_some() {
                    return Err(format!("duplicate option `--out-dir`\n{LIB_BUILD_USAGE}"));
                }
                let value = take_value(&flag)?;
                if value.is_empty() {
                    return Err(format!("missing value for `{flag}`\n{LIB_BUILD_USAGE}"));
                }
                out_dir = Some(PathBuf::from(value));
            }
            "--export" => {
                let value = take_value("--export")?;
                let raw = value.to_string_lossy();
                let (koven_fn, c_name) = match raw.split_once(':') {
                    Some((k, c)) if !k.is_empty() && !c.is_empty() => (k.to_owned(), c.to_owned()),
                    Some(_) => {
                        return Err(format!(
                            "invalid --export `{raw}`; expected `<fn>` or `<fn>:<c_name>`\n{LIB_BUILD_USAGE}"
                        ));
                    }
                    None if !raw.is_empty() => {
                        if raw.contains('.') {
                            return Err(format!(
                                "qualified export `{raw}` requires an explicit C symbol name (`--export {raw}:<c_name>`)\n{LIB_BUILD_USAGE}"
                            ));
                        }
                        (raw.clone().into_owned(), raw.into_owned())
                    }
                    None => {
                        return Err(format!("empty --export value\n{LIB_BUILD_USAGE}"));
                    }
                };
                if let Err(err) = lang_codegen::c_abi::validate_c_export_symbol_name(&c_name) {
                    return Err(format!("{err}\n{LIB_BUILD_USAGE}"));
                }
                if !seen_c_names.insert(c_name.clone()) {
                    return Err(format!(
                        "duplicate C export symbol `{c_name}`\n{LIB_BUILD_USAGE}"
                    ));
                }
                exports.push((koven_fn, c_name));
            }
            other => {
                return Err(format!("unknown option `{other}`\n{LIB_BUILD_USAGE}"));
            }
        }
    }

    let kind = kind.ok_or_else(|| format!("missing --lib-kind\n{LIB_BUILD_USAGE}"))?;
    let lib_name = lib_name.ok_or_else(|| format!("missing --lib-name\n{LIB_BUILD_USAGE}"))?;
    validate_library_name(&lib_name)?;
    let out_dir = out_dir.ok_or_else(|| format!("missing --out-dir\n{LIB_BUILD_USAGE}"))?;
    if exports.is_empty() {
        return Err(format!(
            "at least one --export is required\n{LIB_BUILD_USAGE}"
        ));
    }
    let header_name = header_name.unwrap_or_else(|| format!("{lib_name}.h"));
    validate_header_name(&header_name)?;
    let artifact_file_name = c_library_artifact_file_name(&lib_name, kind);
    if header_name.eq_ignore_ascii_case(&artifact_file_name) {
        return Err(format!(
            "invalid --header-name `{header_name}`; collides with library artifact `{artifact_file_name}`\n{LIB_BUILD_USAGE}"
        ));
    }
    let header_guard = lang_codegen::c_abi::sanitize_library_header_guard(&lib_name);
    if seen_c_names.contains(&header_guard) {
        return Err(format!(
            "C export symbol `{header_guard}` collides with generated header guard macro\n{LIB_BUILD_USAGE}"
        ));
    }

    let input = if is_project {
        LibraryInput::Project {
            manifest: manifest_or_source,
        }
    } else {
        LibraryInput::SingleFile {
            source: manifest_or_source,
            source_root,
        }
    };

    Ok(LibraryBuildArgs {
        input,
        kind,
        lib_name,
        header_name,
        exports,
        out_dir,
    })
}

fn validate_library_name(name: &str) -> Result<(), String> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err(format!(
            "invalid --lib-name `{name}`; expected ASCII letters, digits, `_`, or `-` (must not start with `-`)\n{LIB_BUILD_USAGE}"
        ));
    };
    if !(first.is_ascii_alphanumeric() || first == '_')
        || !chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        return Err(format!(
            "invalid --lib-name `{name}`; expected ASCII letters, digits, `_`, or `-` (must not start with `-`)\n{LIB_BUILD_USAGE}"
        ));
    }
    Ok(())
}

fn validate_header_name(name: &str) -> Result<(), String> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err(format!(
            "invalid --header-name `{name}`; expected a plain filename without path separators\n{LIB_BUILD_USAGE}"
        ));
    };
    if !(first.is_ascii_alphanumeric() || first == '_')
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.ends_with('.')
        || !chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
    {
        return Err(format!(
            "invalid --header-name `{name}`; expected a plain filename without path separators\n{LIB_BUILD_USAGE}"
        ));
    }
    if Path::new(name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ko"))
    {
        return Err(format!(
            "invalid --header-name `{name}`; must not use the Koven source extension `.ko`\n{LIB_BUILD_USAGE}"
        ));
    }
    Ok(())
}

fn paths_overlap_existing_input(existing: &Path, candidate: &Path) -> bool {
    if existing == candidate {
        return true;
    }
    let Ok(existing_canon) = fs::canonicalize(existing) else {
        return false;
    };
    if let Ok(candidate_canon) = fs::canonicalize(candidate) {
        return existing_canon == candidate_canon;
    }
    if let (Some(parent), Some(file_name)) = (candidate.parent(), candidate.file_name()) {
        let parent_dir = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        if let Ok(parent_canon) = fs::canonicalize(parent_dir) {
            return existing_canon == parent_canon.join(file_name);
        }
    }
    false
}

fn usage_error(message: &str) -> CommandOutput {
    CommandOutput::error(format!("error: {message}"))
}

fn render_bootstrap_error(error: BootstrapError, message_format: MessageFormat) -> CommandOutput {
    match error {
        BootstrapError::Unit(unit_error) => render_unit_error(unit_error, message_format),
        other => CommandOutput::error(format!("error: {other}\n")),
    }
}

fn render_project_error(error: ProjectBuildError, message_format: MessageFormat) -> CommandOutput {
    match error {
        ProjectBuildError::Unit(unit_error) => render_unit_error(unit_error, message_format),
        other => CommandOutput::error(format!("error: project library build failed: {other}\n")),
    }
}

fn render_unit_error(error: UnitBuildError, message_format: MessageFormat) -> CommandOutput {
    match error {
        UnitBuildError::FrontendDiagnostics { human, json } => {
            let body = match message_format {
                MessageFormat::Human => human,
                MessageFormat::Json => json,
            };
            CommandOutput {
                status: 1,
                stdout: Vec::new(),
                stderr: body.into_bytes(),
            }
        }
        other => CommandOutput::error(format!("error: {other}\n")),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::parse_library_build_args;
    use lang_codegen::c_abi::sanitize_library_header_guard;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn header_guard_sanitizes_hyphens_into_valid_c_macro_identifier() {
        let math = sanitize_library_header_guard("my-math-2");
        assert!(math.starts_with("KOVEN_MY_MATH_2_") && math.ends_with("_H"));
        assert_ne!(
            sanitize_library_header_guard("foo-bar"),
            sanitize_library_header_guard("foo_bar")
        );
    }

    #[test]
    fn duplicate_single_value_library_flags_are_rejected() {
        let base = [
            "a.ko",
            "--lib-kind",
            "static",
            "--lib-name",
            "demo",
            "--export",
            "f",
            "--out-dir",
            "dist",
        ];
        for (extra, expected) in [
            (
                &["--lib-kind", "shared"][..],
                "duplicate option `--lib-kind`",
            ),
            (
                &["--lib-name", "other"][..],
                "duplicate option `--lib-name`",
            ),
            (&["-o", "dist2"][..], "duplicate option `--out-dir`"),
            (
                &["--header-name", "a.h", "--header-name", "b.h"][..],
                "duplicate option `--header-name`",
            ),
            (
                &["--source-root", "r1", "--source-root", "r2"][..],
                "duplicate option `--source-root`",
            ),
        ] {
            let mut full = base.to_vec();
            full.extend_from_slice(extra);
            let err = parse_library_build_args(&os(&full))
                .err()
                .expect("duplicate flag must fail");
            assert!(err.contains(expected), "got: {err}");
        }
    }

    #[test]
    fn missing_required_flags_and_invalid_names_are_rejected() {
        for (args, expected) in [
            (
                &[
                    "a.ko",
                    "--lib-name",
                    "demo",
                    "--export",
                    "f",
                    "--out-dir",
                    "dist",
                ][..],
                "missing --lib-kind",
            ),
            (
                &[
                    "a.ko",
                    "--lib-kind",
                    "static",
                    "--export",
                    "f",
                    "--out-dir",
                    "dist",
                ][..],
                "missing --lib-name",
            ),
            (
                &[
                    "a.ko",
                    "--lib-kind",
                    "static",
                    "--lib-name",
                    "demo",
                    "--export",
                    "f",
                ][..],
                "missing --out-dir",
            ),
            (
                &[
                    "a.ko",
                    "--lib-kind",
                    "static",
                    "--lib-name",
                    "demo",
                    "--out-dir",
                    "dist",
                ][..],
                "at least one --export is required",
            ),
            (
                &[
                    "a.ko",
                    "--lib-kind",
                    "static",
                    "--lib-name",
                    "bad name",
                    "--export",
                    "f",
                    "--out-dir",
                    "dist",
                ][..],
                "invalid --lib-name",
            ),
            (
                &[
                    "a.ko",
                    "--lib-kind",
                    "static",
                    "--lib-name",
                    "demo",
                    "--header-name",
                    "sub/bad.h",
                    "--export",
                    "f",
                    "--out-dir",
                    "dist",
                ][..],
                "invalid --header-name",
            ),
            (
                &[
                    "a.ko",
                    "--lib-kind",
                    "static",
                    "--lib-name",
                    "demo",
                    "--header-name",
                    ".",
                    "--export",
                    "f",
                    "--out-dir",
                    "dist",
                ][..],
                "invalid --header-name",
            ),
        ] {
            let err = parse_library_build_args(&os(args))
                .err()
                .expect("invalid invocation must fail");
            assert!(err.contains(expected), "args={args:?}, got: {err}");
        }
    }

    #[test]
    fn rejects_leading_dash_or_dot_and_whitespace_in_lib_and_header_names() {
        for bad_lib in ["-evil", "---", "bad name", ""] {
            let args = [
                "a.ko",
                "--lib-kind",
                "static",
                "--lib-name",
                bad_lib,
                "--export",
                "f",
                "--out-dir",
                "dist",
            ];
            let err = parse_library_build_args(&os(&args))
                .err()
                .expect("invalid --lib-name must fail");
            assert!(
                err.contains("invalid --lib-name"),
                "lib={bad_lib:?}, got: {err}"
            );
        }

        for bad_header in [
            "-flag.h",
            ".hidden.h",
            "a..b.h",
            "space name.h",
            "sub/a.h",
            "sub\\a.h",
            "api.ko",
            "API.KO",
            "api.",
        ] {
            let args = [
                "a.ko",
                "--lib-kind",
                "static",
                "--lib-name",
                "demo",
                "--header-name",
                bad_header,
                "--export",
                "f",
                "--out-dir",
                "dist",
            ];
            let err = parse_library_build_args(&os(&args))
                .err()
                .expect("invalid --header-name must fail");
            assert!(
                err.contains("invalid --header-name"),
                "header={bad_header:?}, got: {err}"
            );
        }

        // Valid names with internal hyphens, underscores, digits, and dots remain accepted.
        let ok = parse_library_build_args(&os(&[
            "a.ko",
            "--lib-kind",
            "static",
            "--lib-name",
            "my-math_2",
            "--header-name",
            "api.v1-rc.h",
            "--export",
            "f",
            "--out-dir",
            "dist",
        ]))
        .expect("valid hyphenated lib and dotted header names must parse");
        assert_eq!(ok.lib_name, "my-math_2");
        assert_eq!(ok.header_name, "api.v1-rc.h");
    }

    #[test]
    fn equals_syntax_flags_parse_and_enforce_duplicates_and_non_empty_values() {
        let single = parse_library_build_args(&os(&[
            "src/a.ko",
            "--source-root=src",
            "--lib-kind=shared",
            "--lib-name=eq_demo",
            "--header-name=eq_api.h",
            "--export=add:eq_add",
            "--export=sub",
            "--out-dir=rel_dist",
        ]))
        .expect("single-file --flag=value invocation must parse");
        assert_eq!(single.lib_name, "eq_demo");
        assert_eq!(single.header_name, "eq_api.h");
        assert_eq!(
            single.exports,
            vec![
                ("add".to_owned(), "eq_add".to_owned()),
                ("sub".to_owned(), "sub".to_owned())
            ]
        );

        let project = parse_library_build_args(&os(&[
            "--project=project.toml",
            "--lib-kind=static",
            "--lib-name=proj_eq",
            "--export=api.add:proj_add",
            "--out-dir=dist",
        ]))
        .expect("--project=... invocation must parse");
        assert_eq!(project.lib_name, "proj_eq");

        // Mixed space and equals duplicate must still be rejected.
        let dup_err = parse_library_build_args(&os(&[
            "a.ko",
            "--lib-kind=static",
            "--lib-name",
            "a",
            "--lib-name=b",
            "--export=f",
            "--out-dir=dist",
        ]))
        .err()
        .expect("mixed duplicate --lib-name must fail");
        assert!(
            dup_err.contains("duplicate option `--lib-name`"),
            "{dup_err}"
        );

        // Empty inline values must fail cleanly.
        for (args, expected) in [
            (
                &[
                    "--project=",
                    "--lib-kind=static",
                    "--lib-name=a",
                    "--export=f",
                    "--out-dir=d",
                ][..],
                "missing value for `--project`",
            ),
            (
                &[
                    "a.ko",
                    "--lib-kind=",
                    "--lib-name=a",
                    "--export=f",
                    "--out-dir=d",
                ][..],
                "missing value for `--lib-kind`",
            ),
            (
                &[
                    "a.ko",
                    "--lib-kind=static",
                    "--lib-name=a",
                    "--export=",
                    "--out-dir=d",
                ][..],
                "missing value for `--export`",
            ),
        ] {
            let err = parse_library_build_args(&os(args))
                .err()
                .expect("empty inline flag value must fail");
            assert!(err.contains(expected), "args={args:?}, got: {err}");
        }
    }

    #[test]
    fn rejects_invalid_reserved_and_duplicate_c_export_names_early() {
        let demo_guard = format!("f:{}", sanitize_library_header_guard("demo"));
        for (export_arg, expected) in [
            ("f:123bad", "invalid C export identifier"),
            ("f:my-bad", "invalid C export identifier"),
            ("f:int", "invalid C export identifier"),
            ("f:return", "invalid C export identifier"),
            ("f:class", "invalid C export identifier"),
            ("f:namespace", "invalid C export identifier"),
            ("f:nullptr", "invalid C export identifier"),
            ("f:main", "conflicts with process entry"),
            ("f:koven_rt", "conflicts with Koven runtime"),
            ("f:malloc", "conflicts with Koven runtime"),
            ("f:KOVEN_API", "conflicts with Koven runtime"),
            ("f:int32_t", "conflicts with Koven runtime"),
            ("f:intmax_t", "conflicts with Koven runtime"),
            ("f:INT32_MAX", "conflicts with Koven runtime"),
            (
                demo_guard.as_str(),
                "collides with generated header guard macro",
            ),
        ] {
            let err = parse_library_build_args(&os(&[
                "a.ko",
                "--lib-kind=static",
                "--lib-name=demo",
                "--export",
                export_arg,
                "--out-dir=dist",
            ]))
            .err()
            .expect("invalid or reserved C export symbol must fail early");
            assert!(
                err.contains(expected),
                "export={export_arg}, expected `{expected}`, got: {err}"
            );
        }

        let dup_err = parse_library_build_args(&os(&[
            "a.ko",
            "--lib-kind=static",
            "--lib-name=demo",
            "--export=f1:shared_sym",
            "--export=f2:shared_sym",
            "--out-dir=dist",
        ]))
        .err()
        .expect("duplicate C export symbol must fail early");
        assert!(
            dup_err.contains("duplicate C export symbol `shared_sym`"),
            "{dup_err}"
        );
    }

    #[test]
    fn rejects_header_name_colliding_with_library_artifact_filename() {
        for static_header in ["libdemo.a", "LIBDEMO.A"] {
            let static_err = parse_library_build_args(&os(&[
                "a.ko",
                "--lib-kind=static",
                "--lib-name=demo",
                &format!("--header-name={static_header}"),
                "--export=f",
                "--out-dir=dist",
            ]))
            .err()
            .expect("static header collision must fail");
            assert!(
                static_err.contains("collides with library artifact `libdemo.a`"),
                "header={static_header}, got: {static_err}"
            );
        }

        let shared_artifact = if cfg!(target_os = "macos") {
            "libdemo.dylib"
        } else {
            "libdemo.so"
        };
        for shared_header in [
            shared_artifact.to_owned(),
            shared_artifact.to_ascii_uppercase(),
        ] {
            let shared_err = parse_library_build_args(&os(&[
                "a.ko",
                "--lib-kind=shared",
                "--lib-name=demo",
                &format!("--header-name={shared_header}"),
                "--export=f",
                "--out-dir=dist",
            ]))
            .err()
            .expect("shared header collision must fail");
            assert!(
                shared_err.contains(&format!(
                    "collides with library artifact `{shared_artifact}`"
                )),
                "header={shared_header}, got: {shared_err}"
            );
        }
    }

    #[test]
    fn rejects_empty_space_separated_project_source_root_and_out_dir_values() {
        for (args, expected) in [
            (
                &[
                    "",
                    "--lib-kind",
                    "static",
                    "--lib-name",
                    "demo",
                    "--export",
                    "f",
                    "--out-dir",
                    "dist",
                ][..],
                "usage: kovenc build",
            ),
            (
                &[
                    "--project",
                    "",
                    "--lib-kind",
                    "static",
                    "--lib-name",
                    "demo",
                    "--export",
                    "f",
                    "--out-dir",
                    "dist",
                ][..],
                "missing value for `--project`",
            ),
            (
                &[
                    "a.ko",
                    "--source-root",
                    "",
                    "--lib-kind",
                    "static",
                    "--lib-name",
                    "demo",
                    "--export",
                    "f",
                    "--out-dir",
                    "dist",
                ][..],
                "missing value for `--source-root`",
            ),
            (
                &[
                    "a.ko",
                    "--lib-kind",
                    "static",
                    "--lib-name",
                    "demo",
                    "--export",
                    "f",
                    "--out-dir",
                    "",
                ][..],
                "missing value for `--out-dir`",
            ),
        ] {
            let err = parse_library_build_args(&os(args))
                .err()
                .expect("empty path flag value must fail");
            assert!(err.contains(expected), "args={args:?}, got: {err}");
        }
    }
}

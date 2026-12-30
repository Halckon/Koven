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
    linker::{
        LibraryKind, LibraryPackageRequest, c_library_artifact_file_name,
        c_library_pkg_config_file_name, package_c_library,
    },
    project_build::{ProjectBuildError, emit_project_c_library_object},
    project_command::{TemporaryDirectory, parse_selector},
    unit_build::{UnitBuildError, emit_c_library_object},
};

const LIB_BUILD_USAGE: &str = "\
usage: kovenc build <source.ko> [--source-root <dir>] --lib-kind <static|shared> \
--lib-name <name> --export <fn[:c_name]>... [--header-name <name.h>] [--emit-pkg-config] --out-dir <dir>
       kovenc build --project <project.toml> [--c-library] [--lib-kind <static|shared>] \
[--lib-name <name>] [--export <qualified-name[:c_name]>...] [--header-name <name.h>] [--emit-pkg-config] [--out-dir <dir>]
       kovenc build --workspace <project.toml> --member <name> [--c-library] [--lib-kind <static|shared>] \
[--lib-name <name>] [--export <qualified-name[:c_name]>...] [--header-name <name.h>] [--emit-pkg-config] [--out-dir <dir>]\n";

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
    emit_pkg_config: bool,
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
    let pkg_config_output = parsed.emit_pkg_config.then(|| {
        parsed
            .out_dir
            .join(c_library_pkg_config_file_name(&parsed.lib_name))
    });
    if let Some(pc_path) = pkg_config_output.as_ref()
        && pc_path.is_dir()
    {
        return CommandOutput::error(format!(
            "error: pkg-config output path `{}` points to an existing directory\n",
            pc_path.display()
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
                || pkg_config_output
                    .as_deref()
                    .is_some_and(|pc| paths_overlap_existing_input(source, pc))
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
            let mut protected = vec![
                object_path.as_path(),
                header_output.as_path(),
                artifact_output.as_path(),
            ];
            if let Some(pc_path) = pkg_config_output.as_deref() {
                protected.push(pc_path);
            }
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
            emit_pkg_config: parsed.emit_pkg_config,
        },
        None,
    ) {
        Ok(packaged) => packaged,
        Err(error) => {
            return CommandOutput::error(format!("error: library packaging failed: {error:?}\n"));
        }
    };

    let mut stdout = format!(
        "artifact: {}\nheader: {}\n",
        packaged.artifact_path.display(),
        packaged.header_path.display(),
    );
    if let Some(pc_path) = packaged.pkg_config_path.as_ref() {
        stdout.push_str(&format!("pkg_config: {}\n", pc_path.display()));
    }
    stdout.push_str(&format!("link: {}\n", packaged.link_instructions));
    CommandOutput::success(stdout.into_bytes())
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
    let mut c_library_flag = false;
    let mut emit_pkg_config = false;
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
            "--c-library" => {
                if !is_project {
                    return Err(format!(
                        "`--c-library` can only be used with `--project` or `--workspace --member`\n{LIB_BUILD_USAGE}"
                    ));
                }
                if inline_value.is_some() {
                    return Err(format!(
                        "option `--c-library` does not take a value\n{LIB_BUILD_USAGE}"
                    ));
                }
                if c_library_flag {
                    return Err(format!("duplicate option `--c-library`\n{LIB_BUILD_USAGE}"));
                }
                c_library_flag = true;
                index += 1;
            }
            "--emit-pkg-config" => {
                if inline_value.is_some() {
                    return Err(format!(
                        "option `--emit-pkg-config` does not take a value\n{LIB_BUILD_USAGE}"
                    ));
                }
                if emit_pkg_config {
                    return Err(format!(
                        "duplicate option `--emit-pkg-config`\n{LIB_BUILD_USAGE}"
                    ));
                }
                emit_pkg_config = true;
                index += 1;
            }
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
                kind = Some(parse_library_kind(&value.to_string_lossy())?);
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
                let (koven_fn, c_name) =
                    parse_export_spec(&value.to_string_lossy(), &mut seen_c_names)?;
                exports.push((koven_fn, c_name));
            }
            other => {
                return Err(format!("unknown option `{other}`\n{LIB_BUILD_USAGE}"));
            }
        }
    }

    if is_project && (c_library_flag || manifest_or_source.exists()) {
        let manifest_cfg = crate::project::load_c_library_manifest(&manifest_or_source)
            .map_err(|error| format!("project library build failed: {error}\n"))?;
        if let Some(cfg) = manifest_cfg {
            if kind.is_none()
                && let Some(raw_kind) = cfg.kind.as_deref()
            {
                kind = Some(parse_library_kind(raw_kind)?);
            }
            if lib_name.is_none() {
                lib_name = cfg.name;
            }
            if header_name.is_none() {
                header_name = cfg.header_name;
            }
            if out_dir.is_none()
                && let Some(rel_out_dir) = cfg.out_dir
            {
                let base = manifest_or_source
                    .parent()
                    .filter(|dir| !dir.as_os_str().is_empty())
                    .unwrap_or(Path::new("."));
                out_dir = Some(base.join(rel_out_dir));
            }
            if exports.is_empty() {
                for raw_export in &cfg.exports {
                    let (koven_fn, c_name) = parse_export_spec(raw_export, &mut seen_c_names)?;
                    exports.push((koven_fn, c_name));
                }
            }
            emit_pkg_config |= cfg.pkg_config;
        } else if c_library_flag {
            return Err(format!(
                "manifest `{}` does not declare a `[c-library]` section\n{LIB_BUILD_USAGE}",
                manifest_or_source.display()
            ));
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
    if emit_pkg_config {
        let pc_file_name = c_library_pkg_config_file_name(&lib_name);
        if header_name.eq_ignore_ascii_case(&pc_file_name) {
            return Err(format!(
                "invalid --header-name `{header_name}`; collides with pkg-config file `{pc_file_name}`\n{LIB_BUILD_USAGE}"
            ));
        }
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
        emit_pkg_config,
    })
}

fn parse_library_kind(raw: &str) -> Result<LibraryKind, String> {
    match raw {
        "static" => Ok(LibraryKind::StaticArchive),
        "shared" => Ok(LibraryKind::SharedLibrary),
        other => Err(format!(
            "unsupported --lib-kind `{other}`; expected `static` or `shared`\n{LIB_BUILD_USAGE}"
        )),
    }
}

fn parse_export_spec(
    raw: &str,
    seen_c_names: &mut BTreeSet<String>,
) -> Result<(String, String), String> {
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
            (raw.to_owned(), raw.to_owned())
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
    Ok((koven_fn, c_name))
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
    const RESERVED_STANDARD_HEADERS: &[&str] = &["stdint.h", "stdbool.h", "stddef.h"];
    if RESERVED_STANDARD_HEADERS
        .iter()
        .any(|reserved| name.eq_ignore_ascii_case(reserved))
    {
        return Err(format!(
            "invalid --header-name `{name}`; must not shadow required C standard header `{name}`\n{LIB_BUILD_USAGE}"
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
#[path = "c_library_command_tests.rs"]
mod tests;

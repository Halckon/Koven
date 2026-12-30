//! Select member projects for checking, building, running, testing and graph export.
use std::{ffi::OsString, io::Write, path::Path};

use lang_cli_kernel::subcommand_dispatch::SubcommandRoute;

use crate::{
    MessageFormat, check_command, format::CommandOutput, project, warn_missing_language_version,
};

pub(super) enum Selection {
    Project(Vec<OsString>),
    Checked(CommandOutput),
}

pub(super) fn select(
    route: SubcommandRoute,
    arguments: &[OsString],
    format: MessageFormat,
    stderr: &mut dyn Write,
) -> Result<Selection, CommandOutput> {
    let usage = || {
        if route == SubcommandRoute::Test {
            return CommandOutput::error(format!(
                "error: expected one workspace member\n{}\n",
                crate::test_command::USAGE
            ));
        }
        if route == SubcommandRoute::SourceSet {
            return CommandOutput::error(String::from(
                "error: expected `source-set --workspace <project.toml> [--member <name>] --graph`\n",
            ));
        }
        CommandOutput::error(String::from(
            "error: expected `check --workspace <project.toml> [--member <name>]` or `build|run --workspace <project.toml> --member <name> (--entry ... | --lib-kind ...)`\n",
        ))
    };
    let (manifest, tail): (std::path::PathBuf, &[OsString]) = match arguments.first() {
        Some(first) if first == "--workspace" => {
            let Some((manifest, tail)) = arguments.get(1..).and_then(|args| args.split_first())
            else {
                return Err(usage());
            };
            if manifest.is_empty() || manifest.to_string_lossy().starts_with('-') {
                return Err(usage());
            }
            (std::path::PathBuf::from(manifest), tail)
        }
        Some(first) => {
            let lossy = first.to_string_lossy();
            let Some(rest_val) = lossy
                .strip_prefix("--workspace=")
                .filter(|s| !s.is_empty() && !s.starts_with('-'))
            else {
                return Err(usage());
            };
            (
                std::path::PathBuf::from(rest_val),
                arguments.get(1..).unwrap_or(&[]),
            )
        }
        None => return Err(usage()),
    };
    let (selection, rest): (Option<String>, &[OsString]) = match tail {
        [flag, name, rest @ ..] if flag == "--member" => {
            let name = name
                .to_str()
                .filter(|s| !s.is_empty() && !s.starts_with('-'))
                .ok_or_else(usage)?;
            (Some(name.to_owned()), rest)
        }
        [first, rest @ ..] if first.to_string_lossy().starts_with("--member=") => {
            let lossy = first.to_string_lossy();
            let name = lossy
                .strip_prefix("--member=")
                .filter(|s| !s.is_empty() && !s.starts_with('-'))
                .ok_or_else(usage)?;
            (Some(name.to_owned()), rest)
        }
        _ if matches!(route, SubcommandRoute::Check | SubcommandRoute::SourceSet) => (None, tail),
        _ => return Err(usage()),
    };
    if (route == SubcommandRoute::Check && !rest.is_empty())
        || (route == SubcommandRoute::SourceSet && !matches!(rest, [flag] if flag == "--graph"))
    {
        return Err(usage());
    }
    let members = project::load_workspace_members(Path::new(&manifest))
        .map_err(|e| CommandOutput::error(format!("error: workspace: {e}\n")))?;
    let selected = if let Some(name) = selection.as_deref() {
        let (_, path) = members
            .iter()
            .find(|(member, _)| member == name)
            .ok_or_else(|| {
                CommandOutput::error(format!("error: unknown workspace member {name:?}\n"))
            })?;
        Some(path)
    } else if route == SubcommandRoute::SourceSet {
        // Mixed workspaces include their manifest. Pure members are sorted by project name.
        let (_, path) = members
            .iter()
            .find(|(_, path)| path == manifest.as_path())
            .or_else(|| members.first())
            .ok_or_else(usage)?;
        Some(path)
    } else {
        None
    };
    if let Some(path) = selected {
        let mut args = vec![OsString::from("--project"), path.as_os_str().to_owned()];
        args.extend_from_slice(rest);
        return Ok(Selection::Project(args));
    }
    let mut output = CommandOutput::success(Vec::new());
    for (_name, path) in members {
        let args = [OsString::from("--project"), path.into_os_string()];
        warn_missing_language_version(route, format, &args, stderr);
        let checked = check_command::check_workspace_member(Path::new(&args[1]), format);
        output.status = output.status.max(checked.status);
        output.stderr.extend(checked.stderr);
    }
    Ok(Selection::Checked(output))
}

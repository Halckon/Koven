//! Select member projects for the existing check/build/run pipelines.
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
        CommandOutput::error(String::from(
            "error: expected `check --workspace <project.toml> [--member <name>]` or `build|run --workspace <project.toml> --member <name> --entry ...`\n",
        ))
    };
    let Some((manifest, tail)) = arguments.get(1..).and_then(|args| args.split_first()) else {
        return Err(usage());
    };
    if manifest.to_string_lossy().starts_with('-') {
        return Err(usage());
    }
    let selection = match tail {
        [] if route == SubcommandRoute::Check => None,
        [flag, name, rest @ ..]
            if flag == "--member" && (route != SubcommandRoute::Check || rest.is_empty()) =>
        {
            let name = name
                .to_str()
                .filter(|s| !s.is_empty() && !s.starts_with('-'))
                .ok_or_else(usage)?;
            Some((name, rest))
        }
        _ => return Err(usage()),
    };
    let members = project::load_workspace_members(Path::new(manifest))
        .map_err(|e| CommandOutput::error(format!("error: workspace: {e}\n")))?;
    if let Some((name, rest)) = selection {
        let (_, manifest) = members
            .into_iter()
            .find(|(member, _)| member == name)
            .ok_or_else(|| {
                CommandOutput::error(format!("error: unknown workspace member {name:?}\n"))
            })?;
        let mut args = vec![OsString::from("--project"), manifest.into_os_string()];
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

//! 项目工具准备锁定源码。编译、运行与检查继续交给同目录的 kovenc。
use lang_cli::project::{self, Preparation};
use lang_cli::project_preflight::{parse_selector, preflight_output};
use std::ffi::{CString, OsString};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::{env, io};

const HELP: &str = "\
usage: koven resolve <selection>
       koven update <name> <selection>
       koven fetch <selection>
       koven package --project <project.toml> --registry <url> --version <version> -o <new-directory>
       koven vendor <selection> -o <new-directory>
       koven build [--offline] <selection> --entry <name> -o <executable>

selection: --project <project.toml> | --workspace <project.toml> --member <name>
Other commands use the bundled kovenc. Run kovenc help for compiler options.";

/// 与 LSP 一样只使用同目录编译器。误装驱动副本或链接时，阻止重复 exec。
fn compiler_path(tool: &Path) -> io::Result<PathBuf> {
    let compiler = tool.with_file_name("kovenc");
    if tool == compiler || compiler.canonicalize()? == tool {
        return Err(io::Error::other("compiler resolves to the project driver"));
    }
    Ok(compiler)
}

fn main() -> ExitCode {
    // exec 保留标准流、退出状态和信号处理，run 无需第二个进程监督者。
    let error = match env::current_exe().and_then(|tool| compiler_path(&tool)) {
        Ok(compiler) => {
            let mut args = env::args_os().skip(1).collect();
            match dispatch(&mut args) {
                Ok(true) => return ExitCode::SUCCESS,
                Ok(false) => Command::new(compiler).args(args).exec(),
                Err(detail) => {
                    eprintln!("error: {detail}");
                    return ExitCode::from(2);
                }
            }
        }
        Err(error) => error,
    };
    eprintln!("error: koven could not launch the bundled kovenc: {error}");
    ExitCode::from(2)
}

#[test]
fn driver_installed_as_compiler_cannot_launch_itself() {
    assert_eq!(
        compiler_path(Path::new("bin/kovenc")).unwrap_err().kind(),
        io::ErrorKind::Other
    );
}

fn value(arg: &OsString) -> bool {
    !arg.is_empty() && !arg.to_string_lossy().starts_with('-')
}

fn root(args: &[OsString]) -> Result<PathBuf, String> {
    match args {
        [flag, path] if flag == "--project" && value(path) => Ok(path.into()),
        [flag, path, member, name]
            if flag == "--workspace" && member == "--member" && value(path) && value(name) =>
        {
            project::load_workspace_members(Path::new(path))
                .map_err(|e| e.to_string())?
                .into_iter()
                .find(|(n, _)| name.to_str() == Some(n))
                .map(|(_, p)| p)
                .ok_or("unknown workspace member".into())
        }
        _ => Err(HELP.into()),
    }
}

// This read-only hint only decides whether to prefetch. kovenc still reserves
// a private staging directory and reports the real OS error in its own process.
fn can_stage(parent: &Path) -> bool {
    if !parent.is_dir() {
        return false;
    }
    let Ok(path) = CString::new(parent.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: path is NUL-terminated and lives through this synchronous POSIX call.
    unsafe {
        libc::faccessat(
            libc::AT_FDCWD,
            path.as_ptr(),
            libc::W_OK | libc::X_OK,
            libc::AT_EACCESS,
        ) == 0
    }
}

// Only the project tool can select versions. All read-only commands simply exec kovenc.
fn dispatch(args: &mut Vec<OsString>) -> Result<bool, String> {
    let offset = usize::from(
        args.first()
            .is_some_and(|a| a == "--message-format=human" || a == "--message-format=json"),
    );
    let Some((cmd, tail)) = args[offset..].split_first() else {
        return Ok(false);
    };
    let (mode, selection) = match cmd.to_str() {
        Some("help" | "--help") if tail.is_empty() => {
            println!("{HELP}");
            return Ok(true);
        }
        Some("resolve") => (Preparation::Resolve, tail),
        Some("fetch") => (Preparation::Fetch, tail),
        Some("package") => {
            let [
                project,
                path,
                source,
                registry,
                release,
                version,
                flag,
                output,
            ] = tail
            else {
                return Err(HELP.into());
            };
            if project != "--project"
                || source != "--registry"
                || release != "--version"
                || flag != "-o"
                || ![path, registry, version, output].into_iter().all(value)
            {
                return Err(HELP.into());
            }
            lang_cli::package::registry::package(
                Path::new(path),
                registry.to_str().ok_or(HELP)?,
                version.to_str().ok_or(HELP)?,
                Path::new(output),
            )?;
            return Ok(true);
        }
        Some("vendor") => {
            let [selection @ .., flag, output] = tail else {
                return Err(HELP.into());
            };
            if flag != "-o" || !value(output) {
                return Err(HELP.into());
            }
            (Preparation::Vendor(Path::new(output)), selection)
        }
        Some("update") => {
            let (name, rest) = tail.split_first().filter(|(n, _)| value(n)).ok_or(HELP)?;
            (Preparation::Update(name.to_str().ok_or(HELP)?), rest)
        }

        Some("build") => {
            // Let kovenc handle offline builds, single files and invalid compiler arguments.
            if tail.first().is_some_and(|s| s == "--offline") {
                args.remove(offset + 1);
                return Ok(false);
            }
            if tail.last().is_some_and(|s| s == "--offline") {
                args.pop();
                return Ok(false);
            }
            if let [selection @ .., entry, name, output, path] = tail
                && entry == "--entry"
                && value(name)
                && output == "-o"
                && value(path)
                && selection
                    .first()
                    .is_some_and(|s| s == "--project" || s == "--workspace")
                && let Ok(manifest) = root(selection)
                && parse_selector(name).is_ok()
                && manifest != Path::new(path)
                && preflight_output(Path::new(path)).is_ok_and(can_stage)
            {
                project::prepare(&manifest, Preparation::Build)?;
            }
            return Ok(false);
        }
        _ => return Ok(false),
    };
    project::prepare(&root(selection)?, mode)?;
    Ok(true)
}

//! 项目工具的本地入口。由同套 kovenc 解析参数、加载项目和运行编译管线。
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::{env, io};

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
        Ok(compiler) => Command::new(compiler).args(env::args_os().skip(1)).exec(),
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

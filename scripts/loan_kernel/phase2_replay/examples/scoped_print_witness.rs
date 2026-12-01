//! 将指定调用序列的输出字面量写成可单独执行的 Koven 程序，保留原始转义。
// 独立示例和集成测试复用同一投影器，示例只调用输出区间入口。
#[allow(dead_code, unused_imports)]
#[path = "../tests/cleanup_input/mod.rs"]
mod cleanup_input;
#[path = "../tests/host/mod.rs"]
mod host;

use std::{env, fs, path::PathBuf, process::ExitCode};

fn witness() -> Result<String, String> {
    let usage = "usage: scoped_print_witness FILE FUNCTION (false|true)...";
    let mut args = env::args_os().skip(1);
    let path = PathBuf::from(args.next().ok_or(usage)?);
    let function = args
        .next()
        .and_then(|arg| arg.into_string().ok())
        .ok_or(usage)?;
    let mut guards = args.peekable();
    if guards.peek().is_none() {
        return Err(usage.into());
    }
    let source = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let paths = cleanup_input::scoped_output_literals(&source, &function)?;
    let mut program = String::from("fun main(): Unit {\n");
    for guard in guards {
        let value = guard
            .to_str()
            .and_then(|arg| arg.parse::<bool>().ok())
            .ok_or(usage)?;
        for span in paths.get(&value).ok_or("missing Boolean branch")? {
            let literal = source
                .get(span.start..span.end)
                .ok_or("invalid literal source span")?;
            program.push_str("    println(");
            program.push_str(literal);
            program.push_str(")\n");
        }
    }
    program.push_str("}\n");
    Ok(program)
}

fn main() -> ExitCode {
    match witness() {
        Ok(program) => {
            print!("{program}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

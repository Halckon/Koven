//! 从真实入口或指定 Boolean 调用序列生成可执行的打印对照，保留原始转义。
// 独立示例和集成测试复用同一投影器，示例只调用输出区间入口。
#[allow(dead_code, unused_imports)]
#[path = "../tests/cleanup_input/mod.rs"]
mod cleanup_input;
#[allow(dead_code, reason = "示例与集成测试复用宿主，测试还会单独调用快照入口")]
#[path = "../tests/host/mod.rs"]
mod host;
#[path = "../tests/host/output.rs"]
mod output_host;

use koven_offline_kernel::input::Span;
use std::{env, fs, path::PathBuf, process::ExitCode};

fn append_literals(program: &mut String, source: &str, spans: &[Span]) -> Result<(), String> {
    for span in spans {
        let literal = source
            .get(span.start..span.end)
            .ok_or("invalid literal source span")?;
        program.push_str("    println(");
        program.push_str(literal);
        program.push_str(")\n");
    }
    Ok(())
}

fn witness() -> Result<String, String> {
    let usage = "usage: scoped_print_witness FILE FUNCTION (--from-main | --guarded-main | --replacement-main | (false|true)...)";
    let mut args = env::args_os().skip(1);
    let path = PathBuf::from(args.next().ok_or(usage)?);
    let function = args
        .next()
        .and_then(|arg| arg.into_string().ok())
        .ok_or(usage)?;
    let first = args.next().ok_or(usage)?;
    let from_main =
        first == "--from-main" || first == "--guarded-main" || first == "--replacement-main";
    if from_main && args.len() != 0 {
        return Err(usage.into());
    }
    let source = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut program = String::from("fun main(): Unit {\n");
    if from_main {
        let spans = if first == "--replacement-main" {
            cleanup_input::replacement_main_output_literals(&source, &path, &function)?
        } else if first == "--guarded-main" {
            cleanup_input::guarded_main_output_literals(&source, &path, &function)?
        } else {
            cleanup_input::scoped_main_output_literals(&source, &path, &function)?
        };
        append_literals(&mut program, &source, &spans)?;
    } else {
        let paths = cleanup_input::scoped_output_literals(&source, &function)?;
        for guard in std::iter::once(first).chain(args) {
            let value = guard
                .to_str()
                .and_then(|arg| arg.parse::<bool>().ok())
                .ok_or(usage)?;
            let spans = paths.get(&value).ok_or("missing Boolean branch")?;
            append_literals(&mut program, &source, spans)?;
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

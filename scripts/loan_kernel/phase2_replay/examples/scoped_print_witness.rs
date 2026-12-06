//! 从真实入口或指定 Boolean 调用序列生成可执行的打印对照，保留原始转义。
// 独立示例和集成测试复用同一投影器，示例只调用输出区间入口。
#[allow(dead_code, unused_imports)]
#[path = "../tests/cleanup_input/mod.rs"]
mod cleanup_input;
#[allow(dead_code, reason = "示例只使用解构入口，其他字段投影由集成测试调用")]
#[path = "../tests/field_input/mod.rs"]
mod field_input;
#[allow(dead_code, reason = "示例与集成测试复用宿主，测试还会单独调用快照入口")]
#[path = "../tests/host/mod.rs"]
mod host;
#[path = "../tests/host/output.rs"]
mod output_host;

use koven_offline_kernel::input::Span;
use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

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

type MainReplay = fn(&str, &Path, &str) -> Result<Vec<Span>, String>;

fn witness(mut args: impl ExactSizeIterator<Item = OsString>) -> Result<String, String> {
    let usage = "usage: scoped_print_witness FILE FUNCTION (--from-main | --guarded-main | --replacement-main | --destructure-main | (false|true)...)";
    let path = PathBuf::from(args.next().ok_or(usage)?);
    let function = args
        .next()
        .and_then(|arg| arg.into_string().ok())
        .ok_or(usage)?;
    let first = args.next().ok_or(usage)?;
    let replay: Option<MainReplay> = match first.to_str() {
        Some("--from-main") => Some(cleanup_input::scoped_main_output_literals),
        Some("--guarded-main") => Some(cleanup_input::guarded_main_output_literals),
        Some("--replacement-main") => Some(cleanup_input::replacement_main_output_literals),
        Some("--destructure-main") => Some(field_input::structural::join::output::main_literals),
        _ => None,
    };
    if replay.is_some() && args.len() != 0 {
        return Err(usage.into());
    }
    let source = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut program = String::from("fun main(): Unit {\n");
    if let Some(replay) = replay {
        let spans = replay(&source, &path, &function)?;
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
    match witness(env::args_os().skip(1)) {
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

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../differential_cases/cleanup-destructured-main.ko"
    );

    #[test]
    fn destructured_main_preserves_escapes_and_repeated_print_sites() {
        let args = [SOURCE, "probe", "--destructure-main"].map(OsString::from);
        let program = witness(args.into_iter()).unwrap();
        assert_eq!(
            program,
            r#"fun main(): Unit {
    println("开 始")
    println("继续")
    println("both")
    println("乙 号")
    println("甲\n尾")
    println("开 始")
    println("开 始")
    println("继续")
    println("both")
    println("甲\n尾")
    println("乙 号")
    println("开 始")
    println("继续")
    println("both")
    println("甲\n尾")
    println("乙 号")
    println("done")
}
"#
        );
    }

    #[test]
    fn the_entry_selects_all_calls_and_requires_the_requested_target() {
        let extra = [SOURCE, "probe", "--destructure-main", "true"].map(OsString::from);
        assert!(
            witness(extra.into_iter())
                .unwrap_err()
                .starts_with("usage:")
        );
        let wrong = [SOURCE, "both", "--destructure-main"].map(OsString::from);
        assert!(witness(wrong.into_iter()).is_err());
    }
}

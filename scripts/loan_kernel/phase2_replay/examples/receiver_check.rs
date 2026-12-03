//! 为差分工具检查一个源码文件；stdout 只承载一条机器可读判定。
#[path = "../tests/host/mod.rs"]
mod host;
#[path = "../tests/receiver_input/mod.rs"]
mod receiver_input;

use koven_offline_kernel::Failure;
use std::{env, fs, path::PathBuf, process::ExitCode};

fn not_projected(detail: &str) {
    eprintln!("{detail}");
    println!(r#"{{"verdict":"NOT_PROJECTED"}}"#);
}

fn run() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let (Some(file), None) = (args.next(), args.next()) else {
        return Err("usage: receiver_check FILE".into());
    };
    let path = PathBuf::from(file);
    let source = fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    match receiver_input::check_call(&source, "transfer") {
        Ok(Ok(())) => println!(r#"{{"verdict":"ACCEPT"}}"#),
        Ok(Err(Failure::Reject {
            code: code @ ("LOAN_CONFLICT" | "LOAN_ACTIVATION_CONFLICT"),
            span,
            conflict: Some(origin),
            ..
        })) => println!(
            r#"{{"verdict":"REJECT","code":"{code}","primary":[{},{}],"origin":[{},{}]}}"#,
            span.start, span.end, origin.start, origin.end
        ),
        Ok(Err(Failure::Reject { .. })) => return Err("unexpected receiver diagnostic".into()),
        Ok(Err(Failure::Unsupported(detail))) => not_projected(detail),
        Err(detail) => not_projected(&detail),
        Ok(Err(Failure::Invalid(detail))) => {
            eprintln!("{detail}");
            println!(r#"{{"verdict":"INVALID_GRAPH"}}"#);
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

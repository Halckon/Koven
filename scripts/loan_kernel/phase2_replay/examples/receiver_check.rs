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
    let checked = match receiver_input::check_call(&source, "transfer") {
        Ok(checked) => checked,
        Err(detail) => {
            not_projected(&detail);
            return Ok(());
        }
    };
    match checked.result {
        Ok(()) => println!(r#"{{"verdict":"ACCEPT"}}"#),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            span,
            conflict: None,
            ..
        }) => {
            let prior = checked
                .prior_move
                .ok_or("missing prior receiver argument move")?;
            println!(
                r#"{{"verdict":"REJECT","code":"MOVE_UNAVAILABLE","primary":[{},{}],"prior_move":[{},{}]}}"#,
                span.start, span.end, prior.start, prior.end
            );
        }
        Err(Failure::Reject {
            code,
            span,
            conflict: Some(origin),
            ..
        }) => {
            let parameter = match (code, checked.own_parameter) {
                ("LOAN_CONFLICT", Some(site)) => {
                    format!(r#","parameter":[{},{}]"#, site.start, site.end)
                }
                ("LOAN_ACTIVATION_CONFLICT", None) => String::new(),
                _ => return Err("unexpected receiver diagnostic or parameter".into()),
            };
            println!(
                r#"{{"verdict":"REJECT","code":"{code}","primary":[{},{}],"origin":[{},{}]{parameter}}}"#,
                span.start, span.end, origin.start, origin.end
            );
        }
        Err(Failure::Reject { .. }) => return Err("unexpected receiver diagnostic".into()),
        Err(Failure::Unsupported(detail)) => not_projected(detail),
        Err(Failure::Invalid(detail)) => {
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

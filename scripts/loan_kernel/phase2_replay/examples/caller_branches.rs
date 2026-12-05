//! 四份 caller 分支语料的逐路径观测。stdout 每行是一份输入的 JSON 结果。
#[path = "../tests/host/mod.rs"]
mod host;
// 此消费者只调用分支入口；直线及初始化查询由集成测试使用。
#[allow(dead_code, unused_imports)]
#[path = "../tests/origin_input/mod.rs"]
mod origin_input;

use koven_offline_kernel::{field_values, input::Span, return_origin::caller};
use std::{env, fs, path::PathBuf, process::ExitCode};

fn rejected(
    kind: &str,
    local: usize,
    code: &str,
    primary: Span,
    origin: Span,
    parameter: Span,
) -> String {
    let range = |s: Span| format!("[{},{}]", s.start, s.end);
    format!(
        r#"{{"kind":"{kind}","verdict":"REJECT","local":{local},"code":"{code}","primary":{},"origin":{},"parameter":{}}}"#,
        range(primary),
        range(origin),
        range(parameter)
    )
}

fn borrow(outcome: caller::Outcome) -> String {
    match outcome {
        caller::Outcome::Accepted { source, field, end } => format!(
            r#"{{"kind":"borrow","verdict":"ACCEPT","local":{source},"field":{field},"end":{end}}}"#
        ),
        caller::Outcome::Rejected {
            code,
            local,
            primary,
            origin,
            parameter,
        } => rejected("borrow", local, code, primary, origin, parameter),
    }
}

fn owner(local: usize, outcome: field_values::Outcome) -> String {
    let verdict = match outcome {
        field_values::Outcome::Retained => "RETAINED",
        field_values::Outcome::Transferred => "TRANSFERRED",
        field_values::Outcome::Rejected {
            code,
            primary,
            origin,
            parameter,
        } => return rejected("owner", local, code, primary, origin, parameter),
    };
    format!(r#"{{"kind":"owner","local":{local},"verdict":"{verdict}"}}"#)
}

fn observe(source: &str, arm_local: bool) -> Result<[String; 2], String> {
    if arm_local {
        let paths = origin_input::arm_local_paths(source, "leaf", "nameOf", "probe", "view")?;
        let borrowed = borrow(paths.borrowed);
        let others = paths
            .unborrowed
            .into_iter()
            .enumerate()
            .map(|(local, outcome)| owner(local, outcome))
            .collect::<Vec<_>>()
            .join(",");
        Ok(if paths.borrowed_in_then {
            [borrowed, others]
        } else {
            [others, borrowed]
        })
    } else {
        Ok(origin_input::branch_outcomes(source, "leaf", "nameOf", "probe", "view")?.map(borrow))
    }
}

fn main() -> ExitCode {
    let mut cases = Vec::new();
    for path in env::args_os().skip(1).map(PathBuf::from) {
        let arm_local = match path.file_name().and_then(|name| name.to_str()) {
            Some("caller-arm-local.ko") => true,
            Some(
                "caller-other-arm-move.ko"
                | "caller-both-use-before-move.ko"
                | "caller-join-use-after-move.ko",
            ) => false,
            _ => {
                eprintln!("未知 caller 样例 {}", path.display());
                return ExitCode::from(2);
            }
        };
        cases.push((path, arm_local));
    }
    if cases.is_empty() {
        eprintln!("请提供至少一份 caller 分支样例的 .ko 路径");
        return ExitCode::from(2);
    }
    for (index, (path, arm_local)) in cases.into_iter().enumerate() {
        let source = match fs::read_to_string(&path) {
            Ok(source) => source,
            Err(error) => {
                eprintln!("{}: {error}", path.display());
                println!(r#"{{"index":{index},"status":"READ_ERROR"}}"#);
                continue;
            }
        };
        match observe(&source, arm_local) {
            Ok([left, right]) => {
                println!(r#"{{"index":{index},"status":"OK","then":[{left}],"else":[{right}]}}"#)
            }
            Err(error) => {
                eprintln!("{}: {error}", path.display());
                println!(r#"{{"index":{index},"status":"HOST_ERROR"}}"#);
            }
        }
    }
    ExitCode::SUCCESS
}

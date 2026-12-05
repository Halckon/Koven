//! 每个源码参数对应一行 TSV。可选的前端对照在原首错前附上比较结果和内核诊断数。
#[path = "../tests/baseline/compare.rs"]
mod compare;
#[path = "../tests/host/mod.rs"]
mod host;
#[path = "../tests/reborrow_input/mod.rs"]
mod reborrow_input;

use std::{env, fs, path::PathBuf};

use compare::{Comparison, compare_diagnostics};
use koven_offline_kernel::field_reborrow::{Rejection, diagnostics};

fn first_row(error: Option<Rejection>) -> String {
    match error {
        None => "ACCEPT".into(),
        Some(Rejection {
            code,
            primary,
            origin,
            parameter,
        }) => format!(
            "{code}\t{}\t{}\t{}\t{}\t{}\t{}",
            primary.start, primary.end, origin.start, origin.end, parameter.start, parameter.end,
        ),
    }
}

fn main() {
    let mut args = env::args_os().skip(1).peekable();
    let frontend = args.next_if(|arg| arg == "--frontend").is_some();
    let local = args.next_if(|arg| arg == "--local-owner").is_some();
    for (index, path) in args.map(PathBuf::from).enumerate() {
        let source = match fs::read_to_string(&path) {
            Ok(source) => source,
            Err(error) => {
                eprintln!("{}: {error}", path.display());
                println!("{index}\tREAD_ERROR");
                continue;
            }
        };
        let row = reborrow_input::matrix_input(&source, local).and_then(|(input, bindings)| {
            let mut errors = diagnostics(&input, bindings).map_err(|error| format!("{error:?}"))?;
            if !frontend {
                return Ok(first_row(errors.next()));
            }
            let errors: Vec<_> = errors.collect();
            let expected = errors
                .iter()
                .map(|r| (r.code, r.primary, r.origin, r.parameter));
            let status = match compare_diagnostics(&source, expected)? {
                Comparison::Match => "MATCH",
                Comparison::Different(reason) => {
                    eprintln!("{}: {reason}", path.display());
                    "DIFFERENT"
                }
            };
            Ok(format!(
                "{status}\t{}\t{}",
                errors.len(),
                first_row(errors.first().copied())
            ))
        });
        match row {
            Ok(row) => println!("{index}\t{row}"),
            Err(error) => {
                eprintln!("{}: {error}", path.display());
                println!("{index}\tHOST_ERROR");
            }
        }
    }
}

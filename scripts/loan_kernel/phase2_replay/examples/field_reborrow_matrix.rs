//! 每个源码参数对应一行 TSV。仅输出首条判定，错误详情写入 stderr。
#[path = "../tests/host/mod.rs"]
mod host;
#[path = "../tests/reborrow_input/mod.rs"]
mod reborrow_input;

use std::{env, fs, path::PathBuf};

use koven_offline_kernel::field_reborrow::{Outcome, check_with_bindings};

fn main() {
    let mut args = env::args_os().skip(1).peekable();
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
        let outcome = reborrow_input::matrix_input(&source, local).and_then(|(input, bindings)| {
            check_with_bindings(&input, bindings).map_err(|error| format!("{error:?}"))
        });
        match outcome {
            Ok(Outcome::Accepted) => println!("{index}\tACCEPT"),
            Ok(Outcome::Rejected {
                code,
                primary,
                origin,
                parameter,
            }) => println!(
                "{index}\t{code}\t{}\t{}\t{}\t{}\t{}\t{}",
                primary.start,
                primary.end,
                origin.start,
                origin.end,
                parameter.start,
                parameter.end,
            ),
            Err(error) => {
                eprintln!("{}: {error}", path.display());
                println!("{index}\tHOST_ERROR");
            }
        }
    }
}

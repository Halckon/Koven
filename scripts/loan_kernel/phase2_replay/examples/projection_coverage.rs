//! 统计各 Phase 2 宿主投影在真实语料上的覆盖：每个顶层函数逐一尝试各投影，
//! 记录被投影接受的函数数、内核结论和最常见的拒绝原因，用于决定下一步扩展哪种源码形状。
//!
//! 用法：`projection_coverage <目录或文件>[,<目录或文件>...] [--reasons N]`。
//! 带 Error 诊断的文件不参与统计。投影是测试宿主，遇到未预期的输入可能 panic，panic 单列计数。
// 投影模块的其余入口只供集成测试使用。各集成测试只挂载其中一个投影；这里同时挂载，共用的打印、源码与析构辅助文件因此被重复加载。
#![allow(clippy::duplicate_mod)]

#[allow(dead_code, unused_imports)]
#[path = "../tests/cleanup_input/mod.rs"]
mod cleanup_input;
#[allow(dead_code, unused_imports)]
#[path = "../tests/field_input/mod.rs"]
mod field_input;
#[allow(dead_code, unused_imports)]
#[path = "../tests/host/mod.rs"]
mod host;
#[allow(dead_code, unused_imports)]
#[path = "../tests/host/output.rs"]
mod output_host;
#[allow(dead_code, unused_imports)]
#[path = "../tests/whole_call_input/mod.rs"]
mod whole_call_input;

use koven_offline_kernel::{Failure, field_values, input::Input, ownership::check_flow};
use lang_frontend::{
    diagnostic::Severity,
    lexer::lex,
    parser::{Item, NameMarker, parse_file},
    source::SourceMap,
};
use std::{
    collections::BTreeMap,
    env, fs,
    panic::{self, AssertUnwindSafe},
    path::{Path, PathBuf},
    process::ExitCode,
};

/// 投影后立即交给对应内核入口，返回内核结论；投影拒绝时返回其原因。
type Projection = fn(&str, &str) -> Result<String, String>;

const PROJECTIONS: [(&str, Projection); 6] = [
    ("roots", |s, f| {
        cleanup_input::from_source(s, f).map(verdict)
    }),
    ("whole_call", |s, f| {
        whole_call_input::project(s, f).map(verdict)
    }),
    ("whole_moves", |s, f| {
        whole_call_input::project_moves(s, f).map(verdict)
    }),
    ("field", |s, f| {
        let input = field_input::from_source(s, f)?;
        Ok(match field_values::check(&input) {
            Ok(field_values::Outcome::Rejected { code, .. }) => format!("reject {code}"),
            Ok(outcome) => format!("{outcome:?}"),
            Err(failure) => failure_name(&failure),
        })
    }),
    ("scoped", |s, f| {
        cleanup_input::scoped_from_source(s, f).map(verdict)
    }),
    ("counted", |s, f| {
        cleanup_input::counted_from_source(s, f).map(verdict)
    }),
];

/// 一个投影的累计结果。
#[derive(Default)]
struct Tally {
    accepted: usize,
    kernel: BTreeMap<String, usize>,
    reasons: BTreeMap<String, usize>,
    panics: usize,
}

/// 按路径排序收集 `.ko` 文件；不跟随符号链接，跳过 `target`。
fn collect(path: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.file_type().is_symlink() {
        return Ok(());
    }
    if meta.is_file() {
        if path.extension().is_some_and(|ext| ext == "ko") {
            out.push(path.to_path_buf());
        }
        return Ok(());
    }
    let mut entries: Vec<_> = fs::read_dir(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    entries.sort();
    for entry in entries {
        if entry.file_name().is_some_and(|name| name != "target") {
            collect(&entry, out)?;
        }
    }
    Ok(())
}

/// 返回无 Error 诊断文件中按源码顺序的顶层具名函数；带错文件返回 None。
fn top_functions(text: &str) -> Result<Option<Vec<String>>, String> {
    let mut sources = SourceMap::new();
    let id = sources
        .add_source("coverage.ko".to_string(), text.to_string())
        .map_err(|e| format!("{e:?}"))?;
    let tokens = lex(&sources, id).map_err(|e| format!("{e:?}"))?;
    let parsed = parse_file(&sources, &tokens).map_err(|e| format!("{e:?}"))?;
    let failed = tokens
        .diagnostics()
        .iter()
        .chain(parsed.diagnostics())
        .any(|d| d.severity() == Severity::Error);
    if failed {
        return Ok(None);
    }
    let mut names = Vec::new();
    for &root in parsed.roots() {
        let mut item = parsed.ast().items().get(root).map_err(|e| e.to_string())?;
        while let Item::Modified { declaration, .. } = item.payload() {
            item = parsed
                .ast()
                .items()
                .get(*declaration)
                .map_err(|e| e.to_string())?;
        }
        if let Item::Function {
            name: NameMarker::Present(span),
            ..
        } = item.payload()
        {
            names.push(
                sources
                    .slice(*span)
                    .map_err(|e| format!("{e:?}"))?
                    .to_string(),
            );
        }
    }
    Ok(Some(names))
}

/// 把拒绝原因归类：去掉数字和引号内的名称，只保留前 72 个字符。
fn bucket(reason: &str) -> String {
    let mut out = String::new();
    let mut quoted = false;
    for ch in reason.chars() {
        match ch {
            '`' | '"' => {
                quoted = !quoted;
                out.push(ch);
            }
            _ if quoted => {}
            c if c.is_ascii_digit() => {
                if !out.ends_with('#') {
                    out.push('#');
                }
            }
            c => out.push(c),
        }
    }
    out.chars().take(72).collect()
}

fn failure_name(failure: &Failure) -> String {
    match failure {
        Failure::Reject { code, .. } => format!("reject {code}"),
        Failure::Invalid(_) => "invalid".into(),
        Failure::Unsupported(_) => "unsupported".into(),
    }
}

fn verdict(input: Input) -> String {
    match check_flow(input) {
        Ok(()) => "accept".into(),
        Err(failure) => failure_name(&failure),
    }
}

fn run() -> Result<(), String> {
    let mut args: Vec<String> = env::args().skip(1).collect();
    let mut reasons = 8;
    if let Some(at) = args.iter().position(|arg| arg == "--reasons") {
        reasons = args
            .get(at + 1)
            .and_then(|n| n.parse().ok())
            .filter(|&n: &usize| n > 0)
            .ok_or("--reasons 需要一个正整数")?;
        args.drain(at..=at + 1);
    }
    let [roots] = args.as_slice() else {
        return Err("用法：projection_coverage <路径>[,<路径>...] [--reasons N]".into());
    };
    let mut files = Vec::new();
    for root in roots.split(',') {
        collect(Path::new(root), &mut files)?;
    }
    // 测试宿主的 panic 计入结果，不打印回溯。
    panic::set_hook(Box::new(|_| {}));
    let (mut functions, mut skipped, mut any) = (0, 0, 0);
    let mut tallies: Vec<Tally> = PROJECTIONS.iter().map(|_| Tally::default()).collect();
    for file in &files {
        let text = fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let Some(names) = top_functions(&text)? else {
            skipped += 1;
            continue;
        };
        for name in &names {
            functions += 1;
            let mut covered = false;
            for ((_, project), tally) in PROJECTIONS.iter().zip(&mut tallies) {
                match panic::catch_unwind(AssertUnwindSafe(|| project(&text, name))) {
                    Ok(Ok(verdict)) => {
                        tally.accepted += 1;
                        covered = true;
                        *tally.kernel.entry(verdict).or_default() += 1;
                    }
                    Ok(Err(reason)) => *tally.reasons.entry(bucket(&reason)).or_default() += 1,
                    Err(_) => tally.panics += 1,
                }
            }
            any += usize::from(covered);
        }
    }
    println!(
        "files={} error_files={skipped} functions={functions} accepted_by_any={any}",
        files.len()
    );
    for ((name, _), tally) in PROJECTIONS.iter().zip(&tallies) {
        let kernel: Vec<String> = tally
            .kernel
            .iter()
            .map(|(k, n)| format!("{k}={n}"))
            .collect();
        println!(
            "{name}\taccepted={}\tpanics={}\tkernel[{}]",
            tally.accepted,
            tally.panics,
            kernel.join(", ")
        );
        let mut top: Vec<_> = tally.reasons.iter().collect();
        top.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
        for (reason, count) in top.into_iter().take(reasons) {
            println!("  {count}\t{reason}");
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

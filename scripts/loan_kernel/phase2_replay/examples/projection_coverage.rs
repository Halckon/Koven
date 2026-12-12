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
#[path = "../tests/general_input/mod.rs"]
mod general_input;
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
    analysis::{
        UnitNameSnapshot, UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names,
    },
    diagnostic::Severity,
    lexer::lex,
    ownership_checking::check_compilation_unit_constant_ownership,
    parser::{Item, NameMarker, parse_file},
    source::{SourceId, SourceMap},
    type_checking::{TypeEnvironment, check_compilation_unit_types, standard_environments},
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

/// 通用投影的累计结果：无移动专属槽的函数单列，其余与前端逐函数对照。
#[derive(Default)]
struct General {
    trivial: usize,
    same_span: usize,
    cells: BTreeMap<String, usize>,
    reasons: BTreeMap<String, usize>,
    mismatches: Vec<String>,
    panics: usize,
}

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
/// 顶层函数名及其条目区间 `[start, end)`。
type Functions = Vec<(String, usize, usize)>;

fn top_functions(text: &str) -> Result<Option<Functions>, String> {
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
        let node = parsed.ast().items().get(root).map_err(|e| e.to_string())?;
        let (start, end) = (node.span().start(), node.span().end());
        let mut item = node;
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
            let name = sources.slice(*span).map_err(|e| format!("{e:?}"))?;
            names.push((name.to_string(), start, end));
        }
    }
    Ok(Some(names))
}

/// 前端 Phase 3 对整个文件报告的 Error 诊断主区间起点；名称或类型阶段已报错时返回 None。
/// 前端自身不支持而非语义拒绝的诊断：`UNSUPPORTED_BORROW_FLOW`、
/// `UNSUPPORTED_TOP_LEVEL_RUNTIME_VALUE` 与 `UNSUPPORTED_LEGACY_RECEIVER`。
const UNSUPPORTED: [&str; 3] = ["L0164", "L0167", "L0170"];

/// 被分析文件所在编译单元的名称快照与类型环境：单文件，或按 CLI 追加标准源码（见
/// `host::standard`）。名称阶段失败时返回 None。
fn unit(
    text: &str,
    file_name: &str,
    standard: bool,
) -> Result<Option<(UnitNameSnapshot, TypeEnvironment, SourceId)>, String> {
    if standard {
        // 逻辑路径不合法等装配失败与名称诊断同样使该单元不可分析。
        return Ok(host::standard::standard_unit(text, file_name)
            .ok()
            .map(|unit| (unit.snapshot, unit.types, unit.user)));
    }
    let mut sources = SourceMap::new();
    let id = sources
        .add_source("coverage.ko".to_string(), text.to_string())
        .map_err(|e| format!("{e:?}"))?;
    let (names_env, types_env) = standard_environments();
    let snapshot = analyze_unit_names(
        sources,
        vec![UnitSourceDescriptor::memory_document(id)],
        names_env,
    )
    .map_err(|e| e.to_string())?;
    Ok(Some((snapshot, types_env, id)))
}

/// 前端诊断主区间起点，以及是否属于前端自身不支持的写法。
type Rejections = Vec<(usize, bool)>;

/// 外层 None：单元未通过名称或类型阶段；内层 None：前端内部错误；否则为前端 Phase 3 对被分析
/// 文件报告的 Error 诊断主区间起点。
fn frontend_rejections(
    text: &str,
    file_name: &str,
    standard: bool,
) -> Result<Option<Option<Rejections>>, String> {
    let Some((snapshot, types_env, user)) = unit(text, file_name, standard)? else {
        return Ok(None);
    };
    if !snapshot.names().diagnostics().is_empty() {
        return Ok(None);
    }
    let Some(names) = snapshot.validated_names() else {
        return Ok(None);
    };
    let inputs = snapshot.inputs();
    let typed = check_compilation_unit_types(snapshot.sources(), &inputs, names, &types_env)
        .map_err(|e| e.to_string())?;
    if !typed.diagnostics().is_empty() {
        return Ok(None);
    }
    // 前端内部错误只使该文件不可对照，不中断统计。含常量的单元不发布基础视图，改用独立的常量
    // 所有权能力判定同一单元（与宿主一致）。
    let diagnostics =
        match analyze_basic_unit_ownership(snapshot.sources(), &inputs, names, &types_env, typed)
            .map(|outcome| outcome.into_result())
        {
            Ok(Ok((_, owned))) => owned.diagnostics().to_vec(),
            Ok(Err(typed)) => {
                let Ok(typed) = (*typed).validate_constants() else {
                    return Ok(Some(None));
                };
                let Ok(owned) = check_compilation_unit_constant_ownership(
                    snapshot.sources(),
                    &inputs,
                    names,
                    &types_env,
                    &typed,
                ) else {
                    return Ok(Some(None));
                };
                owned.ownership().diagnostics().to_vec()
            }
            Err(_) => return Ok(Some(None)),
        };
    Ok(Some(Some(
        diagnostics
            .iter()
            .filter(|d| d.severity() == Severity::Error && d.primary_span().source_id() == user)
            .map(|d| {
                let code = d.code().to_string();
                (
                    d.primary_span().start(),
                    UNSUPPORTED.contains(&code.as_str()),
                )
            })
            .collect(),
    )))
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
    verdict_at(check_flow(input)).0
}

/// 可用性内核的结论；拒绝时另给主区间起点。
fn verdict_at(verdict: Result<(), Failure>) -> (String, Option<usize>) {
    match verdict {
        Ok(()) => ("accept".into(), None),
        Err(failure) => {
            let at = match failure {
                Failure::Reject { span, .. } => Some(span.start),
                _ => None,
            };
            (failure_name(&failure), at)
        }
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
    let (mut functions, mut skipped, mut any, mut standard_units) = (0, 0, 0, 0);
    let mut tallies: Vec<Tally> = PROJECTIONS.iter().map(|_| Tally::default()).collect();
    let mut general = General::default();
    for file in &files {
        let text = fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let Some(names) = top_functions(&text)? else {
            skipped += 1;
            continue;
        };
        // 先按单文件分析；名称或类型阶段失败（多为引用标准库），或文件本身就是标准源码时，按 CLI
        // 追加标准源码。投影与前端对照总使用同一个单元。
        let file_name = file
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or("non-UTF-8 file name")?;
        let own = text == host::standard::DISPLAY
            || host::standard::SOURCES.iter().any(|(_, t)| *t == text);
        let mut standard = false;
        let mut frontend = if own {
            None
        } else {
            frontend_rejections(&text, file_name, false)?
        };
        if frontend.is_none() {
            frontend = frontend_rejections(&text, file_name, true)?;
            standard = frontend.is_some();
            standard_units += usize::from(standard);
        }
        let frontend = frontend.flatten();
        for (name, start, end) in &names {
            functions += 1;
            // 按区间选择函数：同一文件中的重载同名函数各自投影。
            let unit_file = standard.then_some(file_name);
            let general_projection =
                || general_input::project_range(&text, unit_file, (*start, *end));
            match panic::catch_unwind(AssertUnwindSafe(general_projection)) {
                Ok(Ok(projection)) if projection.tracked == 0 => {
                    general.trivial += 1;
                    // 无跟踪槽时内核无从拒绝；前端在函数内仍有语义拒绝，说明投影漏掉了某种效果。
                    if frontend.as_ref().is_some_and(|spans| {
                        spans
                            .iter()
                            .any(|(s, unsupported)| start <= s && s < end && !unsupported)
                    }) {
                        general
                            .mismatches
                            .push(format!("{}:{name} trivial_frontend_reject", file.display()));
                    }
                }
                Ok(Ok(projection)) => {
                    let (kernel, at) = verdict_at(projection.check());
                    let inside: Option<Vec<bool>> = frontend.as_ref().map(|spans| {
                        spans
                            .iter()
                            .filter(|(s, _)| start <= s && s < end)
                            .map(|(_, unsupported)| *unsupported)
                            .collect()
                    });
                    let v1 = inside.as_ref().map(|flags| flags.iter().any(|u| !u));
                    let v1_unsupported = inside
                        .as_ref()
                        .is_some_and(|flags| !flags.is_empty() && flags.iter().all(|u| *u));
                    let cell = match (kernel.as_str(), v1) {
                        _ if v1_unsupported => "frontend_unsupported".to_string(),
                        (_, None) => "frontend_unavailable".to_string(),
                        ("accept", Some(false)) => "both_accept".to_string(),
                        (k, Some(true)) if k.starts_with("reject") => "both_reject".to_string(),
                        ("accept", Some(true)) => "frontend_only_reject".to_string(),
                        (k, Some(false)) if k.starts_with("reject") => {
                            "kernel_only_reject".to_string()
                        }
                        (k, Some(_)) => format!("kernel_{k}"),
                    };
                    if !matches!(
                        cell.as_str(),
                        "both_accept" | "both_reject" | "frontend_unsupported"
                    ) {
                        general
                            .mismatches
                            .push(format!("{}:{name} {cell} {kernel}", file.display()));
                    }
                    // 双方都拒绝时，核对内核的主区间是否落在前端某条诊断的主区间起点上。
                    if cell == "both_reject"
                        && let (Some(at), Some(spans)) = (at, frontend.as_ref())
                    {
                        if spans.iter().any(|(s, _)| start <= s && s < end && *s == at) {
                            general.same_span += 1;
                        } else {
                            let inside: Vec<usize> = spans
                                .iter()
                                .filter(|(s, _)| start <= s && s < end)
                                .map(|(s, _)| *s)
                                .collect();
                            general.mismatches.push(format!(
                                "{}:{name} reject_span_differs at={at} frontend={inside:?}",
                                file.display()
                            ));
                        }
                    }
                    *general.cells.entry(cell).or_default() += 1;
                }
                Ok(Err(reason)) => *general.reasons.entry(bucket(&reason)).or_default() += 1,
                Err(_) => general.panics += 1,
            }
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
        "files={} error_files={skipped} standard_units={standard_units} functions={functions} accepted_by_any={any}",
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
    let compared: usize = general.cells.values().sum();
    let cells: Vec<String> = general
        .cells
        .iter()
        .map(|(k, n)| format!("{k}={n}"))
        .collect();
    println!(
        "general\ttrivial={}\twith_slots={compared}\tpanics={}\tsame_reject_span={}\t[{}]",
        general.trivial,
        general.panics,
        general.same_span,
        cells.join(", ")
    );
    let mut top: Vec<_> = general.reasons.iter().collect();
    top.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    for (reason, count) in top.into_iter().take(reasons) {
        println!("  {count}\t{reason}");
    }
    for mismatch in &general.mismatches {
        println!("  mismatch\t{mismatch}");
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

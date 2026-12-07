//! 用 v1 解析器逐个可调用体统计控制流与局部形状，为所有权图的规模档位提供真实分布。
//!
//! 用法：`corpus_shape <名称>=<路径>[,<路径>...] ...`。每个语料输出一行 TSV 汇总；
//! 追加 `--top N` 时另列估算块数最大的 N 个可调用体。结果只依赖输入文件内容与排序后的路径。
//! 带 Error 诊断的文件（失败用例、恢复语料）不计入形状，只计数；前端内部错误使整次运行失败。
//!
//! 可调用体是具名函数、`deinit` 与 lambda；节点归入区间最内层的可调用体。估算块数是 AST
//! 上的近似，不是 v1 SSA 的实际块数：入口 1，`if` 有 else 加 3、无 else 加 2，`when`
//! 每臂加 1 再加汇合 1，循环加 3，`&&`、`||`、`?:` 与安全调用各加 2，`return`、`break`、
//! `continue` 各加 1；未计 `?` 传播、`!!`、`as?` 等出口。槽数取形参、具名局部与调用结果之和，
//! 不含无名临时值，也未与 v1 lowering 的实际槽表对照。
use lang_frontend::{
    diagnostic::Severity,
    lexer::lex,
    parser::{
        BinaryOperator, Expression, ForBinding, FunctionBody, FunctionForm, Item, Statement,
        parse_file,
    },
    source::SourceMap,
};
use std::{env, fs, path::Path, path::PathBuf, process::ExitCode};

/// 一个可调用体的形状计数。
#[derive(Default, Clone)]
struct Shape {
    label: String,
    parameters: usize,
    locals: usize,
    calls: usize,
    branches: usize,
    loops: usize,
    jumps: usize,
    blocks: usize,
}

impl Shape {
    fn slots(&self) -> usize {
        self.parameters + self.locals + self.calls
    }
}

/// 按路径排序收集 `.ko` 文件，保证输出确定；不跟随符号链接，避免成环。
fn collect(path: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let meta =
        fs::symlink_metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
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
        .map_err(|error| format!("{}: {error}", path.display()))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()
        .map_err(|error| error.to_string())?;
    entries.sort();
    for entry in entries {
        if entry.file_name().is_some_and(|name| name == "target") {
            continue;
        }
        collect(&entry, out)?;
    }
    Ok(())
}

/// 解析单个文件并返回其中每个可调用体的形状；带 Error 诊断的文件返回 None。
fn shapes(path: &Path, label: &str) -> Result<Option<Vec<Shape>>, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut sources = SourceMap::new();
    let id = sources
        .add_source(label.to_string(), text)
        .map_err(|error| format!("{error:?}"))?;
    let tokens = lex(&sources, id).map_err(|error| format!("{label}: {error:?}"))?;
    let parsed = parse_file(&sources, &tokens).map_err(|error| format!("{label}: {error:?}"))?;
    let failed = tokens
        .diagnostics()
        .iter()
        .chain(parsed.diagnostics())
        .any(|diagnostic| diagnostic.severity() == Severity::Error);
    if failed {
        return Ok(None);
    }
    let ast = parsed.ast();
    // 可调用体：(区间, 形状)。
    let mut callables: Vec<(usize, usize, Shape)> = Vec::new();
    let mut open = |start: usize, end: usize, kind: &str, parameters: usize| {
        let shape = Shape {
            label: format!("{label}:{start}:{kind}"),
            parameters,
            blocks: 1,
            ..Shape::default()
        };
        callables.push((start, end, shape));
    };
    for (_, node) in ast.items().iter() {
        let span = node.span();
        match node.payload() {
            Item::Function {
                parameters, form, ..
            } => {
                let body = match form {
                    FunctionForm::ImplicitUnitAbsent => false,
                    FunctionForm::ImplicitUnitBlock(_) => true,
                    FunctionForm::Explicit { body, .. } => !matches!(body, FunctionBody::Absent),
                };
                if body {
                    open(span.start(), span.end(), "fun", parameters.len());
                }
            }
            Item::Deinit { .. } => open(span.start(), span.end(), "deinit", 0),
            _ => {}
        }
    }
    for (_, node) in ast.expressions().iter() {
        if let Expression::Lambda { parameters, .. } = node.payload() {
            let span = node.span();
            open(span.start(), span.end(), "lambda", parameters.len());
        }
    }
    // 最内层：包含该区间且长度最短的可调用体。lambda 自身归入外层。
    let owner = |start: usize, end: usize, own: Option<usize>| {
        callables
            .iter()
            .enumerate()
            .filter(|(index, (s, e, _))| Some(*index) != own && *s <= start && end <= *e)
            .min_by_key(|(_, (s, e, _))| e - s)
            .map(|(index, _)| index)
    };
    let mut tally: Vec<Shape> = callables
        .iter()
        .map(|(_, _, shape)| shape.clone())
        .collect();
    for (_, node) in ast.statements().iter() {
        let span = node.span();
        let Some(index) = owner(span.start(), span.end(), None) else {
            continue;
        };
        let shape = &mut tally[index];
        match node.payload() {
            Statement::LocalVariable { .. } => shape.locals += 1,
            Statement::LocalDestructuring { bindings, .. } => shape.locals += bindings.len(),
            Statement::While { .. } | Statement::Loop { .. } => {
                shape.loops += 1;
                shape.blocks += 3;
            }
            Statement::For { binding, .. } => {
                shape.loops += 1;
                shape.blocks += 3;
                shape.locals += match binding {
                    ForBinding::Name(_) => 1,
                    ForBinding::Destructuring { names, .. } => names.len(),
                };
            }
            _ => {}
        }
    }
    let lambdas: Vec<(usize, usize)> = callables
        .iter()
        .filter(|(_, _, shape)| shape.label.ends_with(":lambda"))
        .map(|(s, e, _)| (*s, *e))
        .collect();
    for (_, node) in ast.expressions().iter() {
        let span = node.span();
        // lambda 节点本身属于外层；其余节点按最内层归属。
        let own = lambdas
            .iter()
            .position(|&(s, e)| {
                matches!(node.payload(), Expression::Lambda { .. })
                    && s == span.start()
                    && e == span.end()
            })
            .and_then(|_| {
                callables
                    .iter()
                    .position(|(s, e, _)| *s == span.start() && *e == span.end())
            });
        let Some(index) = owner(span.start(), span.end(), own) else {
            continue;
        };
        let shape = &mut tally[index];
        match node.payload() {
            Expression::If { else_branch, .. } => {
                shape.branches += 1;
                shape.blocks += if else_branch.is_some() { 3 } else { 2 };
            }
            Expression::When { entries, .. } => {
                shape.branches += 1;
                shape.blocks += entries.len() + 1;
            }
            Expression::Binary {
                operator:
                    BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr | BinaryOperator::Elvis,
                ..
            } => {
                shape.branches += 1;
                shape.blocks += 2;
            }
            Expression::Return { .. } | Expression::Break { .. } | Expression::Continue { .. } => {
                shape.jumps += 1;
                shape.blocks += 1;
            }
            Expression::Call { .. } => shape.calls += 1,
            Expression::Member { safe: true, .. } => {
                shape.branches += 1;
                shape.blocks += 2;
            }
            _ => {}
        }
    }
    Ok(Some(tally))
}

/// 最近秩分位数：排序后取第 ceil(p·n) 个。
fn quantile(sorted: &[usize], percent: usize) -> usize {
    let rank = (percent * sorted.len()).div_ceil(100).max(1);
    sorted[rank - 1]
}

fn summary(name: &str, shapes: &[Shape], files: usize, skipped: usize) -> String {
    let column = |get: fn(&Shape) -> usize| {
        let mut values: Vec<usize> = shapes.iter().map(get).collect();
        values.sort_unstable();
        if values.is_empty() {
            return "-".to_string();
        }
        format!(
            "{}/{}/{}/{}",
            quantile(&values, 50),
            quantile(&values, 90),
            quantile(&values, 99),
            values[values.len() - 1]
        )
    };
    format!(
        "{name}\t{files}\t{skipped}\t{}\t{}\t{}\t{}\t{}\t{}",
        shapes.len(),
        column(|s| s.blocks),
        column(Shape::slots),
        column(|s| s.branches),
        column(|s| s.loops),
        column(|s| s.blocks * s.slots()),
    )
}

fn run() -> Result<(), String> {
    let mut args: Vec<String> = env::args().skip(1).collect();
    let mut top = 0;
    if let Some(at) = args.iter().position(|arg| arg == "--top") {
        top = args
            .get(at + 1)
            .and_then(|n| n.parse().ok())
            .filter(|&n: &usize| n > 0)
            .ok_or("--top 需要一个正整数")?;
        args.drain(at..=at + 1);
    }
    if args.is_empty() {
        return Err("用法：corpus_shape <名称>=<路径>[,<路径>...] ... [--top N]".into());
    }
    println!(
        "corpus\tfiles\terror_files\tcallables\tblocks p50/p90/p99/max\tslots\tbranches\tloops\tblocks×slots"
    );
    let mut all = Vec::new();
    for arg in &args {
        let (name, roots) = arg.split_once('=').ok_or("参数须为 名称=路径")?;
        let (mut corpus, mut skipped, mut count) = (Vec::new(), 0, 0);
        for root in roots.split(',').map(Path::new) {
            let mut files = Vec::new();
            collect(root, &mut files)?;
            count += files.len();
            let base = root.file_name().map(Path::new).unwrap_or(root);
            for file in &files {
                let relative = base.join(file.strip_prefix(root).unwrap_or(file));
                let label = relative.display().to_string();
                match shapes(file, &label)? {
                    Some(found) => corpus.extend(found),
                    None => skipped += 1,
                }
            }
        }
        println!("{}", summary(name, &corpus, count, skipped));
        all.extend(corpus);
    }
    if top > 0 {
        all.sort_by(|a, b| b.blocks.cmp(&a.blocks).then_with(|| a.label.cmp(&b.label)));
        for shape in all.iter().take(top) {
            println!(
                "top\t{}\tblocks={}\tslots={}\tloops={}",
                shape.label,
                shape.blocks,
                shape.slots(),
                shape.loops
            );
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

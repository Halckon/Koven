//! 对实际用户源码逐文件测量 Phase 2 初始化、生产投影及所有权内核。重跑方法见 README。
#[allow(dead_code)]
#[path = "../tests/host/mod.rs"]
mod host;

use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::kernel_projection::project_function,
    type_checking::{
        FinalTypeAdmissionError, check_compilation_unit_types, complete_compilation_unit_types,
    },
};
use lang_frontend_kernel::{
    Failure,
    input::{Input, Op, Root},
};
use std::{env, fs, path::Path, time::Instant};

#[derive(Debug, PartialEq, Eq)]
struct Shape {
    blocks: usize,
    edges: usize,
    owners: usize,
    opens: usize,
    peak: usize,
}

// 内核已校验每个 BorrowId 的开闭序列。每块对持有数的增量固定，
// 同一块只需传播更高的入口计数；回边不会反复累计同一借用。
fn shape(input: &Input) -> Result<Shape, String> {
    let opens = input
        .blocks
        .iter()
        .flat_map(|b| &b.statements)
        .filter(|s| matches!(s.op, Op::BorrowOpen { .. }))
        .count();
    let mut peak = 0;
    if opens > 0 {
        let mut entries = vec![None; input.blocks.len()];
        let mut pending = vec![(input.entry, 0usize)];
        while let Some((id, mut live)) = pending.pop() {
            if entries[id].is_some_and(|old| old >= live) {
                continue;
            }
            entries[id] = Some(live);
            let block = &input.blocks[id];
            for statement in &block.statements {
                match statement.op {
                    Op::BorrowOpen { .. } => {
                        live += 1;
                        if live > opens {
                            return Err("借用持有数超出开启点总数".into());
                        }
                        peak = peak.max(live);
                    }
                    Op::BorrowClose(_) => live = live.checked_sub(1).ok_or("借用持有数下溢")?,
                    _ => {}
                }
            }
            pending.extend(block.edge.successors().map(|next| (next, live)));
        }
    }
    Ok(Shape {
        blocks: input.blocks.len(),
        edges: input
            .blocks
            .iter()
            .map(|b| b.edge.successors().count())
            .sum(),
        owners: input
            .locals
            .iter()
            .filter(|l| l.root == Root::Owned)
            .count(),
        opens,
        peak,
    })
}

struct Function {
    start: usize,
    status: &'static str,
    projection_ns: u128,
    analysis_ns: Option<u128>,
    tracked: Option<usize>,
    shape: Option<Shape>,
}

struct Unit {
    status: &'static str,
    init_ns: u128,
    functions: Vec<Function>,
}

fn measure(source: &str, path: &str) -> Result<Unit, String> {
    let path = Path::new(path);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("无效文件名")?;
    let start = Instant::now();
    let unit = |status| Unit {
        status,
        init_ns: start.elapsed().as_nanos(),
        functions: Vec::new(),
    };
    let standard = host::standard::standard_unit(source, file_name)?;
    let snap = &standard.snapshot;
    if snap
        .parsed_files()
        .iter()
        .any(|file| !file.diagnostics().is_empty())
    {
        return Ok(unit("syntax"));
    }
    // 标准宿主按包声明合成逻辑路径；CLI 单文件入口另要求它与实参路径尾部相符。
    let user = snap
        .descriptors()
        .iter()
        .find(|d| d.source_id() == standard.user)
        .ok_or("缺少用户源码描述符")?;
    if user.root_identity() != Some("single")
        || !path.ends_with(user.logical_path().ok_or("缺少逻辑路径")?)
    {
        return Ok(unit("path"));
    }
    let Some(names) = snap
        .validated_names()
        .filter(|_| snap.names().diagnostics().is_empty())
    else {
        return Ok(unit("names"));
    };
    let inputs = snap.inputs();
    let typed = check_compilation_unit_types(snap.sources(), &inputs, names, &standard.types)
        .map_err(host::message)?;
    if !typed.diagnostics().is_empty() {
        return Ok(unit("types"));
    }
    match complete_compilation_unit_types(snap.sources(), &inputs, names, &standard.types, &typed) {
        Ok(_) => {}
        Err(FinalTypeAdmissionError::Diagnostics(_)) => return Ok(unit("types")),
        Err(FinalTypeAdmissionError::Internal(error)) => return Err(error.to_string()),
    }
    if host::constant_facts(&typed).is_some() {
        return Ok(unit("constants"));
    }
    let mut result = unit("ready");
    let parsed = snap
        .parsed_files()
        .iter()
        .find(|f| f.source_id() == standard.user)
        .ok_or("缺少用户编译单元")?;
    // 按 shadow::kernel_verdicts 的范围逐声明选择。重载不按名称合并，排除标准源码与成员。
    for decl in snap.names().index().declarations().iter().filter(|d| {
        d.kind() == SymbolKind::Function
            && d.name_span().source_id() == standard.user
            && parsed.roots().contains(&d.root())
    }) {
        let start = parsed
            .ast()
            .items()
            .get(decl.root())
            .map_err(host::message)?
            .span()
            .start();
        let timer = Instant::now();
        let projected = project_function(source, parsed.ast(), snap.names(), &typed, decl);
        let mut row = Function {
            start,
            projection_ns: timer.elapsed().as_nanos(),
            status: "out_of_scope",
            analysis_ns: None,
            tracked: None,
            shape: None,
        };
        if let Ok(projection) = projected {
            row.tracked = Some(projection.tracked);
            row.status = if projection.tracked == 0 {
                "trivial"
            } else {
                let timer = Instant::now();
                let verdict = projection.check();
                row.analysis_ns = Some(timer.elapsed().as_nanos());
                match verdict {
                    Ok(()) => "accept",
                    Err(Failure::Reject { .. }) => "reject",
                    Err(error) => return Err(format!("内核失败 @{start}: {error:?}")),
                }
            };
            // 多图输入只公开合并判定与总槽数，不能把外层或空值当作完整图。
            row.shape = projection.single().ok().map(shape).transpose()?;
        }
        result.functions.push(row);
    }
    Ok(result)
}

fn main() -> Result<(), String> {
    if env::args_os().len() < 2 {
        return Err("用法：measure_projection <file.ko> ...".into());
    }
    println!(
        "file\tstart\tstatus\tinit_ns\tprojection_ns\tanalysis_ns\ttracked\tblocks\tedges\towners\topens\tpeak"
    );
    for (id, path) in env::args().skip(1).enumerate() {
        let source = fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
        let result = measure(&source, &path).map_err(|e| format!("{path}: {e}"))?;
        println!(
            "{id}\t\t{}\t{}\t\t\t\t\t\t\t\t",
            result.status, result.init_ns
        );
        for row in result.functions {
            let analysis = row.analysis_ns.map(|n| n.to_string()).unwrap_or_default();
            let tracked = row.tracked.map(|n| n.to_string()).unwrap_or_default();
            let counts = match row.shape {
                Some(Shape {
                    blocks,
                    edges,
                    owners,
                    opens,
                    peak,
                }) => format!("{blocks}\t{edges}\t{owners}\t{opens}\t{peak}"),
                None => "\t\t\t\t".to_owned(),
            };
            println!(
                "{id}\t{}\t{}\t\t{}\t{analysis}\t{tracked}\t{counts}",
                row.start, row.status, row.projection_ns
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mutually_exclusive_loans_do_not_overlap_and_borrow_parameters_are_not_owners() {
        let source = "class R(val n: Int)\nfun see(x: R) {}\n\
            fun f(own a: R, b: R, cond: Boolean) {\n\
              if (cond) { borrow val x = a; see(x) } else { borrow val y = b; see(y) }\n\
            }";
        let unit = measure(source, "case.ko").unwrap();
        assert_eq!(unit.status, "ready");
        // 标准库不参与计数，按声明字节位置区分函数。
        assert_eq!(unit.functions.len(), 2);
        let f = unit
            .functions
            .iter()
            .find(|f| f.start == source.find("fun f").unwrap())
            .unwrap();
        assert_eq!(f.status, "accept");
        assert_eq!(f.tracked, Some(2));
        assert_eq!(
            f.shape,
            Some(Shape {
                blocks: 4,
                edges: 4,
                owners: 1,
                opens: 2,
                peak: 1
            })
        );
    }

    #[test]
    fn back_edges_reuse_borrow_ids_but_distinct_live_holds_are_counted() {
        let source = "class R(val n: Int)\nfun see(x: R) {}\n\
            fun f(own a: R, cond: Boolean) {\n\
              while (cond) { borrow val x = a; borrow val y = a; see(x); see(y) }\n\
            }";
        let unit = measure(source, "case.ko").unwrap();
        let f = unit
            .functions
            .iter()
            .find(|f| f.start == source.find("fun f").unwrap())
            .unwrap();
        assert_eq!(f.status, "accept");
        let shape = f.shape.as_ref().unwrap();
        assert_eq!((shape.opens, shape.peak), (2, 2));
    }

    #[test]
    fn combined_verdict_keeps_lambda_cost_but_never_publishes_a_partial_graph() {
        let source = "class R(val n: Int)\nfun run(f: () -> Unit) { f() }\n\
            fun eat(own x: R) {}\nfun f() {}\n\
            fun f(n: Int) { run({ val x = R(0); eat(x); eat(x) }) }";
        let unit = measure(source, "case.ko").unwrap();
        assert_eq!(unit.functions.len(), 4);
        let trivial = unit
            .functions
            .iter()
            .find(|f| f.start == source.find("fun f()").unwrap())
            .unwrap();
        assert_eq!(trivial.status, "trivial");
        assert_eq!(trivial.tracked, Some(0));
        assert!(trivial.analysis_ns.is_none());
        let lambda = unit
            .functions
            .iter()
            .find(|f| f.start == source.find("fun f(n").unwrap())
            .unwrap();
        assert_eq!(lambda.status, "reject");
        assert!(lambda.tracked.unwrap() > 0 && lambda.analysis_ns.is_some());
        assert!(lambda.shape.is_none());
    }

    #[test]
    fn source_set_respects_single_file_package_paths() {
        let source = "package app\nfun f() {}";
        let misplaced = measure(source, "case.ko").unwrap();
        assert_eq!(misplaced.status, "path");
        assert!(misplaced.functions.is_empty());
        assert_eq!(
            measure(source, "src/app/case.ko").unwrap().functions.len(),
            1
        );
    }

    #[test]
    fn source_diagnostics_do_not_become_zero_cost_graphs() {
        let unit = measure("fun bad(): Int = true", "case.ko").unwrap();
        assert_eq!(unit.status, "types");
        assert!(unit.functions.is_empty());
    }
}

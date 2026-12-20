//! 重复检查同一批真实的单图投影，隔离初始化、构图和进程启动成本。
#[allow(dead_code)]
#[path = "../tests/host/mod.rs"]
mod host;

use lang_frontend::ownership_checking::kernel_projection::project_function;
use lang_frontend_kernel::Failure;
use std::{hint::black_box, time::Instant};

fn elapsed(mut work: impl FnMut()) -> u128 {
    for _ in 0..128 {
        work();
    }
    let start = Instant::now();
    for _ in 0..8192 {
        work();
    }
    start.elapsed().as_nanos()
}

fn measure(file: &str, source: &str, functions: &[&str]) -> Result<(), String> {
    host::with_standard_source(source, file, |ast, names, typed, user| {
        let mut graphs = Vec::new();
        for &name in functions {
            let decl = host::function_in_source(names, user, name)?;
            let projection = project_function(source, ast, names, typed, decl)?;
            let blocks = projection.single()?.blocks.len();
            if projection.tracked == 0 {
                return Err(format!("未进入内核: {name}"));
            }
            let verdict = projection.check();
            if let Err(Failure::Invalid(reason) | Failure::Unsupported(reason)) = verdict {
                return Err(format!("{name}: {reason}"));
            }
            println!("{file} {name} {blocks} {verdict:?}");
            graphs.push((projection, verdict));
        }
        // 单独测量复制与销毁的代价。不能将它直接从另一段计时中扣除。
        let inputs = graphs
            .iter()
            .map(|(p, _)| p.single())
            .collect::<Result<Vec<_>, _>>()?;
        let clone_ns = elapsed(|| {
            for &input in &inputs {
                black_box(black_box(input).clone());
            }
        });
        let check_ns = elapsed(|| {
            for (projection, expected) in &graphs {
                assert_eq!(&black_box(projection).check(), expected);
            }
        });
        println!("batch {file} {} {clone_ns} {check_ns}", graphs.len());
        Ok(())
    })
}

fn main() -> Result<(), String> {
    measure(
        "node.ko",
        include_str!(
            "../../../../crates/lang-codegen/src/native_nullable_when_tests/sources/node.ko"
        ),
        &[
            "touch",
            "touchNullable",
            "observe",
            "consume",
            "accept",
            "enclose",
            "delayed",
            "entry",
        ],
    )?;
    measure(
        "use-after-move.ko",
        include_str!(
            "../../../../crates/lang-frontend/tests/fixtures/phase3/ownership-fail/use-after-move.ko"
        ),
        &[
            "take",
            "mutate",
            "mixed",
            "fail",
            "borrowed",
            "immutable",
            "conflict",
            "containerFail",
        ],
    )?;
    measure(
        "map_wordfreq.ko",
        include_str!("../../../../bench/workloads/map_wordfreq/main.ko"),
        &["batch"],
    )
}

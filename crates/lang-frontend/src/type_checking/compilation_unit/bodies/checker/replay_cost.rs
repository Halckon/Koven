//! 固定点负载只测主体检查。outside 仅在名称环境可见，触发真实的待定写回。
use super::*;
use crate::{
    lexer::lex,
    name_resolution::{index_compilation_unit, resolve_compilation_unit_names},
    parser::parse_file,
    type_checking::standard_environments,
};
use std::{cell::Cell, fmt::Write, time::Instant};

thread_local! {
    pub(super) static INDEX_BUILDS: Cell<usize> = const { Cell::new(0) };
    pub(super) static IT_SCANS: Cell<usize> = const { Cell::new(0) };
    pub(super) static PASSES: Cell<usize> = const { Cell::new(0) };
}

fn program(width: usize, depth: usize, pending: bool) -> String {
    let mut text = String::new();
    for i in 0..width {
        writeln!(
            text,
            "fun transform{i}(x: Int): Int {{
    val scale: (Int) -> Int = {{ it + {i} }}
    return scale(x)
}}"
        )
        .unwrap();
    }
    let condition = if pending { "outside()" } else { "true" };
    writeln!(
        text,
        "fun update0(inout row: List<Int>, p: List<Int>): Unit {{
    row = if ({condition}) p else p
}}"
    )
    .unwrap();
    for i in 1..depth {
        writeln!(
            text,
            "fun update{i}(inout row: List<Int>, p: List<Int>): Unit {{
    update{}(&row, p)
}}",
            i - 1
        )
        .unwrap();
    }
    writeln!(
        text,
        "fun consume(p: List<Int>, flag: Boolean): Unit {{
    var row = p
    while (flag) {{
        for (value in row) {{}}
        update{}(&row, p)
    }}
}}",
        depth - 1
    )
    .unwrap();
    text
}

fn measure(width: usize, depth: usize, pending: bool) {
    let text = program(width, depth, pending);
    let mut sources = SourceMap::new();
    let source = sources.add_source("large.ko", &text).unwrap();
    let file = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
    let inputs = [SourceUnitInput::memory_document(source, &file)];
    let (mut environment, types) = standard_environments();
    environment.declare_function("outside").unwrap();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .unwrap()
        .validate()
        .unwrap();
    let prepared = collect_signatures_with_files(&sources, &inputs, names.names(), &types).unwrap();
    assert_eq!(prepared.signatures.declarations().len(), width + depth + 1);
    INDEX_BUILDS.set(0);
    IT_SCANS.set(0);
    PASSES.set(0);
    let start = Instant::now();
    let checker = BodyChecker::new(
        &sources,
        prepared.files,
        names.names(),
        &types,
        prepared.signatures,
    );
    let checked = checker.check_bodies_to_fixed_point().unwrap();
    let elapsed = start.elapsed();
    assert_eq!(IT_SCANS.get(), 0, "已知一元函数不应扫描隐式参数引用");
    assert_eq!(INDEX_BUILDS.get(), 1, "重放不应重建主体索引");
    // 不能只验证声明存在，最终轮必须仍为每个转换函数的 lambda 发布类型。
    let typed_lambdas = checked
        .parts
        .expression_types
        .keys()
        .filter(|key| {
            matches!(
                file.ast()
                    .expressions()
                    .get(key.expression())
                    .unwrap()
                    .payload(),
                Expression::Lambda { .. }
            )
        })
        .count();
    assert_eq!(typed_lambdas, width);
    assert!(
        checked.diagnostics.is_empty(),
        "{:?}",
        checked.diagnostics.first()
    );
    assert_eq!(
        checked.call_writebacks.len(),
        if pending { depth } else { 0 }
    );
    assert_eq!(checked.loop_replay_sites.len(), usize::from(pending));
    assert_eq!(
        checked.parts.storage_recovery.pending_iterations.len(),
        usize::from(pending)
    );
    assert_eq!(checked.parts.iterations.len(), usize::from(!pending));
    assert_eq!(PASSES.get(), if pending { depth + 2 } else { 1 });
    eprintln!(
        "width={width} depth={depth} pending={pending} bytes={} passes={} body_ns={}",
        text.len(),
        PASSES.get(),
        elapsed.as_nanos()
    );
}

#[test]
fn writebacks_reach_the_loop_before_local_replay() {
    measure(4, 3, false);
    measure(4, 3, true);
}

#[test]
#[ignore = "手动 release 性能对照"]
fn large_body_replay() {
    measure(512, 6, false);
    measure(512, 6, true);
}

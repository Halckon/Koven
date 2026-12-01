//! 比较工作列表在同形回边及 DAG 上的槽宽成本，每个进程只测一个输入。
use std::error::Error;
use std::time::Instant;

use koven_offline_kernel::input::{Block, Edge, Input, Local, Op, Span, Statement, TypeClass};
use koven_offline_kernel::{graph, ownership};

const SITE: Span = Span { start: 0, end: 1 };
const USAGE: &str = "measure_flow <loop-flow|dag-flow|dag-analyze|dag-values-analyze|loop-values|loop-storage> <blocks> <slots>";

fn chain(block_count: usize, slot_count: usize, back_edge: bool) -> Input {
    let mut blocks: Vec<_> = (0..block_count)
        .map(|id| Block {
            statements: Vec::new(),
            edge: Edge::Goto(id + 1),
            span: SITE,
        })
        .collect();
    let statement = |op| Statement { op, span: SITE };
    blocks[0].statements.push(statement(Op::Init(0)));
    // 第一次及每次重入都消费并重建同一槽。回边绕开入口初始化。
    blocks[1].statements = vec![statement(Op::Move(0)), statement(Op::Init(0))];
    let exit = block_count - 1;
    if back_edge {
        blocks[exit - 1].edge = Edge::Branch(1, exit);
    }
    blocks[exit].edge = Edge::Return;
    blocks[exit].statements.push(statement(Op::Move(0)));
    Input {
        source_len: SITE.end,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                mutable: false,
                scoped: false,
            };
            slot_count
        ],
        callees: vec![],
        entry: 0,
        blocks,
    }
}

// 每个循环体块都改变出口状态，偶数个体块恰好恢复回边入口状态。
fn fill_body(input: &mut Input, scoped: bool) {
    let exit = input.blocks.len() - 1;
    if scoped {
        input.locals[1].scoped = true;
    }
    for (index, block) in input.blocks[1..exit].iter_mut().enumerate() {
        let ops = match (index % 2, scoped) {
            (0, false) => vec![Op::Move(0)],
            (_, false) => vec![Op::Init(0)],
            (0, true) => vec![Op::Move(0), Op::StorageLive(1), Op::Init(1)],
            (_, true) => vec![Op::StorageDead(1), Op::Init(0)],
        };
        block.statements = ops
            .into_iter()
            .map(|op| Statement { op, span: SITE })
            .collect();
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [mode, blocks, slots] = args.as_slice() else {
        return Err(USAGE.into());
    };
    let back_edge = match mode.as_str() {
        "loop-flow" | "loop-values" | "loop-storage" => true,
        "dag-flow" | "dag-analyze" | "dag-values-analyze" => false,
        _ => return Err(USAGE.into()),
    };
    let block_count: usize = blocks.parse()?;
    let slot_count: usize = slots.parse()?;
    if block_count < 3 || slot_count == 0 {
        return Err(USAGE.into());
    }
    let dense = matches!(
        mode.as_str(),
        "loop-values" | "loop-storage" | "dag-values-analyze"
    );
    if dense && !block_count.is_multiple_of(2) {
        return Err("密集输入需要偶数个块，保证回边恢复入口状态".into());
    }
    if mode == "loop-storage" && slot_count < 2 {
        return Err("显式存储输入需要至少两个槽".into());
    }
    let mut input = chain(block_count, slot_count, back_edge);
    if dense {
        fill_body(&mut input, mode == "loop-storage");
    }
    let start = Instant::now();
    let result = if matches!(mode.as_str(), "dag-analyze" | "dag-values-analyze") {
        graph::validate(input)
            .and_then(ownership::analyze)
            .map(drop)
    } else {
        ownership::check_flow(input)
    };
    let elapsed = start.elapsed();
    result.expect("所选图须通过对应的所有权入口");
    println!(
        "{mode}\t{block_count}\t{slot_count}\t{}",
        elapsed.as_nanos()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use koven_offline_kernel::Failure;

    #[test]
    fn dense_back_edge_needs_the_second_body_block_to_restore_the_root_slot() {
        for scoped in [false, true] {
            let mut cycle = chain(4, 2, true);
            fill_body(&mut cycle, scoped);
            assert_eq!(ownership::check_flow(cycle.clone()), Ok(()));
            assert!(matches!(
                cycle.blocks[2].statements.pop().unwrap().op,
                Op::Init(0)
            ));
            assert!(matches!(
                ownership::check_flow(cycle),
                Err(Failure::Reject {
                    code: "MOVE_UNAVAILABLE",
                    ..
                })
            ));
        }
    }

    #[test]
    fn back_edge_reenters_with_a_live_slot_and_skips_the_initialization() {
        let mut cycle = chain(3, 2, true);
        assert!(matches!(
            graph::validate(cycle.clone()),
            Err(Failure::Unsupported("reachable cycle"))
        ));
        assert_eq!(ownership::check_flow(cycle.clone()), Ok(()));
        cycle.blocks[1].edge = Edge::Branch(0, 2);
        assert!(matches!(
            ownership::check_flow(cycle),
            Err(Failure::Invalid(_))
        ));
        assert!(
            graph::validate(chain(3, 2, false))
                .and_then(ownership::analyze)
                .is_ok()
        );
    }
}

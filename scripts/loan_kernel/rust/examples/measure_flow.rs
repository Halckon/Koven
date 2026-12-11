//! 比较工作列表在同形回边及 DAG 上的槽宽成本，每个进程只测一个输入。
use std::error::Error;
use std::time::{Duration, Instant};

use koven_offline_kernel::input::{
    Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
};
use koven_offline_kernel::{cleanup, graph, ownership};

const SITE: Span = Span { start: 0, end: 1 };
const USAGE: &str = "measure_flow <loop-flow|dag-flow|dag-analyze|dag-values-analyze|loop-values|loop-storage|loop-origins|loop-joined|loop-overwrites|dag-overwrites> <blocks> <slots> [mixed]";

fn empty_chain(block_count: usize, slot_count: usize, back_edge: bool) -> Input {
    let mut blocks: Vec<_> = (0..block_count)
        .map(|id| Block {
            statements: Vec::new(),
            edge: Edge::Goto(id + 1),
            span: SITE,
        })
        .collect();
    let exit = block_count - 1;
    if back_edge {
        blocks[exit - 1].edge = Edge::Branch(1, exit);
    }
    blocks[exit].edge = Edge::Return;
    Input {
        source_len: SITE.end,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                mutable: false,
                scoped: false,
                root: Root::Owned,
            };
            slot_count
        ],
        callees: vec![],
        entry: 0,
        blocks,
    }
}

fn statement(op: Op) -> Statement {
    Statement { op, span: SITE }
}

fn chain(block_count: usize, slot_count: usize, back_edge: bool) -> Input {
    let mut input = empty_chain(block_count, slot_count, back_edge);
    input.blocks[0].statements.push(statement(Op::Init(0)));
    // 第一次及每次重入都消费并重建同一槽。回边绕开入口初始化。
    input.blocks[1].statements = vec![statement(Op::Move(0)), statement(Op::Init(0))];
    input.blocks[block_count - 1]
        .statements
        .push(statement(Op::Move(0)));
    input
}

// 全部槽一直持有资源，分别测单来源、迟到的第二来源和逐块覆盖一个槽。
// mixed 把奇数槽改为纯移动，同样的释放改列为立即释放。
fn measure_origins(mode: &str, blocks: usize, slots: usize, mixed: bool) -> Duration {
    let cyclic = mode != "dag-overwrites";
    let mut input = empty_chain(blocks, slots, cyclic);
    if mixed {
        input.types.push(TypeClass::PureMoveOnly);
        for local in input.locals.iter_mut().skip(1).step_by(2) {
            local.ty = 1;
        }
    }
    input.blocks[0].statements = (0..slots).map(|slot| statement(Op::Init(slot))).collect();
    let overwrites = match mode {
        "loop-origins" => 0,
        "loop-joined" => {
            input.blocks[0].edge = Edge::Branch(2, 1);
            for (slot, local) in input.locals.iter_mut().enumerate() {
                local.mutable = true;
                input.blocks[1]
                    .statements
                    .push(statement(Op::ReplaceFresh(slot)));
            }
            slots
        }
        _ => {
            input.locals[0].mutable = true;
            for block in &mut input.blocks[1..blocks - 1] {
                block.statements.push(statement(Op::ReplaceFresh(0)));
            }
            blocks - 2
        }
    };
    let start = Instant::now();
    let plan = if cyclic {
        cleanup::flow_flags(&input)
    } else {
        cleanup::dag_flags(&input)
    }
    .expect("来源测量图须通过清理检查");
    let elapsed = start.elapsed();
    let pure = if mixed { slots / 2 } else { 0 };
    let exit = blocks - 1;
    assert_eq!(plan.returns[&exit].len(), slots - pure);
    assert_eq!(plan.immediate.returns.get(&exit).map_or(0, Vec::len), pure);
    // 逐块覆盖只作用于词法槽 0；joined 覆盖全部槽，其中纯移动槽另列。
    let pure_overwrites = if mode == "loop-joined" { pure } else { 0 };
    assert_eq!(plan.overwrites.len(), overwrites - pure_overwrites);
    assert_eq!(plan.immediate.overwrites.len(), pure_overwrites);
    if mode == "loop-joined" {
        assert!(
            plan.returns[&exit]
                .iter()
                .chain(plan.immediate.returns.get(&exit).into_iter().flatten())
                .all(|slot| slot.origins.len() == 2)
        );
    }
    assert!(plan.flags.is_empty());
    elapsed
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
        block.statements = ops.into_iter().map(statement).collect();
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (mode, blocks, slots, mixed) = match args.as_slice() {
        [mode, blocks, slots] => (mode, blocks, slots, false),
        [mode, blocks, slots, flag] if flag == "mixed" => (mode, blocks, slots, true),
        _ => return Err(USAGE.into()),
    };
    let ownership_back_edge = match mode.as_str() {
        "loop-flow" | "loop-values" | "loop-storage" => Some(true),
        "dag-flow" | "dag-analyze" | "dag-values-analyze" => Some(false),
        "loop-origins" | "loop-joined" | "loop-overwrites" | "dag-overwrites" => None,
        _ => return Err(USAGE.into()),
    };
    let block_count: usize = blocks.parse()?;
    let slot_count: usize = slots.parse()?;
    if block_count < 3 || slot_count == 0 {
        return Err(USAGE.into());
    }
    let elapsed = match ownership_back_edge {
        Some(_) if mixed => return Err("mixed 只适用于来源与覆盖测量".into()),
        None if mixed && slot_count < 2 => return Err("mixed 至少需要两个槽才有纯移动槽".into()),
        Some(back_edge) => measure_ownership(mode, block_count, slot_count, back_edge)?,
        None => measure_origins(mode, block_count, slot_count, mixed),
    };
    println!(
        "{mode}\t{block_count}\t{slot_count}\t{}",
        elapsed.as_nanos()
    );
    Ok(())
}

fn measure_ownership(
    mode: &str,
    block_count: usize,
    slot_count: usize,
    back_edge: bool,
) -> Result<Duration, Box<dyn Error>> {
    let dense = matches!(mode, "loop-values" | "loop-storage" | "dag-values-analyze");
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
    let result = if matches!(mode, "dag-analyze" | "dag-values-analyze") {
        graph::validate(input)
            .and_then(ownership::analyze)
            .map(drop)
    } else {
        ownership::check_flow(input)
    };
    let elapsed = start.elapsed();
    result.expect("所选图须通过对应的所有权入口");
    Ok(elapsed)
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

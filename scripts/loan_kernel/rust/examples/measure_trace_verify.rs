//! 测量一个根反复构造后移交时，核对给定候选事件序列的成本。
use koven_offline_kernel::{
    cleanup::{
        ResourceId,
        trace::{Disposition, Event, Instance, Replay},
    },
    input::{Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass},
};
use std::{env, error::Error, time::Instant};

const SITE: Span = Span { start: 0, end: 1 };

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let usage = "usage: measure_trace_verify <rounds> [<side blocks> <queries>]";
    let rounds: usize = args.next().ok_or(usage)?.parse()?;
    let (side, queries) = match (args.next(), args.next()) {
        (None, None) => (0usize, 1usize),
        (Some(n), Some(q)) => (n.parse()?, q.parse()?),
        _ => return Err(usage.into()),
    };
    if rounds == 0 || queries == 0 || side > usize::MAX - 3 || args.next().is_some() {
        return Err(usage.into());
    }
    let block = |ops: Vec<Op>, edge| Block {
        statements: ops
            .into_iter()
            .map(|op| Statement { op, span: SITE })
            .collect(),
        edge,
        span: SITE,
    };
    // 旁路可达，核验始终走直达循环的边。单参数保留原来的三块图。
    let body = side + 1;
    let entry = if side == 0 {
        Edge::Goto(body)
    } else {
        Edge::Branch(body, 1)
    };
    let mut blocks = vec![block(vec![], entry)];
    blocks.extend((1..body).map(|id| block(vec![], Edge::Goto(id + 1))));
    blocks.push(block(
        vec![Op::Init(0), Op::Move(0)],
        Edge::Branch(body, body + 1),
    ));
    blocks.push(block(vec![], Edge::Return));
    let input = Input {
        source_len: 1,
        types: vec![TypeClass::LexicalResource],
        locals: vec![Local {
            ty: 0,
            mutable: false,
            scoped: false,
            root: Root::Owned,
        }],
        callees: vec![],
        entry: 0,
        blocks,
    };
    let prepared = Replay::new(&input).expect("有限循环样例应通过整图检查");
    let path: Vec<_> = [0]
        .into_iter()
        .chain(std::iter::repeat_n(body, rounds))
        .chain([body + 1])
        .collect();
    // 手工生成每轮唯一的 Move，避免先收集内核回放结果影响进程峰值。
    let candidate: Vec<_> = (1..=rounds)
        .map(|step| Event {
            step,
            statement: 1,
            owner: 0,
            instance: Instance {
                site: ResourceId {
                    block: body,
                    init_index: 0,
                },
                occurrence: step,
            },
            disposition: Disposition::Move,
        })
        .collect();
    let start = Instant::now();
    for _ in 0..queries {
        prepared
            .verify(&path, &candidate)
            .expect("每轮移交应对应同轮构造的实例");
    }
    // 第二列是全部查询的总纳秒数。
    println!("{rounds}\t{}", start.elapsed().as_nanos());
    Ok(())
}

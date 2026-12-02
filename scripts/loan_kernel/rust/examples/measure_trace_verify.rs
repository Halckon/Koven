//! 测量一个根反复构造后移交时，核对给定候选事件序列的成本。
use koven_offline_kernel::{
    cleanup::{
        ResourceId,
        trace::{Disposition, Event, Instance, Replay},
    },
    input::{Block, Edge, Input, Local, Op, Span, Statement, TypeClass},
};
use std::{env, error::Error, time::Instant};

const SITE: Span = Span { start: 0, end: 1 };

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let usage = "usage: measure_trace_verify <positive rounds>";
    let rounds: usize = args.next().ok_or(usage)?.parse()?;
    if rounds == 0 || args.next().is_some() {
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
    let input = Input {
        source_len: 1,
        types: vec![TypeClass::LexicalResource],
        locals: vec![Local {
            ty: 0,
            mutable: false,
            scoped: false,
        }],
        callees: vec![],
        entry: 0,
        blocks: vec![
            block(vec![], Edge::Goto(1)),
            block(vec![Op::Init(0), Op::Move(0)], Edge::Branch(1, 2)),
            block(vec![], Edge::Return),
        ],
    };
    let prepared = Replay::new(&input).expect("有限循环样例应通过整图检查");
    let path: Vec<_> = [0]
        .into_iter()
        .chain(std::iter::repeat_n(1, rounds))
        .chain([2])
        .collect();
    // 手工生成每轮唯一的 Move，避免先收集内核回放结果影响进程峰值。
    let candidate: Vec<_> = (1..=rounds)
        .map(|step| Event {
            step,
            statement: 1,
            owner: 0,
            instance: Instance {
                site: ResourceId {
                    block: 1,
                    init_index: 0,
                },
                occurrence: step,
            },
            disposition: Disposition::Move,
        })
        .collect();
    let start = Instant::now();
    prepared
        .verify(&path, &candidate)
        .expect("每轮移交应对应同轮构造的实例");
    println!("{rounds}\t{}", start.elapsed().as_nanos());
    Ok(())
}

//! loop-resource-transfer.ko 的资源操作。块 0 是循环头，块 1 是循环体，块 2 是出口。
use koven_offline_kernel::input::{
    Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
};

pub const SITE: Span = Span { start: 0, end: 1 };

pub fn block(ops: impl IntoIterator<Item = Op>, edge: Edge) -> Block {
    Block {
        statements: ops
            .into_iter()
            .map(|op| Statement { op, span: SITE })
            .collect(),
        edge,
        span: SITE,
    }
}

pub fn loop_input() -> Input {
    Input {
        source_len: SITE.end,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                mutable: false,
                scoped: true,
                root: Root::Owned
            };
            2
        ],
        callees: vec![],
        entry: 0,
        blocks: vec![
            block([], Edge::Branch(1, 2)),
            block(
                [
                    Op::StorageLive(0),
                    Op::Init(0),
                    Op::StorageLive(1),
                    Op::Transfer { from: 0, to: 1 },
                    Op::StorageDead(1),
                    Op::StorageDead(0),
                ],
                Edge::Goto(0),
            ),
            block([], Edge::Return),
        ],
    }
}

pub fn path(rounds: usize) -> Vec<usize> {
    let mut path = vec![0];
    for _ in 0..rounds {
        path.extend([1, 0]);
    }
    path.push(2);
    path
}

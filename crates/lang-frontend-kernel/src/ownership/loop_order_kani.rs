use super::reinitialized;
use crate::input::{Argument, Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass};

fn dummy_span() -> Span {
    Span { start: 0, end: 1 }
}

fn dummy_arg(local: usize) -> Argument {
    Argument {
        local,
        span: dummy_span(),
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

fn any_op(target: usize) -> (Op, bool) {
    match kani::any::<u8>() % 9 {
        0 => (Op::Init(target), true),
        1 => (Op::ReplaceFresh(target), true),
        2 => (
            Op::ReplaceFrom {
                source: dummy_arg(1),
                to: target,
            },
            true,
        ),
        3 => (
            Op::Transfer {
                from: 1,
                to: target,
            },
            true,
        ),
        4 => (
            Op::BindOwn {
                from: 1,
                to: target,
            },
            true,
        ),
        5 => (Op::Move(target), false),
        6 => (Op::MoveCapture(target), false),
        7 => (Op::StorageLive(target), false),
        _ => (Op::StorageDead(target), false),
    }
}

#[kani::proof]
fn loop_order_reinitialized_exact_single_following_stmt() {
    let target: usize = usize::from(kani::any::<bool>());
    let queried: usize = usize::from(kani::any::<bool>());
    let (op, is_reinit_op) = any_op(target);

    let input = Input {
        source_len: 10,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            },
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            },
        ],
        callees: vec![],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Move(queried),
                    span: dummy_span(),
                },
                Statement {
                    op,
                    span: dummy_span(),
                },
            ],
            edge: Edge::Return,
            span: dummy_span(),
        }],
    };

    // 第 0 条语句之后只有第 1 条语句：仅当 op 为五种重初始化操作之一且目标 == queried 时返回 true。
    assert_eq!(
        reinitialized(&input, 0, 0, queried),
        is_reinit_op && target == queried
    );
    // 最后一条语句之后没有任何语句，必返回 false。
    assert!(!reinitialized(&input, 0, 1, queried));
}

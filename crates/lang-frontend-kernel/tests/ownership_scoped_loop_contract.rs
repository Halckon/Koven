//! SPEC-1148：`scoped` 显式寿命槽在分支与循环中的 `StorageLive`/`StorageDead` 契约。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::check_flow;

const fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn stmt(op: Op, start: usize, end: usize) -> Statement {
    Statement {
        op,
        span: span(start, end),
    }
}

fn scoped_local() -> Local {
    Local {
        ty: 0,
        scoped: true,
        root: Root::Owned,
        mutable: true,
    }
}

fn block(statements: Vec<Statement>, edge: Edge, start: usize, end: usize) -> Block {
    Block {
        statements,
        edge,
        span: span(start, end),
    }
}

#[test]
fn loop_with_balanced_storage_live_and_dead_is_accepted() {
    let input = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![scoped_local()],
        callees: vec![],
        entry: 0,
        blocks: vec![
            block(vec![], Edge::Goto(1), 0, 10),
            block(vec![], Edge::Branch(2, 3), 10, 20),
            block(
                vec![
                    stmt(Op::StorageLive(0), 21, 25),
                    stmt(Op::Init(0), 26, 30),
                    stmt(Op::StorageDead(0), 31, 35),
                ],
                Edge::Goto(1),
                20,
                40,
            ),
            block(vec![], Edge::Return, 40, 50),
        ],
    };
    assert_eq!(check_flow(input), Ok(()));
}

#[test]
fn loop_missing_storage_dead_before_back_edge_reopen_is_rejected() {
    let input = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![scoped_local()],
        callees: vec![],
        entry: 0,
        blocks: vec![
            block(vec![], Edge::Goto(1), 0, 10),
            block(vec![], Edge::Branch(2, 3), 10, 20),
            block(
                vec![stmt(Op::StorageLive(0), 21, 25), stmt(Op::Init(0), 26, 30)],
                Edge::Goto(1),
                20,
                40,
            ),
            block(vec![], Edge::Return, 40, 50),
        ],
    };
    assert!(matches!(check_flow(input), Err(Failure::Invalid(_))));
}

#[test]
fn move_after_storage_dead_or_init_before_storage_live_is_rejected() {
    let move_after_dead = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![scoped_local()],
        callees: vec![],
        entry: 0,
        blocks: vec![block(
            vec![
                stmt(Op::StorageLive(0), 1, 5),
                stmt(Op::Init(0), 6, 10),
                stmt(Op::StorageDead(0), 11, 15),
                stmt(Op::Move(0), 16, 20),
            ],
            Edge::Return,
            0,
            30,
        )],
    };
    assert!(matches!(
        check_flow(move_after_dead),
        Err(Failure::Invalid(_))
    ));

    let init_before_live = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![scoped_local()],
        callees: vec![],
        entry: 0,
        blocks: vec![block(vec![stmt(Op::Init(0), 1, 5)], Edge::Return, 0, 20)],
    };
    assert!(matches!(
        check_flow(init_before_live),
        Err(Failure::Invalid(_))
    ));
}

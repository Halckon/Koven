//! SPEC-1199：`ownership::unique_prior_move` 与 `ownership::common_prior_move` 的契约测试。
//! 覆盖未初始化根、线性移动、`CallUnit(Own)` 消费点定位、双路径不同来源合流（返回 `None`），
//! 以及双出口同源失败（`unique_prior_move` 返回 `None`，`common_prior_move` 返回共同来源）。
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{common_prior_move, unique_prior_move};

fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn stmt(op: Op, start: usize, end: usize) -> Statement {
    Statement {
        op,
        span: span(start, end),
    }
}

fn block(statements: Vec<Statement>, edge: Edge, start: usize, end: usize) -> Block {
    Block {
        statements,
        edge,
        span: span(start, end),
    }
}

fn owned_local() -> Local {
    Local {
        ty: 0,
        root: Root::Owned,
        mutable: true,
        scoped: false,
    }
}

fn make_input(locals: Vec<Local>, callees: Vec<Vec<Parameter>>, blocks: Vec<Block>) -> Input {
    Input {
        source_len: 200,
        types: vec![TypeClass::PureMoveOnly],
        locals,
        callees,
        entry: 0,
        blocks,
    }
}

#[test]
fn uninitialized_root_has_no_prior_move() {
    let input = make_input(
        vec![owned_local()],
        vec![],
        vec![block(vec![stmt(Op::Move(0), 10, 12)], Edge::Return, 0, 20)],
    );
    assert_eq!(unique_prior_move(&input), Ok(None));
    assert_eq!(common_prior_move(&input), Ok(None));
}

#[test]
fn linear_move_and_own_call_argument_locate_exact_prior_move_span() {
    let move_input = make_input(
        vec![owned_local()],
        vec![],
        vec![block(
            vec![
                stmt(Op::Init(0), 1, 3),
                stmt(Op::Move(0), 10, 14),
                stmt(Op::Move(0), 20, 24),
            ],
            Edge::Return,
            0,
            30,
        )],
    );
    assert_eq!(unique_prior_move(&move_input), Ok(Some(span(10, 14))));
    assert_eq!(common_prior_move(&move_input), Ok(Some(span(10, 14))));

    let call_input = make_input(
        vec![owned_local()],
        vec![vec![Parameter {
            ty: 0,
            mode: Mode::Own,
        }]],
        vec![block(
            vec![
                stmt(Op::Init(0), 1, 3),
                stmt(
                    Op::CallUnit {
                        callee: 0,
                        arguments: vec![Argument {
                            local: 0,
                            span: span(12, 16),
                            field: None,
                            element: None,
                            receiver: false,
                            name: None,
                        }],
                        reserved_receiver: false,
                    },
                    10,
                    18,
                ),
                stmt(Op::Move(0), 25, 29),
            ],
            Edge::Return,
            0,
            35,
        )],
    );
    assert_eq!(unique_prior_move(&call_input), Ok(Some(span(12, 16))));
    assert_eq!(common_prior_move(&call_input), Ok(Some(span(12, 16))));
}

#[test]
fn distinct_prior_moves_merging_into_one_failure_return_none() {
    let input = make_input(
        vec![owned_local()],
        vec![],
        vec![
            block(vec![stmt(Op::Init(0), 1, 3)], Edge::Branch(1, 2), 0, 5),
            block(vec![stmt(Op::Move(0), 10, 14)], Edge::Goto(3), 8, 16),
            block(vec![stmt(Op::Move(0), 20, 24)], Edge::Goto(3), 18, 26),
            block(vec![stmt(Op::Move(0), 30, 34)], Edge::Return, 28, 36),
        ],
    );
    assert_eq!(unique_prior_move(&input), Ok(None));
    assert_eq!(common_prior_move(&input), Ok(None));
}

#[test]
fn two_failures_sharing_one_prior_move_differ_between_unique_and_common() {
    let input = make_input(
        vec![owned_local()],
        vec![],
        vec![
            block(
                vec![stmt(Op::Init(0), 1, 3), stmt(Op::Move(0), 10, 14)],
                Edge::Branch(1, 2),
                0,
                16,
            ),
            block(vec![stmt(Op::Move(0), 20, 24)], Edge::Return, 18, 26),
            block(vec![stmt(Op::Move(0), 30, 34)], Edge::Return, 28, 36),
        ],
    );
    assert_eq!(unique_prior_move(&input), Ok(None));
    assert_eq!(common_prior_move(&input), Ok(Some(span(10, 14))));
}

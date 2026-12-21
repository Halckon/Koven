//! SPEC-1141：`ownership::check_flow_in_loop_order_with_round` 的静音集合、嵌套回边与条件链契约。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{
    check_flow, check_flow_in_loop_order, check_flow_in_loop_order_with_round,
};

#[derive(Clone, Copy)]
enum Step {
    Read,
    Take,
    Init,
}

fn stmt(step: Step, at: usize) -> Statement {
    let span = Span {
        start: at,
        end: at + 2,
    };
    let call = |callee| Op::CallUnit {
        callee,
        reserved_receiver: false,
        arguments: vec![Argument {
            local: 0,
            span: Span {
                start: at + 1,
                end: at + 2,
            },
            field: None,
            element: None,
            receiver: false,
            name: None,
        }],
    };
    let op = match step {
        Step::Read => call(0),
        Step::Take => call(1),
        Step::Init => Op::Init(0),
    };
    Statement { op, span }
}

fn block(statements: Vec<Statement>, edge: Edge) -> Block {
    Block {
        statements,
        edge,
        span: Span { start: 0, end: 1 },
    }
}

fn base_loop(body: &[Step], exit: &[Step]) -> Input {
    let mut at = 10;
    let mut place = |steps: &[Step]| -> Vec<Statement> {
        steps
            .iter()
            .map(|&s| {
                at += 10;
                stmt(s, at)
            })
            .collect()
    };
    let body = place(body);
    let exit = place(exit);
    Input {
        source_len: 300,
        types: vec![TypeClass::LexicalResource],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: true,
        }],
        callees: [Mode::Shared, Mode::Own]
            .map(|mode| vec![Parameter { ty: 0, mode }])
            .to_vec(),
        entry: 0,
        blocks: vec![
            block(vec![stmt(Step::Init, 5)], Edge::Goto(1)),
            block(Vec::new(), Edge::Branch(2, 3)),
            block(body, Edge::Goto(1)),
            block(exit, Edge::Return),
        ],
    }
}

fn reject_span(result: Result<(), Failure>) -> Option<usize> {
    match result {
        Ok(()) => None,
        Err(Failure::Reject { span, .. }) => Some(span.start),
        Err(other) => panic!("unexpected failure: {other:?}"),
    }
}

#[test]
fn quiet_header_silences_back_edge_only_and_round_flag_distinguishes_phases() {
    use Step::{Init, Read, Take};

    // 首轮 `read@20; take@30` 无错，回边导致 read 失败：默认改报在移出处 31，round=false。
    let back_edge_only = base_loop(&[Read, Take], &[]);
    assert_eq!(reject_span(check_flow(back_edge_only.clone())), Some(21));
    let (res, first_round) = check_flow_in_loop_order_with_round(&back_edge_only, &[], &[]);
    assert_eq!((reject_span(res), first_round), (Some(31), false));

    // 静音循环头 1 消掉仅来自回边的拒绝；静音非循环头（0/2/3）不生效。
    assert_eq!(
        reject_span(check_flow_in_loop_order(&back_edge_only, &[1], &[])),
        None
    );
    for non_header in [0, 2, 3] {
        assert_eq!(
            reject_span(check_flow_in_loop_order(
                &back_edge_only,
                &[non_header],
                &[]
            )),
            Some(31)
        );
    }

    // 首轮已有错误 `take@20; read@30`：静音循环头仍报首轮拒绝，round=true。
    let first_round_err = base_loop(&[Take, Read], &[]);
    let (res, first_round) = check_flow_in_loop_order_with_round(&first_round_err, &[1], &[]);
    assert_eq!((reject_span(res), first_round), (Some(31), true));

    // 循环后读取不受静音影响，仍报错。
    let post_loop = base_loop(&[Take], &[Read]);
    assert_eq!(
        reject_span(check_flow_in_loop_order(&post_loop, &[1], &[])),
        Some(31)
    );

    // 每轮重新初始化：无错误，round=false。
    let reinit = base_loop(&[Read, Take, Init], &[]);
    let (res, first_round) = check_flow_in_loop_order_with_round(&reinit, &[], &[]);
    assert_eq!((reject_span(res), first_round), (None, false));
}

#[test]
fn active_nested_loop_preserves_rejection_under_quiet_outer_header() {
    let mut input = base_loop(&[Step::Take], &[]);
    // block 2 -> block 4 (内层循环头) -> Branch(5, 6); 5 -> 4; 6 -> 1 (外层循环头)。
    input.blocks[2].edge = Edge::Goto(4);
    input.blocks.push(block(Vec::new(), Edge::Branch(5, 6)));
    input.blocks.push(block(Vec::new(), Edge::Goto(4)));
    input.blocks.push(block(Vec::new(), Edge::Goto(1)));

    let bodies = [(1, 2), (4, 5)];
    assert_eq!(
        reject_span(check_flow_in_loop_order(&input, &[1], &bodies)),
        Some(21)
    );
    assert_eq!(
        reject_span(check_flow_in_loop_order(&input, &[1, 4], &bodies)),
        None
    );
}

#[test]
fn quiet_condition_chain_skips_early_exit_replay_but_keeps_normal_exit() {
    let mut input = base_loop(&[Step::Take], &[]);
    // block 1 (循环头) -> Branch(4: 提前退出读取, 5: 正常条件块 -> Goto(2))
    input.blocks[1].edge = Edge::Branch(4, 5);
    input
        .blocks
        .push(block(vec![stmt(Step::Read, 10)], Edge::Return));
    input.blocks.push(block(Vec::new(), Edge::Goto(2)));

    let bodies = [(1, 2)];
    assert_eq!(
        reject_span(check_flow_in_loop_order(&input, &[1], &bodies)),
        None
    );
    assert_eq!(
        reject_span(check_flow_in_loop_order(&input, &[], &bodies)),
        Some(11)
    );

    // 若条件块 5 也可以正常退出到 block 3（在循环后读取），静音仍须保留正常出口的移出。
    input.blocks[5].edge = Edge::Branch(2, 3);
    input.blocks[3].statements.push(stmt(Step::Read, 40));
    assert_eq!(
        reject_span(check_flow_in_loop_order(&input, &[1], &bodies)),
        Some(41)
    );
}

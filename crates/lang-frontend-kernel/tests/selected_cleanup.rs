//! 按路径选择的清理计划：移交在合流处保留分支身份，条件移动可以留下空出口，整条路径校验先于不透明调用报告。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::{Action, Plan, ResourceId, plan, plan_path};
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Argument, Block, BlockId, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement,
    TypeClass,
};
use lang_frontend_kernel::ownership::{Checked, analyze};

const SITE: Span = Span { start: 0, end: 1 };

fn block(ops: impl IntoIterator<Item = Op>, edge: Edge) -> Block {
    Block {
        statements: ops
            .into_iter()
            .map(|op| Statement { op, span: SITE })
            .collect(),
        edge,
        span: SITE,
    }
}

fn checked(entry: BlockId, blocks: Vec<Block>) -> Checked {
    let input = Input {
        source_len: 1,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true
            };
            3
        ],
        callees: vec![vec![Parameter {
            ty: 0,
            mode: Mode::Inout,
        }]],
        entry,
        blocks,
    };
    analyze(validate(input).unwrap()).unwrap()
}

fn action(owner: usize, block: BlockId, init_index: usize) -> Action {
    Action {
        owner,
        resource: ResourceId { block, init_index },
    }
}

fn assert_each_path(graph: &Checked, expected: Plan) {
    let whole = plan(graph).unwrap();
    assert_eq!(whole, expected);
    for (path, actions) in whole {
        assert_eq!(plan_path(graph, &path), Ok(actions), "{path:?}");
    }
}

#[test]
fn transfers_keep_branch_specific_identity_and_current_owner_order_at_join() {
    let graph = checked(
        0,
        vec![
            block([], Edge::Branch(1, 2)),
            block([Op::Init(1), Op::Init(0)], Edge::Goto(3)),
            block([Op::Init(0), Op::Init(1)], Edge::Goto(3)),
            block([Op::Transfer { from: 0, to: 2 }], Edge::Return),
        ],
    );
    assert_each_path(
        &graph,
        Plan::from([
            (vec![0, 1, 3], vec![action(2, 1, 1), action(1, 1, 0)]),
            (vec![0, 2, 3], vec![action(2, 2, 0), action(1, 2, 1)]),
        ]),
    );
}

#[test]
fn conditional_move_can_leave_an_empty_exit() {
    let graph = checked(
        0,
        vec![
            block([Op::Init(0)], Edge::Branch(1, 2)),
            block([Op::Move(0)], Edge::Goto(3)),
            block([], Edge::Goto(3)),
            block([], Edge::Return),
        ],
    );
    assert_each_path(
        &graph,
        Plan::from([
            (vec![0, 1, 3], vec![]),
            (vec![0, 2, 3], vec![action(0, 0, 0)]),
        ]),
    );
}

#[test]
fn validate_the_entire_path_before_reporting_an_opaque_call() {
    let inout = Op::CallUnit {
        reserved_receiver: false,
        callee: 0,
        arguments: vec![Argument {
            local: 0,
            span: SITE,
            field: None,
            element: None,
            receiver: false,
            name: None,
        }],
    };
    let graph = checked(
        1,
        vec![
            block([], Edge::Return),
            block([Op::Init(0)], Edge::Branch(2, 3)),
            block([inout], Edge::Goto(4)),
            block([], Edge::Goto(4)),
            block([], Edge::Return),
        ],
    );
    assert!(matches!(plan(&graph), Err(Failure::Unsupported(_))));
    assert_eq!(plan_path(&graph, &[1, 3, 4]), Ok(vec![action(0, 1, 0)]));
    assert!(matches!(
        plan_path(&graph, &[1, 2, 4]),
        Err(Failure::Unsupported(_))
    ));
    for path in [
        &[][..],
        &[0],
        &[usize::MAX],
        &[1, 2, usize::MAX],
        &[1, 2],
        &[1, 4],
        &[1, 2, 3, 4],
        &[1, 2, 4, 0],
    ] {
        assert!(
            matches!(plan_path(&graph, path), Err(Failure::Invalid(_))),
            "{path:?}"
        );
    }
}

#[test]
fn one_complete_path_survives_the_whole_graph_prefix_limit() {
    let mut blocks = vec![];
    let mut path = vec![];
    for _ in 0..11 {
        let id = blocks.len();
        path.extend([id, id + 1]);
        blocks.push(block([], Edge::Branch(id + 1, id + 2)));
        blocks.push(block([], Edge::Goto(id + 3)));
        blocks.push(block([], Edge::Goto(id + 3)));
    }
    let end = blocks.len();
    path.push(end);
    blocks.push(block([Op::Init(0)], Edge::Return));
    let graph = checked(0, blocks);
    assert!(matches!(plan(&graph), Err(Failure::Unsupported(_))));
    assert_eq!(plan_path(&graph, &path), Ok(vec![action(0, end, 0)]));
}

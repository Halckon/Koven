//! 有限路径的资源轨迹：回边上的逐点身份、按块计数的访问，以及轨迹校验对迭代、owner、位置与顺序的拒绝。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::ResourceId;
use lang_frontend_kernel::cleanup::trace::{
    Disposition, Event, Instance, Replay, all_returns, replay, verify,
};
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};

const SITE: Span = Span { start: 0, end: 4 };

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

fn input(blocks: Vec<Block>) -> Input {
    Input {
        source_len: SITE.end,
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
        callees: [vec![Mode::Shared, Mode::Own, Mode::Own], vec![Mode::Inout]]
            .map(|modes| {
                modes
                    .into_iter()
                    .map(|mode| Parameter { ty: 0, mode })
                    .collect()
            })
            .into(),
        entry: 0,
        blocks,
    }
}

fn call(callee: usize, locals: &[usize]) -> Op {
    Op::CallUnit {
        reserved_receiver: false,
        callee,
        arguments: locals
            .iter()
            .enumerate()
            .map(|(i, &local)| Argument {
                local,
                span: Span {
                    start: i,
                    end: i + 1,
                },
                field: None,
                element: None,
                receiver: false,
                name: None,
            })
            .collect(),
    }
}

fn instance(block: usize, init_index: usize, occurrence: usize) -> Instance {
    Instance {
        site: ResourceId { block, init_index },
        occurrence,
    }
}

fn event(
    step: usize,
    statement: usize,
    owner: usize,
    instance: Instance,
    disposition: Disposition,
) -> Event {
    Event {
        step,
        statement,
        owner,
        instance,
        disposition,
    }
}

// 本轮构造的 0 经回边进入下一轮；Transfer 后，Move 由 1 交付该实例。
fn loop_input() -> Input {
    input(vec![
        block([Op::Init(0), Op::Init(2)], Edge::Goto(1)),
        block([], Edge::Branch(2, 3)),
        block(
            [Op::Transfer { from: 0, to: 1 }, Op::Move(1), Op::Init(0)],
            Edge::Goto(1),
        ),
        block([], Edge::Return),
    ])
}

#[test]
fn finite_loops_keep_per_site_identity_across_the_backedge() {
    use Disposition::{Move, Return};
    let cfg = loop_input();
    let prepared = Replay::new(&cfg).unwrap();
    // 同一份整图资格按不同次序重放，第二次两轮仍从第一次 Init 计数。
    for rounds in [2, 0, 1, 2] {
        let mut path = vec![0, 1];
        let mut expected = vec![];
        let mut carried = instance(0, 0, 1);
        for round in 1..=rounds {
            path.extend([2, 1]);
            expected.push(event(2 * round, 1, 1, carried, Move));
            carried = instance(2, 2, round);
        }
        let exit = path.len();
        path.push(3);
        expected.extend([
            event(exit, 0, 2, instance(0, 1, 1), Return),
            event(exit, 0, 0, carried, Return),
        ]);
        assert_eq!(replay(&cfg, &path), Ok(expected.clone()));
        assert_eq!(prepared.replay(&path).unwrap(), expected);
        assert_eq!(verify(&cfg, &path, &expected), Ok(()));
        assert_eq!(prepared.verify(&path, &expected), Ok(()));
    }
}

#[test]
fn short_and_long_paths_count_visits_per_block_even_at_high_block_ids() {
    // 旁路上的块全部可达。短路直接跳到两个构造点共用的循环块。
    // 共 4096 块，16 和 17 步分别落在两种计数方式上。
    let body = 4094;
    let mut blocks = vec![block([], Edge::Branch(body, 1))];
    blocks.extend((1..body).map(|id| block([], Edge::Goto(id + 1))));
    blocks.push(block(
        [Op::Init(0), Op::Move(0), Op::Init(0), Op::Move(0)],
        Edge::Branch(body, body + 1),
    ));
    blocks.push(block([], Edge::Return));
    let cfg = input(blocks);
    let prepared = Replay::new(&cfg).unwrap();
    for rounds in [6, 7, 14, 15, 2] {
        let mut path = vec![0];
        let mut expected = vec![];
        for step in 1..=rounds {
            path.push(body);
            for init in [0, 2] {
                expected.push(event(
                    step,
                    init + 1,
                    0,
                    instance(body, init, step),
                    Disposition::Move,
                ));
            }
        }
        path.push(body + 1);
        assert_eq!(prepared.replay(&path), Ok(expected.clone()));
        assert_eq!(prepared.verify(&path, &expected), Ok(()));
        expected.last_mut().unwrap().instance.occurrence -= 1;
        assert!(matches!(
            prepared.verify(&path, &expected),
            Err(Failure::Invalid(_))
        ));
    }
}

#[test]
fn verification_rejects_wrong_iteration_owner_location_multiplicity_and_order() {
    let cfg = loop_input();
    let prepared = Replay::new(&cfg).unwrap();
    let path = [0, 1, 2, 1, 2, 1, 3];
    let good = replay(&cfg, &path).unwrap();
    let invalid = |candidate: &[Event]| {
        let result = verify(&cfg, &path, candidate);
        assert!(matches!(result, Err(Failure::Invalid(_))));
        assert_eq!(prepared.verify(&path, candidate), result);
    };
    let mut changed = good.clone();
    changed[3].instance.occurrence = 1;
    invalid(&changed);
    changed = good.clone();
    changed[0].owner = 0;
    invalid(&changed);
    changed = good.clone();
    changed[1].step = 2;
    invalid(&changed);
    changed = good.clone();
    changed[1].statement = 0;
    invalid(&changed);
    invalid(&good[1..]);
    changed = good.clone();
    changed.extend_from_slice(&good[..1]);
    invalid(&changed);
    changed = good;
    changed.swap(2, 3);
    invalid(&changed);
}

#[test]
fn own_events_preserve_argument_indices_and_return_uses_end_of_block() {
    use Disposition::{Own, Return};
    let cfg = input(vec![block(
        [Op::Init(0), Op::Init(1), Op::Init(2), call(0, &[1, 2, 0])],
        Edge::Return,
    )]);
    let mut expected = vec![
        event(0, 3, 2, instance(0, 2, 1), Own { argument: 1 }),
        event(0, 3, 0, instance(0, 0, 1), Own { argument: 2 }),
        event(0, 4, 1, instance(0, 1, 1), Return),
    ];
    assert_eq!(replay(&cfg, &[0]), Ok(expected.clone()));
    assert_eq!(verify(&cfg, &[0], &expected), Ok(()));
    expected[0].disposition = Own { argument: 0 };
    assert!(matches!(
        verify(&cfg, &[0], &expected),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn mixed_calls_keep_original_positions_and_count_only_lexical_deliveries() {
    let mut cfg = input(vec![
        block([Op::Init(0)], Edge::Branch(1, 2)),
        block(
            [Op::Init(1), Op::Init(2), call(0, &[0, 1, 2])],
            Edge::Goto(2),
        ),
        block([], Edge::Return),
    ]);
    cfg.types.push(TypeClass::PureMoveOnly);
    for i in [0, 1] {
        cfg.locals[i].ty = 1;
        cfg.callees[0][i].ty = 1;
    }
    let delivered = |round| {
        event(
            round,
            2,
            2,
            instance(1, 1, round),
            Disposition::Own { argument: 2 },
        )
    };
    assert_eq!(
        all_returns(&cfg),
        Ok([(vec![0, 2], vec![]), (vec![0, 1, 2], vec![delivered(1)])].into())
    );

    cfg.blocks[1].edge = Edge::Branch(1, 2);
    let path = [0, 1, 1, 2];
    let expected = [delivered(1), delivered(2)];
    let prepared = Replay::new(&cfg).unwrap();
    assert_eq!(prepared.replay(&path).unwrap(), expected);
    assert_eq!(prepared.verify(&path, &expected), Ok(()));
    let pure = event(1, 2, 1, instance(1, 0, 1), Disposition::Own { argument: 1 });
    assert!(matches!(
        verify(&cfg, &path, &[pure, expected[0], expected[1]]),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn pure_overwrites_transfers_and_scope_exit_have_no_resource_events() {
    let mut cfg = input(vec![block(
        [
            Op::StorageLive(1),
            Op::Init(0),
            Op::Transfer { from: 0, to: 1 },
            Op::ReplaceFresh(1),
            Op::Init(0),
            Op::ReplaceFrom {
                source: Argument {
                    local: 0,
                    span: SITE,
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
                },
                to: 1,
            },
            Op::StorageDead(1),
        ],
        Edge::Return,
    )]);
    cfg.types[0] = TypeClass::PureMoveOnly;
    cfg.locals[1].scoped = true;
    assert_eq!(replay(&cfg, &[0]), Ok(vec![]));
    assert_eq!(verify(&cfg, &[0], &[]), Ok(()));
    assert_eq!(all_returns(&cfg), Ok([(vec![0], vec![])].into()));
}

#[test]
fn whole_graph_flow_rejects_an_unselected_bad_pure_arm() {
    let mut cfg = input(vec![
        block([], Edge::Branch(1, 2)),
        block([], Edge::Return),
        block([Op::Move(1)], Edge::Return),
    ]);
    cfg.types.push(TypeClass::PureMoveOnly);
    cfg.locals[1].ty = 1;
    let error = Failure::Reject {
        code: "MOVE_UNAVAILABLE",
        local: 1,
        span: SITE,
        conflict: None,
    };
    assert_eq!(Replay::new(&cfg).err(), Some(error.clone()));
    assert_eq!(all_returns(&cfg), Err(error.clone()));
    for path in [&[0, 1][..], &[]] {
        assert_eq!(replay(&cfg, path), Err(error.clone()));
        assert_eq!(verify(&cfg, path, &[]), Err(error.clone()));
    }
    cfg.locals[1].scoped = true;
    let closed = Failure::Invalid("局部的存储开闭状态不允许此操作");
    assert_eq!(replay(&cfg, &[0, 1]), Err(closed.clone()));
    assert_eq!(all_returns(&cfg), Err(closed));
}

#[test]
fn pure_inout_still_blocks_only_paths_that_visit_it_and_the_full_enumeration() {
    let mut cfg = input(vec![
        block([Op::Init(0)], Edge::Branch(1, 2)),
        block([call(1, &[0])], Edge::Return),
        block([], Edge::Return),
    ]);
    cfg.types[0] = TypeClass::PureMoveOnly;
    let opaque = Failure::Unsupported("opaque inout may replace a resource");
    assert_eq!(replay(&cfg, &[0, 2]), Ok(vec![]));
    assert_eq!(verify(&cfg, &[0, 1], &[]), Err(opaque.clone()));
    assert_eq!(all_returns(&cfg), Err(opaque));
}

#[test]
fn complete_path_validation_precedes_selected_inout() {
    let cfg = input(vec![
        block([Op::Init(0), Op::Init(1), Op::Move(1)], Edge::Branch(1, 2)),
        block([call(1, &[0])], Edge::Goto(3)),
        block([], Edge::Return),
        block([], Edge::Return),
    ]);
    let prepared = Replay::new(&cfg).unwrap();
    let expected = [
        event(0, 2, 1, instance(0, 1, 1), Disposition::Move),
        event(1, 0, 0, instance(0, 0, 1), Disposition::Return),
    ];
    assert_eq!(replay(&cfg, &[0, 2]), Ok(expected.to_vec()));
    assert_eq!(verify(&cfg, &[0, 2], &expected), Ok(()));
    let opaque = [0, 1, 3];
    let result = replay(&cfg, &opaque);
    assert_eq!(
        result,
        Err(Failure::Unsupported("opaque inout may replace a resource"))
    );
    assert_eq!(prepared.replay(&opaque), result);
    // 第一个块已发出 Move。即使候选缺失或第一项就错误，也必须走到后续 Inout。
    let opaque_error = result.map(|_| ());
    for candidate in [&[][..], &expected[1..]] {
        assert_eq!(prepared.verify(&opaque, candidate), opaque_error);
        assert_eq!(verify(&cfg, &opaque, candidate), opaque_error);
    }
    for path in [
        &[][..],
        &[1, 3],
        &[0, 1],
        &[0, 1, 2],
        &[0, 1, 3, 2],
        &[0, 1, usize::MAX],
    ] {
        let result = replay(&cfg, path);
        assert!(matches!(result, Err(Failure::Invalid(_))), "{path:?}");
        assert_eq!(prepared.replay(path), result, "{path:?}");
        let path_error = result.map(|_| ());
        assert_eq!(verify(&cfg, path, &[]), path_error, "{path:?}");
        assert_eq!(prepared.verify(path, &[]), path_error, "{path:?}");
    }
    // 失败查询后继续选择安全臂；另一个分支的不透明效果不影响这条路径。
    assert_eq!(prepared.replay(&[0, 2]), Ok(expected.to_vec()));
    assert_eq!(prepared.verify(&[0, 2], &expected), Ok(()));
}

#[test]
fn an_eventless_path_accepts_only_an_empty_candidate() {
    let cfg = input(vec![block([], Edge::Return)]);
    let prepared = Replay::new(&cfg).unwrap();
    let extra = [event(0, 0, 0, instance(0, 0, 1), Disposition::Return)];
    assert_eq!(prepared.verify(&[0], &[]), Ok(()));
    assert_eq!(
        prepared.verify(&[0], &extra),
        Err(Failure::Invalid(
            "resource trace does not match the selected path"
        ))
    );
}

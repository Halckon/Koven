//! 拥有槽的整值赋值：只析构目标中剩余的实例并沿用右值身份，覆盖自赋值、条件赋值与右值不可用。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::trace::{self, Disposition, Event, Instance};
use lang_frontend_kernel::cleanup::{self, Action, FlagWrite, ResourceId};
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::{graph, ownership};

const SITE: Span = Span { start: 2, end: 10 };
const RHS: Span = Span { start: 7, end: 9 };

fn assign(from: usize, to: usize) -> Op {
    Op::ReplaceFrom {
        source: Argument {
            local: from,
            span: RHS,
            field: None,
            element: None,
            receiver: false,
            name: None,
        },
        to,
    }
}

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
        source_len: 12,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                mutable: true,
                scoped: false,
                root: Root::Owned
            };
            2
        ],
        callees: vec![],
        entry: 0,
        blocks,
    }
}

fn site(block: usize, init_index: usize) -> ResourceId {
    ResourceId { block, init_index }
}

fn event(
    step: usize,
    statement: usize,
    owner: usize,
    site: ResourceId,
    occurrence: usize,
    disposition: Disposition,
) -> Event {
    Event {
        step,
        statement,
        owner,
        instance: Instance { site, occurrence },
        disposition,
    }
}

#[test]
fn assignment_drops_only_the_remaining_target_and_returns_the_rhs_identity() {
    use Disposition::{Overwrite, Return};
    let mut cfg = input(vec![
        block([Op::Init(0), Op::Init(1)], Edge::Branch(1, 2)),
        block([Op::Move(1)], Edge::Goto(2)),
        block([assign(0, 1)], Edge::Return),
    ]);
    cfg.locals[0].mutable = false;
    let rhs = site(0, 0);
    let old = site(0, 1);
    assert_eq!(
        trace::replay(&cfg, &[0, 2]).unwrap(),
        [
            event(1, 0, 1, old, 1, Overwrite),
            event(1, 1, 1, rhs, 1, Return),
        ]
    );
    assert_eq!(
        trace::replay(&cfg, &[0, 1, 2]).unwrap(),
        [
            event(1, 0, 1, old, 1, Disposition::Move),
            event(2, 1, 1, rhs, 1, Return),
        ]
    );
    let checked = ownership::analyze(graph::validate(cfg).unwrap()).unwrap();
    let flags = cleanup::return_flags(&checked).unwrap();
    assert_eq!(flags.overwrites.len(), 1);
    let overwrite = &flags.overwrites[&(2, 0)];
    assert!(!overwrite.always_owned);
    assert_eq!(overwrite.origins.iter().copied().collect::<Vec<_>>(), [old]);
    assert_eq!(
        flags.writes[&2],
        [FlagWrite {
            statement: 0,
            owner: 1,
            owned: true
        }]
    );
    assert_eq!(
        cleanup::uniform_returns(&checked).unwrap()[&2],
        [Action {
            owner: 1,
            resource: rhs
        }]
    );
}

#[test]
fn self_assignment_keeps_the_original_instance_and_never_drops_it_at_the_assignment() {
    let cfg = input(vec![block([Op::Init(0), assign(0, 0)], Edge::Return)]);
    assert_eq!(
        trace::replay(&cfg, &[0]).unwrap(),
        [event(0, 2, 0, site(0, 0), 1, Disposition::Return)]
    );
    let checked = ownership::analyze(graph::validate(cfg).unwrap()).unwrap();
    assert!(
        cleanup::return_flags(&checked)
            .unwrap()
            .overwrites
            .is_empty()
    );
}

#[test]
fn a_conditional_assignment_clears_the_rhs_flag_and_sets_the_target_flag() {
    let cfg = input(vec![
        block([Op::Init(0)], Edge::Branch(1, 2)),
        block([assign(0, 0), assign(0, 1)], Edge::Goto(2)),
        block([], Edge::Return),
    ]);
    let checked = ownership::analyze(graph::validate(cfg).unwrap()).unwrap();
    let flags = cleanup::return_flags(&checked).unwrap();
    assert_eq!(
        flags.writes[&1],
        [
            FlagWrite {
                statement: 1,
                owner: 0,
                owned: false
            },
            FlagWrite {
                statement: 1,
                owner: 1,
                owned: true
            },
        ]
    );
    assert!(flags.overwrites.is_empty());
    let exits = cleanup::plan(&checked).unwrap();
    for (path, owner) in [(vec![0, 1, 2], 1), (vec![0, 2], 0)] {
        assert_eq!(
            exits[&path],
            [Action {
                owner,
                resource: site(0, 0)
            }]
        );
    }
}

#[test]
fn each_scoped_loop_rhs_moves_to_the_root_without_being_dropped_at_storage_dead() {
    let mut cfg = input(vec![
        block([], Edge::Goto(1)),
        block(
            [
                Op::StorageLive(0),
                Op::Init(0),
                assign(0, 1),
                Op::StorageDead(0),
            ],
            Edge::Branch(1, 2),
        ),
        block([], Edge::Return),
    ]);
    cfg.locals[0].scoped = true;
    assert_eq!(
        trace::replay(&cfg, &[0, 1, 1, 2]).unwrap(),
        [
            event(2, 2, 1, site(1, 1), 1, Disposition::Overwrite),
            event(3, 0, 1, site(1, 1), 2, Disposition::Return),
        ]
    );
}

fn check_both(cfg: Input, expected: Failure) {
    assert_eq!(ownership::check_flow(cfg.clone()).unwrap_err(), expected);
    assert_eq!(
        ownership::analyze(graph::validate(cfg).unwrap()).unwrap_err(),
        expected
    );
}

#[test]
fn an_unavailable_rhs_points_to_the_operand_even_in_a_self_assignment() {
    for to in [0, 1] {
        let cfg = input(vec![
            block([], Edge::Branch(1, 2)),
            block([Op::Init(0)], Edge::Goto(2)),
            block([assign(0, to)], Edge::Return),
        ]);
        check_both(
            cfg,
            Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 0,
                span: RHS,
                conflict: None,
            },
        );
    }
}

#[test]
fn failed_rhs_keeps_the_old_target_and_does_not_make_an_empty_target_available() {
    let cfg = input(vec![block(
        [Op::Init(1), assign(0, 1), Op::Init(1)],
        Edge::Return,
    )]);
    assert!(matches!(
        ownership::check_flow(cfg.clone()),
        Err(Failure::Invalid(_))
    ));
    assert!(matches!(
        ownership::analyze(graph::validate(cfg).unwrap()),
        Err(Failure::Invalid(_))
    ));
    for edge in [Edge::Goto(2), Edge::Branch(1, 2)] {
        let cfg = input(vec![
            block([], edge),
            block([Op::Init(0)], Edge::Goto(2)),
            block([assign(0, 1), Op::Move(1)], Edge::Return),
        ]);
        // 后执行的读取有更早的源码位置，用它验证失败分支保留了原先的空目标。
        check_both(
            cfg,
            Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 1,
                span: SITE,
                conflict: None,
            },
        );
    }
}

#[test]
fn assignment_requires_existing_type_matched_mutable_target_and_rhs_span_even_off_path() {
    let base = input(vec![
        block([], Edge::Return),
        block([assign(0, 1)], Edge::Return),
    ]);
    let invalid = |cfg: Input| {
        assert!(matches!(
            ownership::check_flow(cfg.clone()),
            Err(Failure::Invalid(_))
        ));
        assert!(matches!(graph::validate(cfg), Err(Failure::Invalid(_))));
    };
    let mut cfg = base.clone();
    cfg.locals[1].mutable = false;
    invalid(cfg);
    let mut cfg = base.clone();
    cfg.types.push(TypeClass::LexicalResource);
    cfg.locals[1].ty = 1;
    invalid(cfg);
    for (from, to, start, end) in [
        (2, 1, 7, 9),
        (0, 2, 7, 9),
        (0, 1, 1, 3),
        (0, 1, 8, 11),
        (0, 1, 7, 7),
        (0, 1, 8, 7),
    ] {
        let mut cfg = base.clone();
        cfg.blocks[1].statements[0].op = Op::ReplaceFrom {
            source: Argument {
                local: from,
                span: Span { start, end },
                field: None,
                element: None,
                receiver: false,
                name: None,
            },
            to,
        };
        invalid(cfg);
    }
}

#[test]
fn every_operand_requires_open_storage() {
    for closed in [0, 1] {
        let mut cfg = input(vec![block([assign(0, 1)], Edge::Return)]);
        cfg.locals[closed].scoped = true;
        assert!(matches!(
            ownership::check_flow(cfg),
            Err(Failure::Invalid(_))
        ));
    }
}

fn exclusive_owners_before_assignment() -> Input {
    input(vec![
        block([Op::Init(1)], Edge::Goto(1)),
        block([Op::Move(1)], Edge::Branch(2, 3)),
        block([Op::ReplaceFresh(0)], Edge::Goto(4)),
        block([Op::ReplaceFresh(1)], Edge::Goto(4)),
        block([assign(0, 1)], Edge::Goto(5)),
        block([Op::Move(1)], Edge::Return),
    ])
}

#[test]
fn prior_move_tracks_the_rhs_and_only_replaces_the_targets_old_cause_on_success() {
    use Op::{Init, Move};
    let early = Span { start: 0, end: 1 };
    for (ops, expected) in [
        (vec![Init(0), assign(0, 1), Move(0)], Some(RHS)),
        (vec![Init(0), Move(0), assign(0, 0)], Some(early)),
        (vec![Init(0), assign(0, 0), Move(0), Move(0)], Some(SITE)),
        (
            vec![Init(1), Move(1), Init(0), assign(0, 1), Move(1), Move(1)],
            Some(SITE),
        ),
        // RHS 已移出，有值的目标仍可消费；目标也为空则共有两个失败点。
        (
            vec![Init(0), Move(0), Init(1), assign(0, 1), Move(1)],
            Some(early),
        ),
        (vec![Init(0), Move(0), assign(0, 1), Move(1)], None),
    ] {
        let mut cfg = input(vec![block(ops, Edge::Return)]);
        if matches!(cfg.blocks[0].statements[1].op, Move(_)) {
            cfg.blocks[0].statements[1].span = early;
        }
        assert_eq!(ownership::unique_prior_move(&cfg), Ok(expected), "{cfg:?}");
    }
}

#[test]
fn prior_move_distinguishes_two_assignment_sites_with_identical_rhs_spans() {
    let cfg = input(vec![
        block([Op::Init(0)], Edge::Branch(1, 2)),
        block([assign(0, 1)], Edge::Goto(3)),
        block([assign(0, 1)], Edge::Goto(3)),
        block([Op::Move(0)], Edge::Return),
    ]);
    assert_eq!(ownership::unique_prior_move(&cfg), Ok(None));
}

#[test]
fn exclusive_owners_keep_the_target_available_on_success_and_on_rhs_failure() {
    let expected = Failure::Reject {
        code: "MOVE_UNAVAILABLE",
        local: 0,
        span: RHS,
        conflict: None,
    };
    let mut cfg = exclusive_owners_before_assignment();
    // 失败路径上 RHS 从未持值。另一臂的成功移交不能作为其来源。
    assert_eq!(ownership::unique_prior_move(&cfg), Ok(None));
    assert_eq!(trace::all_returns(&cfg).unwrap_err(), expected);
    check_both(cfg.clone(), expected.clone());
    cfg.blocks[4].edge = Edge::Branch(1, 5);
    assert_eq!(ownership::check_flow(cfg), Err(expected));
}

// 块 4 有三个具体入口，其中两个入口的同一 RHS 均由块 0 的 Move 移空。
// 块 4 恢复标记槽后，块 5 只保留一个入口，全图正好八个 (块, 状态)。
fn repeated_assignment_failure() -> Input {
    let mut cfg = input(vec![
        block([Op::Init(0), Op::Move(0)], Edge::Branch(1, 2)),
        block([Op::ReplaceFresh(0)], Edge::Goto(4)),
        block([Op::ReplaceFresh(1)], Edge::Branch(3, 4)),
        block([Op::ReplaceFresh(2)], Edge::Goto(4)),
        block(
            [assign(0, 1), Op::Move(1), Op::ReplaceFresh(2)],
            Edge::Goto(5),
        ),
        block([], Edge::Return),
    ]);
    cfg.locals.push(cfg.locals[0].clone());
    cfg
}

#[test]
fn correlated_prior_moves_distinguish_repeated_observations_from_distinct_failure_sites() {
    let mut cfg = repeated_assignment_failure();
    assert_eq!(ownership::unique_prior_move(&cfg), Ok(Some(SITE)));
    // 同一块两条语句的 RHS 共用区间，失败时也拥有相同的先前消费点。
    cfg.blocks[4].statements.insert(
        0,
        Statement {
            op: assign(0, 0),
            span: SITE,
        },
    );
    assert_eq!(ownership::unique_prior_move(&cfg), Ok(None));

    // 不同块有相同的首条赋值；两个失败也都可指回块 0 的同一 Move。
    let cfg = input(vec![
        block([Op::Init(0), Op::Move(0)], Edge::Branch(1, 2)),
        block([Op::ReplaceFresh(0)], Edge::Branch(3, 4)),
        block([Op::ReplaceFresh(1)], Edge::Branch(3, 4)),
        block([assign(0, 1)], Edge::Return),
        block([assign(0, 1)], Edge::Return),
    ]);
    assert_eq!(ownership::unique_prior_move(&cfg), Ok(None));
}

#[test]
fn one_correlated_failure_with_two_prior_move_sites_has_no_unique_cause() {
    let cfg = input(vec![
        block([Op::Init(0)], Edge::Branch(1, 2)),
        block([], Edge::Branch(3, 4)),
        block([], Edge::Goto(5)),
        block([Op::Move(0), Op::Init(1)], Edge::Goto(5)),
        block([Op::Move(0), Op::Init(1)], Edge::Goto(5)),
        block([assign(0, 1)], Edge::Return),
    ]);
    assert_eq!(ownership::unique_prior_move(&cfg), Ok(None));
}

#[test]
fn correlated_prior_move_checks_the_full_budget_and_preserves_invalid_initialization_priority() {
    let mut cfg = repeated_assignment_failure();
    cfg.locals.resize(512, cfg.locals[0].clone());
    assert_eq!(ownership::unique_prior_move(&cfg), Ok(Some(SITE)));
    cfg.locals.push(cfg.locals[0].clone());
    assert!(matches!(
        ownership::unique_prior_move(&cfg),
        Err(Failure::Unsupported(_))
    ));
    // 即使已在块 4 收到两个不同失败，仍须访问超预算的块 5。
    cfg.blocks[4].statements.insert(
        0,
        Statement {
            op: assign(0, 0),
            span: SITE,
        },
    );
    assert!(matches!(
        ownership::unique_prior_move(&cfg),
        Err(Failure::Unsupported(_))
    ));
    cfg.blocks[5] = block([Op::Init(2)], Edge::Return);
    assert!(matches!(
        ownership::unique_prior_move(&cfg),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn a_witness_with_both_slots_empty_still_reports_the_earlier_target_read() {
    let mut cfg = exclusive_owners_before_assignment();
    cfg.blocks.push(block([Op::Move(1)], Edge::Goto(4)));
    cfg.blocks[3].edge = Edge::Branch(4, 6);
    check_both(
        cfg,
        Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 1,
            span: SITE,
            conflict: None,
        },
    );
}

#[test]
fn only_ambiguous_recovery_consumes_the_witness_budget() {
    let mut cfg = exclusive_owners_before_assignment();
    cfg.locals.resize(1024, cfg.locals[0].clone());
    assert!(matches!(
        ownership::check_flow(cfg.clone()),
        Err(Failure::Unsupported(_))
    ));
    assert!(matches!(
        ownership::analyze(graph::validate(cfg.clone()).unwrap()),
        Err(Failure::Unsupported(_))
    ));

    // 无需联合见证就可证明重复初始化，即使精确恢复的预算不足也应返回 Invalid。
    cfg.blocks[5] = block([Op::Init(1)], Edge::Return);
    assert!(matches!(
        ownership::check_flow(cfg.clone()),
        Err(Failure::Invalid(_))
    ));
    assert!(matches!(
        ownership::analyze(graph::validate(cfg.clone()).unwrap()),
        Err(Failure::Invalid(_))
    ));

    // 单槽状态已足够：两条路径都提供 RHS，保留正常图使用的三态分析成本。
    cfg.blocks[3] = block([Op::ReplaceFresh(0)], Edge::Goto(4));
    cfg.blocks[5] = block([Op::Move(1)], Edge::Return);
    assert_eq!(ownership::check_flow(cfg.clone()), Ok(()));
    assert!(ownership::analyze(graph::validate(cfg).unwrap()).is_ok());
}

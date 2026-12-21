//! 词法槽的析构时机：每轮在回边前按当前 owner 析构，覆盖条件初始化、移交与 Own 形参入口。
#[path = "fixtures/scoped_loop.rs"]
mod scoped_loop;

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::ResourceId;
use lang_frontend_kernel::cleanup::trace::{self, Disposition, Event, Instance};
use lang_frontend_kernel::input::{Argument, Edge, Mode, Op, Parameter, Statement};
use scoped_loop::{SITE, block, loop_input, path};

#[test]
fn each_iteration_drops_at_the_current_owner_before_the_backedge() {
    let cfg = loop_input();
    let prepared = trace::Replay::new(&cfg).unwrap();
    for rounds in [2, 0, 1, 2] {
        let path = path(rounds);
        let expected: Vec<_> = (1..=rounds)
            .map(|round| Event {
                step: round * 2 - 1,
                statement: 4,
                owner: 1,
                instance: Instance {
                    site: ResourceId {
                        block: 1,
                        init_index: 1,
                    },
                    occurrence: round,
                },
                disposition: Disposition::StorageDead,
            })
            .collect();
        assert_eq!(trace::replay(&cfg, &path), Ok(expected.clone()));
        assert_eq!(prepared.replay(&path).unwrap(), expected);
        assert_eq!(prepared.verify(&path, &expected), Ok(()));
        assert_eq!(trace::verify(&cfg, &path, &expected), Ok(()));
        if rounds == 2 {
            let mut previous_iteration = expected;
            previous_iteration[1].instance = previous_iteration[0].instance;
            assert!(matches!(
                prepared.verify(&path, &previous_iteration),
                Err(Failure::Invalid(_))
            ));
        }
    }
}

#[test]
fn handing_the_transferred_instance_to_an_own_parameter_leaves_neither_slot_to_drop() {
    let mut cfg = loop_input();
    cfg.callees.push(vec![Parameter {
        ty: 0,
        mode: Mode::Own,
    }]);
    cfg.blocks[1].statements.insert(
        4,
        Statement {
            op: Op::CallUnit {
                reserved_receiver: false,
                callee: 0,
                arguments: vec![Argument {
                    local: 1,
                    span: SITE,
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
                }],
            },
            span: SITE,
        },
    );
    let expected = [Event {
        step: 1,
        statement: 4,
        owner: 1,
        instance: Instance {
            site: ResourceId {
                block: 1,
                init_index: 1,
            },
            occurrence: 1,
        },
        disposition: Disposition::Own { argument: 0 },
    }];
    assert_eq!(trace::replay(&cfg, &path(1)).unwrap(), expected);
}

#[test]
fn conditional_initialization_drops_only_the_instance_on_the_initialized_arm() {
    let mut cfg = loop_input();
    cfg.blocks = vec![
        block([Op::StorageLive(0)], Edge::Branch(1, 2)),
        block([Op::Init(0)], Edge::Goto(2)),
        block([Op::StorageDead(0)], Edge::Return),
    ];
    let expected = [Event {
        step: 2,
        statement: 0,
        owner: 0,
        instance: Instance {
            site: ResourceId {
                block: 1,
                init_index: 0,
            },
            occurrence: 1,
        },
        disposition: Disposition::StorageDead,
    }];
    assert_eq!(trace::replay(&cfg, &[0, 2]), Ok(vec![]));
    assert_eq!(trace::replay(&cfg, &[0, 1, 2]).unwrap(), expected);
}

#[test]
fn an_own_formal_preserves_the_actual_instance_on_each_loop_entry() {
    let mut cfg = loop_input();
    let original = cfg.clone();
    cfg.blocks[1].statements[3].op = Op::BindOwn { from: 0, to: 1 };
    for rounds in [0, 1, 3] {
        let path = path(rounds);
        assert_eq!(
            trace::replay(&cfg, &path).unwrap(),
            trace::replay(&original, &path).unwrap()
        );
    }
}

#[test]
fn pure_moves_through_transfers_and_own_formals_need_no_resource_instance() {
    let mut cfg = loop_input();
    cfg.types[0] = lang_frontend_kernel::input::TypeClass::PureMoveOnly;
    assert_eq!(trace::replay(&cfg, &path(2)), Ok(vec![]));
    cfg.blocks[1].statements[3].op = Op::BindOwn { from: 0, to: 1 };
    assert_eq!(trace::replay(&cfg, &path(2)), Ok(vec![]));
}

#[test]
fn a_callee_can_enter_only_after_the_actual_argument_is_available() {
    use lang_frontend_kernel::{input::Span, ownership};
    let actual = Span { start: 20, end: 21 };
    let mut cfg = loop_input();
    cfg.source_len = 22;
    cfg.locals[0].scoped = false;
    cfg.blocks = vec![
        block([], Edge::Branch(1, 2)),
        block([Op::Init(0)], Edge::Goto(3)),
        block([], Edge::Goto(3)),
        block(
            [
                Op::StorageLive(1),
                Op::BindOwn { from: 0, to: 1 },
                Op::Move(1),
                Op::StorageDead(1),
            ],
            Edge::Return,
        ),
    ];
    cfg.blocks[3].statements[1].span = actual;
    // 被调体的源码 span 在前。调用者的来源在合流后只可能存在，绑定必须先拒绝。
    let error = Failure::Reject {
        code: "MOVE_UNAVAILABLE",
        local: 0,
        span: actual,
        conflict: None,
    };
    assert_eq!(trace::all_returns(&cfg).unwrap_err(), error);
    // 失败恢复为形参提供的可用状态不能作为先前移动的证据。
    assert_eq!(ownership::unique_prior_move(&cfg), Ok(None));
    assert_eq!(ownership::check_flow(cfg).unwrap_err(), error);
}

#[test]
fn a_repeated_binding_only_consumes_the_actual_on_success() {
    use lang_frontend_kernel::{input::Span, ownership};
    let binding = Span { start: 2, end: 3 };
    let mut cfg = loop_input();
    cfg.source_len = binding.end;
    cfg.locals[0].scoped = false;
    cfg.blocks = vec![
        block([Op::Init(0)], Edge::Goto(1)),
        block(
            [
                Op::StorageLive(1),
                Op::BindOwn { from: 0, to: 1 },
                Op::Move(1),
                Op::StorageDead(1),
            ],
            Edge::Branch(1, 2),
        ),
        block([], Edge::Return),
    ];
    cfg.blocks[1].statements[1].span = binding;
    assert_eq!(ownership::unique_prior_move(&cfg), Ok(Some(binding)));

    // 首轮就绑定失败时，恢复后沿回边再进入不能增加一个消费来源。
    cfg.blocks[0] = block([Op::Init(0), Op::Move(0)], Edge::Goto(1));
    assert_eq!(ownership::unique_prior_move(&cfg), Ok(Some(SITE)));

    // 形参也重复消费时已有两个失败点。去掉回边并恢复实参后只剩形参失败。
    cfg.blocks[1].statements.insert(
        3,
        Statement {
            op: Op::Move(1),
            span: Span { start: 1, end: 2 },
        },
    );
    assert_eq!(ownership::unique_prior_move(&cfg), Ok(None));
    cfg.blocks[0] = block([Op::Init(0)], Edge::Goto(1));
    cfg.blocks[1].edge = Edge::Goto(2);
    assert_eq!(ownership::unique_prior_move(&cfg), Ok(Some(SITE)));
}

#[test]
fn an_own_formal_requires_a_freshly_opened_immutable_slot() {
    use lang_frontend_kernel::ownership;
    let mut mutable = loop_input();
    mutable.blocks[1].statements[3].op = Op::BindOwn { from: 0, to: 1 };
    let mut late = mutable.clone();
    late.blocks[1].statements.swap(1, 2);
    mutable.locals[1].mutable = true;
    for cfg in [mutable, late] {
        assert!(matches!(
            ownership::unique_prior_move(&cfg),
            Err(Failure::Invalid(_))
        ));
        assert!(matches!(
            ownership::check_flow(cfg),
            Err(Failure::Invalid(_))
        ));
    }
}

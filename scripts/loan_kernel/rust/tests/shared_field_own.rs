//! 一级共享字段与 Own 整值同时出现时，保留字段类型与两个根的可用性。
use lang_frontend_kernel::{
    Failure,
    cleanup::{
        self, Action, FlagWrite, ResourceId,
        trace::{
            self,
            Disposition::{Own, Return},
        },
    },
    field_values, graph,
    input::{
        Argument, Block, Edge, Field, Input, Local, Mode, Op, Parameter, Root, Span, Statement,
        TypeClass,
    },
    ownership::{analyze, check_flow, unique_prior_move},
};

const AFTER: &str = include_str!("../../differential_cases/move-after-field-borrow-call.ko");
const DURING: &str = include_str!("../../differential_cases/move-during-field-borrow-call.ko");

fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn site(source: &str, text: &str) -> Span {
    let at = source.find(text).unwrap();
    span(at, at + text.len())
}

fn fixture(same_owner: bool) -> Input {
    let (source, own, own_id, returned) = if same_owner {
        (DURING, "original", 0, "unrelated")
    } else {
        (AFTER, "unrelated", 1, "original")
    };
    call_input(source, (own, own_id), (returned, 1 - own_id))
}

fn call_input(
    source: &str,
    (own, own_id): (&str, usize),
    (returned, returned_id): (&str, usize),
) -> Input {
    let init = |owner, text| Statement {
        op: Op::Init(owner),
        span: site(source, text),
    };
    let call = site(source, &format!("inspect(original.id, {own})"));
    let return_stmt = site(source, &format!("return {returned}"));
    let field: field_values::Field = Field {
        owner: 0,
        ty: 1,
        span: site(source, "id"),
    };
    let call = Statement {
        op: Op::CallSharedFieldOwn {
            callee: 0,
            arguments: [
                Argument {
                    local: 0,
                    span: site(source, "original.id"),
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
                },
                Argument {
                    local: own_id,
                    span: span(call.end - 1 - own.len(), call.end - 1),
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
                },
            ],
            field,
        },
        span: call,
    };
    Input {
        source_len: source.len(),
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        locals: vec![
            Local {
                ty: 0,
                mutable: false,
                scoped: false,
                root: Root::Owned
            };
            2
        ],
        callees: vec![vec![
            Parameter {
                ty: 1,
                mode: Mode::Shared,
            },
            Parameter {
                ty: 0,
                mode: Mode::Own,
            },
        ]],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                init(0, "val original = Resource(1)"),
                init(1, "val unrelated = Resource(2)"),
                call,
                Statement {
                    op: Op::Move(returned_id),
                    span: span(return_stmt.end - returned.len(), return_stmt.end),
                },
            ],
            edge: Edge::Return,
            span: return_stmt,
        }],
    }
}

#[test]
fn a_field_loan_blocks_its_root_during_the_call_and_ends_before_the_return() {
    assert_eq!(unique_prior_move(&fixture(false)), Ok(None));
    assert_eq!(unique_prior_move(&fixture(true)), Ok(None));
    assert_eq!(check_flow(fixture(false)), Ok(()));
    assert_eq!(
        check_flow(fixture(true)),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: span(207, 215),
            conflict: Some(span(194, 205)),
        })
    );
    let mut cfg = fixture(false);
    let source = AFTER.replace("return original", "return unrelated");
    let ret = site(&source, "return unrelated");
    let primary = span(ret.end - "unrelated".len(), ret.end);
    cfg.source_len = source.len();
    cfg.blocks[0].span = ret;
    cfg.blocks[0].statements[3] = Statement {
        op: Op::Move(1),
        span: primary,
    };
    let argument_start = source.find(", unrelated)").unwrap() + ", ".len();
    assert_eq!(
        unique_prior_move(&cfg),
        Ok(Some(span(
            argument_start,
            argument_start + "unrelated".len()
        )))
    );
    assert_eq!(
        check_flow(cfg),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 1,
            span: primary,
            conflict: None,
        })
    );
}

#[test]
fn an_unavailable_field_read_traces_the_root_move_only_when_it_is_the_only_failure() {
    let base = AFTER.replace("    inspect(", "    val saved = original\n    inspect(");
    let saved = site(&base, "val saved = original");
    let before = span(saved.end - "original".len(), saved.end);
    for (returned, local, expected) in [("saved", 2, Some(before)), ("original", 0, None)] {
        let source = base.replace("return original", &format!("return {returned}"));
        let mut cfg = call_input(&source, ("unrelated", 1), (returned, local));
        cfg.locals.push(cfg.locals[0].clone());
        cfg.blocks[0].statements.insert(
            2,
            Statement {
                op: Op::Transfer { from: 0, to: 2 },
                span: before,
            },
        );
        assert_eq!(unique_prior_move(&cfg), Ok(expected));
        assert_eq!(
            check_flow(cfg),
            Err(Failure::Reject {
                code: "LOAN_UNAVAILABLE",
                local: 0,
                span: site(&source, "original.id"),
                conflict: None,
            })
        );
    }
}

#[test]
fn an_unavailable_owned_argument_points_back_to_the_move_before_the_call() {
    let mut cfg = fixture(false);
    let before = span(180, 189);
    cfg.blocks[0].statements.insert(
        2,
        Statement {
            op: Op::Move(1),
            span: before,
        },
    );
    assert_eq!(unique_prior_move(&cfg), Ok(Some(before)));
}

#[test]
fn a_direct_argument_with_the_same_root_still_requires_the_exact_parameter_type() {
    let mut cfg = fixture(false);
    let call = &mut cfg.blocks[0].statements[2].op;
    let Op::CallSharedFieldOwn {
        callee, arguments, ..
    } = call
    else {
        unreachable!()
    };
    *call = Op::CallUnit {
        reserved_receiver: false,
        callee: *callee,
        arguments: arguments.to_vec(),
    };
    assert!(matches!(check_flow(cfg), Err(Failure::Invalid(_))));
}

#[test]
fn the_field_and_both_arguments_must_correspond_to_the_selected_declarations() {
    fn invalid(edit: impl FnOnce(&mut Field, &mut [Argument; 2], &mut [Parameter])) {
        let mut cfg = fixture(false);
        cfg.types.push(TypeClass::PureMoveOnly); // 2 与 0 能力相同但名义身份不同。
        let Op::CallSharedFieldOwn {
            field, arguments, ..
        } = &mut cfg.blocks[0].statements[2].op
        else {
            unreachable!()
        };
        edit(field, arguments, &mut cfg.callees[0]);
        assert!(matches!(check_flow(cfg), Err(Failure::Invalid(_))));
    }
    invalid(|f, _, _| f.owner = 2);
    invalid(|f, _, _| f.ty = 2);
    invalid(|_, _, p| p[1].ty = 2);
    invalid(|_, _, p| p[0].mode = Mode::Own);
    invalid(|_, _, p| p[1].mode = Mode::Shared);
    invalid(|_, a, _| a.swap(0, 1));
    invalid(|_, a, _| a[0].span.end = a[0].span.start);
    invalid(|_, a, _| a[1].span.start = a[0].span.end - 1);
    invalid(|_, a, _| a[1].span.end += 2);
    invalid(|_, a, _| a[0].local = usize::MAX);
    invalid(|f, _, _| f.span.end = f.span.start);
    invalid(|f, _, _| f.span.end = usize::MAX);
}

#[test]
fn only_a_resolved_copyable_field_has_this_flow_contract() {
    for class in [
        TypeClass::Unknown,
        TypeClass::Error,
        TypeClass::LexicalResource,
        TypeClass::PureMoveOnly,
    ] {
        let mut cfg = fixture(false);
        cfg.types[1] = class;
        cfg.types[0] = TypeClass::LexicalResource;
        assert!(matches!(
            trace::Replay::new(&cfg),
            Err(Failure::Unsupported(_))
        ));
        assert!(
            matches!(check_flow(cfg), Err(Failure::Unsupported(_))),
            "{class:?}"
        );
    }
}

#[test]
fn invalid_field_structure_is_checked_even_off_path_and_before_cleanup_eligibility() {
    let mut cfg = fixture(false);
    // 纯 MoveOnly 根可以回放空轨迹，返回清理计划仍只接受词法资源。
    assert_eq!(check_flow(cfg.clone()), Ok(()));
    assert!(matches!(
        graph::validate(cfg.clone()),
        Err(Failure::Unsupported(_))
    ));
    assert_eq!(trace::replay(&cfg, &[0]), Ok(vec![]));
    assert_eq!(trace::all_returns(&cfg), Ok([(vec![0], vec![])].into()));
    // 字段能力超出范围时，不可达坏声明仍应优先报结构错误。
    cfg.types[1] = TypeClass::Unknown;
    let mut dead = cfg.blocks[0].clone();
    let Op::CallSharedFieldOwn { field, .. } = &mut dead.statements[2].op else {
        unreachable!()
    };
    field.owner = usize::MAX;
    cfg.blocks.push(dead);
    assert!(matches!(check_flow(cfg.clone()), Err(Failure::Invalid(_))));
    assert!(matches!(trace::Replay::new(&cfg), Err(Failure::Invalid(_))));
}

#[test]
fn a_field_read_needs_its_root_on_later_loop_iterations() {
    let mut cfg = fixture(false);
    let mut loop_body = cfg.blocks[0].clone();
    cfg.blocks[0].statements.truncate(2);
    cfg.blocks[0].edge = Edge::Goto(1);
    loop_body.statements.drain(..2);
    // 本轮返回位置的 Move(0) 消费字段的 owner；只给另一个根补值后走回边。
    loop_body
        .statements
        .push(cfg.blocks[0].statements[1].clone());
    loop_body.edge = Edge::Branch(1, 2);
    cfg.blocks.extend([
        loop_body,
        Block {
            statements: vec![],
            edge: Edge::Return,
            span: span(0, 0),
        },
    ]);
    assert_eq!(
        check_flow(cfg),
        Err(Failure::Reject {
            code: "LOAN_UNAVAILABLE",
            local: 0,
            span: span(194, 205),
            conflict: None,
        })
    );
}

#[test]
fn unreachable_field_calls_only_contribute_structure_to_the_selected_flow_and_cleanup() {
    let mut cfg = fixture(false);
    cfg.types[0] = TypeClass::LexicalResource;
    let dead = cfg.blocks[0].clone();
    cfg.blocks[0].statements.clear();
    cfg.blocks.push(dead);
    assert_eq!(check_flow(cfg.clone()), Ok(()));
    let checked = analyze(graph::validate(cfg.clone()).unwrap()).unwrap();
    assert_eq!(cleanup::plan(&checked), Ok([(vec![0], vec![])].into()));
    assert_eq!(trace::replay(&cfg, &[0]), Ok(vec![]));
    assert_eq!(trace::all_returns(&cfg), Ok([(vec![0], vec![])].into()));

    // 类型索引存在但不可达字段的能力未知。只有破坏绑定的结构时才能污染入口。
    cfg.types[1] = TypeClass::Unknown;
    assert_eq!(check_flow(cfg.clone()), Ok(()));
    let Op::CallSharedFieldOwn { field, .. } = &mut cfg.blocks[1].statements[2].op else {
        unreachable!()
    };
    field.ty = usize::MAX;
    assert!(matches!(check_flow(cfg.clone()), Err(Failure::Invalid(_))));
    assert!(matches!(
        graph::validate(cfg.clone()),
        Err(Failure::Invalid(_))
    ));
    assert!(matches!(trace::Replay::new(&cfg), Err(Failure::Invalid(_))));
}

// 只复用已解析的调用形状和区间。两根改用词法资源，去掉示例末尾的显式移出。
fn lexical_call(same_owner: bool) -> Input {
    let mut cfg = fixture(same_owner);
    cfg.types[0] = TypeClass::LexicalResource;
    cfg.blocks[0].statements.truncate(3);
    cfg
}

#[test]
fn moving_before_the_field_read_rejects_the_read_of_the_empty_root() {
    let mut cfg = lexical_call(true);
    own_first(&mut cfg);
    let error = Failure::Reject {
        code: "LOAN_UNAVAILABLE",
        local: 0,
        span: span(204, 215),
        conflict: None,
    };
    assert_eq!(unique_prior_move(&cfg), Ok(Some(span(194, 202))));
    assert_eq!(check_flow(cfg.clone()), Err(error.clone()));
    assert_eq!(trace::all_returns(&cfg), Err(error));
}

// 对调形参和实参，保留各值的字节长度和中间的逗号空格。
fn own_first(cfg: &mut Input) {
    cfg.callees[0].swap(0, 1);
    let Op::CallSharedFieldOwn { arguments, .. } = &mut cfg.blocks[0].statements[2].op else {
        unreachable!()
    };
    let [field, own] = *arguments;
    let end = field.span.start + (own.span.end - own.span.start);
    arguments[0] = Argument {
        span: span(field.span.start, end),
        ..own
    };
    arguments[1] = Argument {
        span: span(end + 2, own.span.end),
        ..field
    };
}

#[test]
fn a_later_move_points_to_the_first_operand_even_when_the_field_owner_has_another_type() {
    let mut cfg = fixture(false);
    own_first(&mut cfg);
    cfg.types.push(TypeClass::PureMoveOnly);
    cfg.locals[1].ty = 2;
    cfg.callees[0][0].ty = 2;
    assert_eq!(check_flow(cfg.clone()), Ok(()));
    cfg.blocks[0].statements[3].op = Op::Move(1);
    assert_eq!(unique_prior_move(&cfg), Ok(Some(span(194, 203))));

    let Op::CallSharedFieldOwn { field, .. } = &mut cfg.blocks[0].statements[2].op else {
        unreachable!()
    };
    field.owner = 2;
    assert!(matches!(check_flow(cfg), Err(Failure::Invalid(_))));
}

#[test]
fn reversed_delivery_records_argument_zero_and_leaves_the_field_owner_for_return() {
    let mut cfg = lexical_call(false);
    own_first(&mut cfg);
    let events = trace::all_returns(&cfg).unwrap().remove(&vec![0]).unwrap();
    assert_eq!(
        events
            .iter()
            .map(|e| (e.disposition, e.owner, e.instance.site.init_index))
            .collect::<Vec<_>>(),
        [(Own { argument: 0 }, 1, 1), (Return, 0, 0)]
    );
}

#[test]
fn mixed_field_calls_track_the_lexical_root_on_either_side() {
    use TypeClass::{LexicalResource, PureMoveOnly};
    for (own_first_arg, borrowed, owned, statement, owner, disposition) in [
        (
            false,
            PureMoveOnly,
            LexicalResource,
            2,
            1,
            Own { argument: 1 },
        ),
        (
            true,
            PureMoveOnly,
            LexicalResource,
            2,
            1,
            Own { argument: 0 },
        ),
        (false, LexicalResource, PureMoveOnly, 3, 0, Return),
        (true, LexicalResource, PureMoveOnly, 3, 0, Return),
    ] {
        let mut cfg = lexical_call(false);
        cfg.types[0] = borrowed;
        cfg.types.push(owned);
        cfg.locals[1].ty = 2;
        cfg.callees[0][1].ty = 2;
        if own_first_arg {
            own_first(&mut cfg);
        }
        let expected = vec![trace::Event {
            step: 0,
            statement,
            owner,
            instance: trace::Instance {
                site: ResourceId {
                    block: 0,
                    init_index: owner,
                },
                occurrence: 1,
            },
            disposition,
        }];
        assert_eq!(trace::replay(&cfg, &[0]).unwrap(), expected);
        assert_eq!(trace::all_returns(&cfg), Ok([(vec![0], expected)].into()));
        // 标志计划的词法出口与轨迹一致，未交付的纯移动根单独立即释放。
        let plan = cleanup::dag_flags(&cfg).unwrap();
        let owners = |slots: &[cleanup::OwnerResources]| {
            slots.iter().map(|slot| slot.owner).collect::<Vec<_>>()
        };
        let returned = disposition == Return;
        assert_eq!(
            owners(&plan.returns[&0]),
            if returned { vec![owner] } else { vec![] }
        );
        assert_eq!(
            plan.immediate.returns.get(&0).map(|slots| owners(slots)),
            (!returned).then(|| vec![0])
        );
        assert!(plan.flags.is_empty());
        assert!(matches!(graph::validate(cfg), Err(Failure::Unsupported(_))));
    }
}

#[test]
fn the_field_owner_survives_and_only_the_second_argument_is_delivered() {
    let cfg = lexical_call(false);
    let checked = analyze(graph::validate(cfg.clone()).unwrap()).unwrap();
    let site = |init_index| ResourceId {
        block: 0,
        init_index,
    };
    let remaining = vec![Action {
        owner: 0,
        resource: site(0),
    }];
    assert_eq!(cleanup::plan(&checked).unwrap()[&vec![0]], remaining);
    assert_eq!(cleanup::uniform_returns(&checked).unwrap()[&0], remaining);
    let mut events = trace::all_returns(&cfg).unwrap().remove(&vec![0]).unwrap();
    assert_eq!(
        events
            .iter()
            .map(|e| (e.statement, e.disposition, e.owner, e.instance.site))
            .collect::<Vec<_>>(),
        [
            (2, Own { argument: 1 }, 1, site(1)),
            (3, Return, 0, site(0)),
        ]
    );
    trace::verify(&cfg, &[0], &events).unwrap();
    events[0].disposition = Own { argument: 0 };
    assert!(trace::verify(&cfg, &[0], &events).is_err());

    let conflict = lexical_call(true);
    let error = check_flow(conflict.clone()).unwrap_err();
    assert!(matches!(
        error,
        Failure::Reject {
            code: "LOAN_CONFLICT",
            ..
        }
    ));
    assert_eq!(trace::all_returns(&conflict).unwrap_err(), error);
    assert_eq!(
        analyze(graph::validate(conflict).unwrap()).unwrap_err(),
        error
    );
}

#[test]
fn the_call_clears_only_the_owned_flag_even_when_both_roots_need_flags() {
    let mut cfg = lexical_call(false);
    assert_branch_flags(cfg.clone());
    own_first(&mut cfg);
    assert_branch_flags(cfg);
}

fn assert_branch_flags(mut cfg: Input) {
    let call = cfg.blocks[0].statements.pop().unwrap();
    let other = Statement {
        op: Op::Move(0),
        span: cfg.blocks[0].span,
    };
    let arm = |step| Block {
        statements: vec![step],
        edge: Edge::Goto(3),
        span: span(0, 0),
    };
    cfg.blocks[0].edge = Edge::Branch(1, 2);
    cfg.blocks.extend([
        arm(call),
        arm(other),
        Block {
            statements: vec![],
            edge: Edge::Return,
            span: span(0, 0),
        },
    ]);
    let checked = analyze(graph::validate(cfg).unwrap()).unwrap();
    let flags = cleanup::return_flags(&checked).unwrap();
    assert_eq!(flags.flags, [0, 1].into());
    let write = |statement, owner, owned| FlagWrite {
        statement,
        owner,
        owned,
    };
    assert_eq!(
        flags.writes,
        [
            (0, vec![write(0, 0, true), write(1, 1, true)]),
            (1, vec![write(0, 1, false)]),
            (2, vec![write(0, 0, false)]),
        ]
        .into()
    );
    let action = |owner| Action {
        owner,
        resource: ResourceId {
            block: 0,
            init_index: owner,
        },
    };
    assert_eq!(
        cleanup::plan(&checked).unwrap(),
        [
            (vec![0, 1, 3], vec![action(0)]),
            (vec![0, 2, 3], vec![action(1)]),
        ]
        .into()
    );
}

#[test]
fn each_visit_must_supply_a_new_owned_instance_but_can_borrow_the_same_field() {
    let mut cfg = lexical_call(false);
    let body = cfg.blocks[0].statements.split_off(1);
    cfg.blocks[0].edge = Edge::Goto(1);
    cfg.blocks.extend([
        Block {
            statements: body,
            edge: Edge::Branch(1, 2),
            span: span(0, 0),
        },
        Block {
            statements: vec![],
            edge: Edge::Return,
            span: span(0, 0),
        },
    ]);
    // 显式寿命重复开启时，已交付的槽只关闭存储，不再析构一次。
    let mut scoped = cfg.clone();
    scoped.locals[1].scoped = true;
    let steps = &mut scoped.blocks[1].statements;
    steps.insert(
        0,
        Statement {
            op: Op::StorageLive(1),
            span: span(0, 0),
        },
    );
    steps.push(Statement {
        op: Op::StorageDead(1),
        span: span(0, 0),
    });
    for input in [&cfg, &scoped] {
        let events = trace::replay(input, &[0, 1, 1, 2]).unwrap();
        assert_eq!(
            events
                .iter()
                .map(|e| (e.disposition, e.owner, e.instance.occurrence))
                .collect::<Vec<_>>(),
            [
                (Own { argument: 1 }, 1, 1),
                (Own { argument: 1 }, 1, 2),
                (Return, 0, 1)
            ]
        );
    }

    // 只在入口初始化时，即使指定单轮路径，整图仍须拒绝回边上的重复交付。
    let once = cfg.blocks[1].statements.remove(0);
    cfg.blocks[0].statements.push(once);
    assert!(matches!(
        trace::replay(&cfg, &[0, 1, 2]),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 1,
            ..
        })
    ));
}

// 一臂交付，另一臂保留。共同离域只能在未交付路径析构第二根。
fn scoped_projected_branch() -> Input {
    let mut cfg = lexical_call(false);
    cfg.locals[1].scoped = true;
    let call = cfg.blocks[0].statements.pop().unwrap();
    let init = cfg.blocks[0].statements.pop().unwrap();
    let stmt = |op| Statement {
        op,
        span: span(0, 0),
    };
    let block = |statements, edge| Block {
        statements,
        edge,
        span: span(0, 0),
    };
    cfg.blocks[0].edge = Edge::Goto(1);
    cfg.blocks.extend([
        block(vec![stmt(Op::StorageLive(1)), init], Edge::Branch(2, 3)),
        block(vec![call], Edge::Goto(3)),
        block(vec![stmt(Op::StorageDead(1))], Edge::Goto(4)),
        block(vec![], Edge::Return),
    ]);
    cfg
}

#[test]
fn projected_delivery_guards_the_shared_scope_exit() {
    use cleanup::{OwnerResources, dag_flags};
    let cfg = scoped_projected_branch();
    let plan = dag_flags(&cfg).unwrap();
    let slot = |owner, always_owned, block, init_index| OwnerResources {
        owner,
        always_owned,
        origins: [ResourceId { block, init_index }].into(),
    };
    assert_eq!(plan.returns, [(4, vec![slot(0, true, 0, 0)])].into());
    assert_eq!(plan.storage_ends, [((3, 0), slot(1, false, 1, 1))].into());
    assert!(plan.overwrites.is_empty());
    assert_eq!(plan.flags, [1].into());
    let write = |statement, owned| {
        vec![FlagWrite {
            statement,
            owner: 1,
            owned,
        }]
    };
    assert_eq!(
        plan.writes,
        [
            (1, write(1, true)),
            (2, write(0, false)),
            (3, write(0, false))
        ]
        .into()
    );
    let traces = trace::all_returns(&cfg).unwrap();
    for (path, first) in [
        (vec![0, 1, 2, 3, 4], Own { argument: 1 }),
        (vec![0, 1, 3, 4], trace::Disposition::StorageDead),
    ] {
        let events = &traces[&path];
        assert_eq!(
            events
                .iter()
                .map(|e| (e.disposition, e.owner))
                .collect::<Vec<_>>(),
            [(first, 1), (Return, 0)]
        );
    }
    assert!(matches!(
        graph::validate(cfg.clone()),
        Err(Failure::Unsupported(_))
    ));
    let mut cyclic = cfg;
    cyclic.blocks[3].edge = Edge::Branch(1, 4);
    assert_eq!(
        dag_flags(&cyclic).unwrap_err(),
        Failure::Unsupported("reachable cycle")
    );
}

#[test]
fn projected_dag_keeps_ownership_storage_and_type_checks() {
    use cleanup::dag_flags;
    assert_eq!(
        dag_flags(&lexical_call(true)).unwrap_err(),
        Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: span(207, 215),
            conflict: Some(span(194, 205)),
        }
    );
    let mut cfg = scoped_projected_branch();
    cfg.blocks[1].statements.remove(0);
    assert!(matches!(dag_flags(&cfg), Err(Failure::Invalid(_))));
    let mut cfg = lexical_call(false);
    cfg.types[1] = TypeClass::PureMoveOnly;
    assert!(matches!(dag_flags(&cfg), Err(Failure::Unsupported(_))));
    // 全纯移动的根都已交付或移出，计划为空；可复制局部仍不进入移动分析。
    assert_eq!(
        dag_flags(&fixture(false)),
        Ok(cleanup::FlowFlagPlan {
            returns: [(0, vec![])].into(),
            ..Default::default()
        })
    );
    let mut cfg = fixture(false);
    cfg.types[0] = TypeClass::Copyable;
    assert_eq!(
        dag_flags(&cfg),
        Err(Failure::Unsupported("flow requires move-only locals"))
    );
}

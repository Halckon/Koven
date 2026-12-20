use super::python_replay::verify_flags;
use super::{block, fixture};
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::trace::{Disposition, Event, Instance, all_returns};
use lang_frontend_kernel::cleanup::{
    FlagWrite, FlowFlagPlan, OwnerResources, ResourceId, ReturnFlagPlan, dag_flags, return_flags,
};
use lang_frontend_kernel::input::{Argument, Edge, Input, Mode, Op, Parameter, Span, TypeClass};
use lang_frontend_kernel::{graph, ownership};

fn generate(input: &Input) -> ReturnFlagPlan {
    let checked = ownership::analyze(graph::validate(input.clone()).unwrap()).unwrap();
    return_flags(&checked).unwrap()
}

#[test]
fn a_conditional_replacement_needs_both_the_call_clear_and_the_new_init_write() {
    let call = Op::CallUnit {
        reserved_receiver: false,
        callee: 0,
        arguments: vec![
            Argument {
                local: 1,
                span: Span { start: 10, end: 11 },
                field: None,
                element: None,
                receiver: false,
                name: None,
            },
            Argument {
                local: 0,
                span: Span { start: 11, end: 12 },
                field: None,
                element: None,
                receiver: false,
                name: None,
            },
        ],
    };
    let mut input = fixture(vec![
        block(&[(Op::Init(1), 1), (Op::Init(0), 4)], Edge::Branch(1, 4)),
        block(&[(call, 10)], Edge::Branch(2, 3)),
        block(&[(Op::Init(1), 20), (Op::Move(0), 24)], Edge::Goto(4)),
        block(&[], Edge::Goto(4)),
        block(&[], Edge::Return),
    ]);
    input.callees.push(
        [Mode::Own, Mode::Shared]
            .map(|mode| Parameter { ty: 0, mode })
            .into(),
    );
    let mut plan = generate(&input);
    assert_eq!(verify_flags(&input, &plan), "accept");

    let clear = plan.writes.remove(&1).unwrap();
    assert_eq!(
        verify_flags(&input, &plan),
        "DOUBLE_DROP: 4 对状态为 Moved 的 1 执行重复析构"
    );
    plan.writes.insert(1, clear);
    // 同一个调用的 Shared 实参 0 仍可能在出口存活，清错它会泄漏。
    plan.writes.get_mut(&1).unwrap().push(FlagWrite {
        statement: 0,
        owner: 0,
        owned: false,
    });
    assert_eq!(
        verify_flags(&input, &plan),
        "LEAK_ON_RETURN: 4 返回时 MoveOnly 局部 0 未消费也未析构"
    );
    plan.writes.get_mut(&1).unwrap().pop().unwrap();
    plan.writes.get_mut(&2).unwrap().retain(|w| w.owner != 1);
    assert_eq!(
        verify_flags(&input, &plan),
        "LEAK_ON_RETURN: 4 返回时 MoveOnly 局部 1 未消费也未析构"
    );
}

#[test]
fn a_conditional_drop_after_the_final_call_skips_the_uninitialized_arm() {
    let call = Op::CallUnit {
        reserved_receiver: false,
        callee: 0,
        arguments: vec![Argument {
            local: 0,
            span: Span { start: 30, end: 32 },
            field: None,
            element: None,
            receiver: false,
            name: None,
        }],
    };
    let mut input = fixture(vec![
        block(&[], Edge::Branch(1, 2)),
        block(&[(Op::Init(0), 1)], Edge::Branch(2, 3)),
        block(&[], Edge::Return),
        block(&[], Edge::Branch(4, 5)),
        block(&[(Op::Init(1), 10)], Edge::Goto(5)),
        // 槽 0 在出口 2 条件持有。这里的两条标志写入不占原始调用的语句编号。
        block(
            &[(Op::Move(0), 20), (Op::Init(0), 24), (call, 30)],
            Edge::Return,
        ),
    ]);
    input.callees.push(vec![Parameter {
        ty: 0,
        mode: Mode::Shared,
    }]);
    let mut plan = generate(&input);
    assert_eq!(verify_flags(&input, &plan), "accept");
    let optional = plan
        .returns
        .get_mut(&5)
        .unwrap()
        .iter_mut()
        .find(|s| s.owner == 1)
        .unwrap();
    optional.always_owned = true;
    assert_eq!(
        verify_flags(&input, &plan),
        "DROP_UNINIT: 5/after/2 析构未初始化的 1"
    );
}

#[test]
fn the_ir2_verifier_reports_its_transfer_boundary() {
    let input = fixture(vec![
        block(&[(Op::Init(1), 1)], Edge::Branch(1, 2)),
        block(&[(Op::Transfer { from: 1, to: 0 }, 10)], Edge::Goto(2)),
        block(&[], Edge::Return),
    ]);
    assert_eq!(
        verify_flags(&input, &generate(&input)),
        "IR2_UNSUPPORTED_TRANSFER: 旧析构校验器尚不支持 Transfer"
    );
}

#[test]
fn joined_calls_distinguish_which_owner_was_delivered_and_in_what_order() {
    let consume = |local, start| {
        let span = Span {
            start,
            end: start + 1,
        };
        (
            Op::CallUnit {
                reserved_receiver: false,
                callee: 0,
                arguments: vec![Argument {
                    local,
                    span,
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
                }],
            },
            start,
        )
    };
    let mut input = fixture(vec![
        block(&[(Op::Init(0), 1), (Op::Init(1), 5)], Edge::Branch(1, 2)),
        block(&[consume(0, 10)], Edge::Goto(3)),
        block(&[consume(1, 30)], Edge::Goto(3)),
        block(&[], Edge::Return),
    ]);
    input.callees.push(vec![Parameter {
        ty: 0,
        mode: Mode::Own,
    }]);

    let site = |owner| ResourceId {
        block: 0,
        init_index: owner,
    };
    let event = |step, statement, owner, disposition| Event {
        step,
        statement,
        owner,
        disposition,
        instance: Instance {
            site: site(owner),
            occurrence: 1,
        },
    };
    let own = |statement, owner| event(1, statement, owner, Disposition::Own { argument: 0 });
    let at_return = |owner| event(2, 0, owner, Disposition::Return);
    let check = |input: &Input, left, right, optional: &[usize]| {
        assert_eq!(
            all_returns(input).unwrap(),
            [(vec![0, 1, 3], left), (vec![0, 2, 3], right)].into()
        );
        let plan = generate(input);
        let guards = optional
            .iter()
            .map(|&owner| OwnerResources {
                owner,
                always_owned: false,
                origins: [site(owner)].into(),
            })
            .collect();
        assert_eq!(plan.returns, [(3, guards)].into());
        assert_eq!(plan.flags, optional.iter().copied().collect());
        assert_eq!(verify_flags(input, &plan), "accept");
    };

    // 每臂只交付一个。共同出口逆声明序检查两个条件槽，每条路径只清理剩下的一个。
    check(
        &input,
        vec![own(0, 0), at_return(1)],
        vec![own(0, 1), at_return(0)],
        &[1, 0],
    );

    // 两臂都交付两个。共同出口都为空，只有完整事件序列能区分两次调用的次序。
    input.blocks[1] = block(&[consume(0, 10), consume(1, 20)], Edge::Goto(3));
    input.blocks[2] = block(&[consume(1, 30), consume(0, 40)], Edge::Goto(3));
    check(
        &input,
        vec![own(0, 0), own(1, 1)],
        vec![own(0, 1), own(1, 0)],
        &[],
    );
}

#[test]
fn joined_old_origins_and_post_replacement_flag_survive_later_branches() {
    let input = fixture(vec![
        block(&[(Op::Init(1), 1)], Edge::Branch(1, 2)),
        block(&[(Op::ReplaceFresh(1), 4)], Edge::Goto(3)),
        block(&[], Edge::Goto(3)),
        block(&[(Op::ReplaceFresh(1), 10)], Edge::Branch(4, 5)),
        block(&[(Op::Move(1), 16)], Edge::Goto(5)),
        block(&[(Op::ReplaceFresh(1), 20)], Edge::Branch(6, 7)),
        block(&[(Op::Move(1), 24)], Edge::Goto(7)),
        block(&[], Edge::Return),
    ]);
    let site = |block| ResourceId {
        block,
        init_index: 0,
    };
    let mut plan = generate(&input);
    let old = &plan.overwrites[&(3, 0)];
    assert!(old.always_owned);
    assert_eq!(old.origins, [site(0), site(1)].into());
    let later = &plan.overwrites[&(5, 0)];
    assert!(!later.always_owned);
    assert_eq!(later.origins, [site(3)].into());
    let returned = &plan.returns[&7][0];
    assert!(!returned.always_owned);
    assert_eq!(returned.origins, [site(5)].into());
    assert_eq!(verify_flags(&input, &plan), "accept");
    assert_eq!(
        plan.writes.remove(&5).unwrap(),
        [FlagWrite {
            statement: 0,
            owner: 1,
            owned: true
        }]
    );
    assert_eq!(
        verify_flags(&input, &plan),
        "LEAK_ON_RETURN: 7 返回时 MoveOnly 局部 1 未消费也未析构"
    );
}

#[test]
fn the_ir2_bridge_rejects_an_extra_drop_outside_any_replacement_site() {
    let input = fixture(vec![block(
        &[(Op::Init(1), 1), (Op::ReplaceFresh(1), 8)],
        Edge::Return,
    )]);
    for key in [(0, 2), (99, 0), (0, 0)] {
        let mut plan = generate(&input);
        plan.overwrites
            .insert(key, plan.overwrites[&(0, 1)].clone());
        assert!(
            std::panic::catch_unwind(|| verify_flags(&input, &plan)).is_err(),
            "{key:?}"
        );
    }
}

// IR2 按局部的析构策略核对 Drop。把立即释放并入同一位置，即可独立检查两类槽的占用。
fn merged(plan: &FlowFlagPlan) -> ReturnFlagPlan {
    let mut returns = plan.returns.clone();
    for (block, slots) in &plan.immediate.returns {
        returns
            .entry(*block)
            .or_default()
            .extend(slots.iter().cloned());
    }
    let mut overwrites = plan.overwrites.clone();
    overwrites.extend(plan.immediate.overwrites.clone());
    ReturnFlagPlan {
        returns,
        overwrites,
        flags: plan.flags.clone(),
        writes: plan.writes.clone(),
    }
}

#[test]
fn pure_move_slots_are_released_apart_from_lexical_drops_but_share_flags() {
    // 0 是词法资源，1 是纯移动槽：左臂移走 1，右臂覆盖仍持有的 1，合流后返回。
    let mut input = fixture(vec![
        block(&[(Op::Init(1), 1), (Op::Init(0), 4)], Edge::Branch(1, 2)),
        block(&[(Op::Move(1), 10)], Edge::Goto(3)),
        block(&[(Op::ReplaceFresh(1), 20)], Edge::Goto(3)),
        block(&[], Edge::Return),
    ]);
    input.types.push(TypeClass::PureMoveOnly);
    input.locals[1].ty = 1;
    let plan = dag_flags(&input).unwrap();
    let held = |owner, always_owned, sites: &[(usize, usize)]| OwnerResources {
        owner,
        always_owned,
        origins: sites
            .iter()
            .map(|&(block, init_index)| ResourceId { block, init_index })
            .collect(),
    };
    assert_eq!(plan.returns[&3], [held(0, true, &[(0, 1)])]);
    assert_eq!(plan.overwrites, [].into());
    assert_eq!(
        plan.immediate.returns,
        [(3, vec![held(1, false, &[(2, 0)])])].into()
    );
    assert_eq!(
        plan.immediate.overwrites,
        [((2, 0), held(1, true, &[(0, 0)]))].into()
    );
    assert_eq!(plan.flags, [1].into());
    let mut ir2 = merged(&plan);
    assert_eq!(verify_flags(&input, &ir2), "accept");

    // 漏掉立即释放仍是泄漏或未析构覆盖，漏掉标志清除会重复释放已移走的槽。
    ir2.returns.get_mut(&3).unwrap().pop();
    assert_eq!(
        verify_flags(&input, &ir2),
        "LEAK_ON_RETURN: 3 返回时 MoveOnly 局部 1 未消费也未析构"
    );
    let mut ir2 = merged(&plan);
    ir2.overwrites.clear();
    assert_eq!(
        verify_flags(&input, &ir2),
        "OVERWRITE_WITHOUT_DROP: 2 Assign 覆盖未先析构的 1"
    );
    let mut ir2 = merged(&plan);
    ir2.writes.remove(&1);
    assert_eq!(
        verify_flags(&input, &ir2),
        "DOUBLE_DROP: 3 对状态为 Moved 的 1 执行重复析构"
    );

    // 显式词法槽离域时，仍可能持有的纯移动值同样另列，并由占用标志决定是否释放。
    let mut scoped = fixture(vec![
        block(
            &[(Op::StorageLive(1), 1), (Op::Init(1), 2), (Op::Init(0), 4)],
            Edge::Branch(1, 2),
        ),
        block(&[(Op::Move(1), 10)], Edge::Goto(3)),
        block(&[], Edge::Goto(3)),
        block(&[(Op::StorageDead(1), 30)], Edge::Return),
    ]);
    scoped.types.push(TypeClass::PureMoveOnly);
    scoped.locals[1].ty = 1;
    scoped.locals[1].scoped = true;
    let plan = dag_flags(&scoped).unwrap();
    assert_eq!(plan.returns[&3], [held(0, true, &[(0, 2)])]);
    assert_eq!(plan.storage_ends, [].into());
    assert_eq!(
        plan.immediate.storage_ends,
        [((3, 0), held(1, false, &[(0, 1)]))].into()
    );
    assert_eq!(plan.immediate.returns, [].into());
    assert_eq!(plan.flags, [1].into());

    // 其他清理计划没有立即释放的表示，继续只接受词法资源。
    assert_eq!(
        graph::validate(input.clone()).unwrap_err(),
        Failure::Unsupported("only lexical resource locals are supported")
    );
    // 纯移动槽的错误仍在生成计划前拒绝。
    input.blocks[2].statements.clear();
    input.blocks[3].statements = block(&[(Op::Move(1), 30)], Edge::Return).statements;
    assert!(matches!(
        dag_flags(&input),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 1,
            ..
        })
    ));
}

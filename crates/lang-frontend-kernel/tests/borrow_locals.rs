//! 跨语句借用（借用局部）。例名对应 proposal `offline-kernel-persistent-borrows.md` 的前端探针表：
//! 终止点由宿主放置，这里按前端规则手工放置，检查内核在开闭序列下的冲突判定。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement,
    TypeClass,
};
use lang_frontend_kernel::ownership::{check_flow, linear_diagnostics};

/// 槽 0 为来源 `h`（可变根槽），槽 1 为移入目标 `g`，槽 2 为显式寿命槽。
const H: usize = 0;
const G: usize = 1;
const SCOPED: usize = 2;
/// 被调方：0 `look(borrow)`、1 `take(own)`、2 `poke(inout)`。
const LOOK: usize = 0;
const TAKE: usize = 1;
const POKE: usize = 2;

fn at(pos: usize) -> Span {
    Span {
        start: pos,
        end: pos + 1,
    }
}

fn arg(local: usize, pos: usize) -> Argument {
    Argument {
        local,
        span: at(pos),
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

fn open(borrow: usize, pos: usize) -> (Op, usize) {
    (
        Op::BorrowOpen {
            tail: Box::default(),
            borrow,
            kind: BorrowKind::Shared,
            source: arg(H, pos),
        },
        pos,
    )
}

fn call(callee: usize, local: usize, pos: usize) -> (Op, usize) {
    (
        Op::CallUnit {
            reserved_receiver: false,
            callee,
            arguments: vec![arg(local, pos)],
        },
        pos,
    )
}

fn block(ops: &[(Op, usize)], edge: Edge) -> Block {
    Block {
        statements: ops
            .iter()
            .map(|(op, pos)| Statement {
                op: op.clone(),
                span: at(*pos),
            })
            .collect(),
        edge,
        span: at(0),
    }
}

fn input(blocks: Vec<Block>) -> Input {
    let local = |scoped| Local {
        ty: 0,
        mutable: true,
        scoped,
        root: Root::Owned,
    };
    let modes = [Mode::Shared, Mode::Own, Mode::Inout];
    Input {
        source_len: 100,
        types: vec![TypeClass::PureMoveOnly],
        locals: vec![local(false), local(false), local(true)],
        callees: modes
            .iter()
            .map(|&mode| vec![Parameter { ty: 0, mode }])
            .collect(),
        entry: 0,
        blocks,
    }
}

fn straight(ops: &[(Op, usize)]) -> Result<(), Failure> {
    check_flow(input(vec![block(ops, Edge::Return)]))
}

fn conflict(span: usize, open: usize) -> Result<(), Failure> {
    Err(Failure::Reject {
        code: "LOAN_CONFLICT",
        local: H,
        span: at(span),
        conflict: Some(at(open)),
    })
}

/// `g = h` 的移入；结束时把 `g` 交出，避免遗留资源影响判定。
fn move_out(pos: usize) -> [(Op, usize); 2] {
    [
        (Op::Transfer { from: H, to: G }, pos),
        (Op::Move(G), pos + 1),
    ]
}

#[test]
fn b1_c3_a_closed_borrow_no_longer_restricts_its_root() {
    // b1：最后使用之后关闭，再移动来源。c3 的派生借用由宿主折算到同一根，父借用的读取是一次使用。
    let [mv, drop] = move_out(40);
    assert_eq!(
        straight(&[
            (Op::Init(H), 1),
            open(0, 10),
            call(LOOK, H, 20),
            (Op::BorrowUse(0), 25),
            open(1, 26),
            (Op::BorrowUse(1), 27),
            (Op::BorrowClose(1), 28),
            (Op::BorrowClose(0), 30),
            mv,
            drop,
        ]),
        Ok(())
    );
}

#[test]
fn b2_c4_moving_the_root_while_a_borrow_is_held_conflicts_at_the_move() {
    let [mv, drop] = move_out(20);
    assert_eq!(
        straight(&[
            (Op::Init(H), 1),
            open(0, 10),
            mv,
            drop,
            (Op::BorrowUse(0), 30),
            (Op::BorrowClose(0), 31),
        ]),
        conflict(20, 10)
    );
    // c4：派生借用仍持有时移动根，冲突 label 取最早开启的借用。
    let [mv, drop] = move_out(30);
    assert_eq!(
        straight(&[
            (Op::Init(H), 1),
            open(0, 10),
            (Op::BorrowUse(0), 19),
            open(1, 20),
            (Op::BorrowClose(0), 21),
            mv,
            drop,
            (Op::BorrowUse(1), 40),
            (Op::BorrowClose(1), 41),
        ]),
        conflict(30, 20)
    );
}

#[test]
fn b3_every_exclusive_access_to_the_root_conflicts_only_while_held() {
    // 移动、交付、替换、Own/Inout 实参与关闭存储都是排他访问；Shared 实参不是。
    let exclusive: [(Op, usize); 5] = [
        (Op::Move(H), 20),
        (Op::ReplaceFresh(H), 20),
        (
            Op::ReplaceFrom {
                source: arg(G, 20),
                to: H,
            },
            20,
        ),
        call(TAKE, H, 20),
        call(POKE, H, 20),
    ];
    for (access, pos) in exclusive {
        let setup = [(Op::Init(H), 1), (Op::Init(G), 2), open(0, 10)];
        let close = (Op::BorrowClose(0), 15);
        let mut after: Vec<_> = setup.to_vec();
        after.extend([close.clone(), (access.clone(), pos)]);
        let mut held: Vec<_> = setup.to_vec();
        held.extend([(access.clone(), pos), (Op::BorrowClose(0), 30)]);
        for ops in [&mut after, &mut held] {
            ops.extend([(Op::Move(G), 90), (Op::Move(H), 91)]);
        }
        // 交付或移出之后的收尾移动本身会失败；只比较首错。
        let first = |ops: &[(Op, usize)]| match straight(ops) {
            Err(Failure::Reject { span, .. }) if span.start >= 90 => Ok(()),
            other => other,
        };
        assert_eq!(first(&after), Ok(()), "{access:?} after close");
        assert_eq!(first(&held), conflict(20, 10), "{access:?} while held");
    }
    assert_eq!(
        straight(&[
            (Op::Init(H), 1),
            open(0, 10),
            call(LOOK, H, 20),
            (Op::BorrowClose(0), 30),
            (Op::Move(H), 40),
        ]),
        Ok(())
    );
}

#[test]
fn a_replacement_distinguishes_the_target_name_from_its_rhs() {
    let replace = |name| {
        let mut flow = input(vec![block(
            &[
                (Op::Init(H), 1),
                (Op::Init(G), 2),
                open(0, 10),
                (
                    Op::ReplaceFrom {
                        source: Argument {
                            name: Some(name),
                            ..arg(G, 24)
                        },
                        to: H,
                    },
                    20,
                ),
                (Op::BorrowClose(0), 30),
            ],
            Edge::Return,
        )]);
        flow.blocks[0].statements[3].span.end = 25;
        check_flow(flow)
    };
    assert_eq!(replace(at(20)), conflict(20, 10));
    for invalid in [at(19), Span { start: 20, end: 20 }, at(24)] {
        assert!(matches!(replace(invalid), Err(Failure::Invalid(_))));
    }
}

#[test]
fn closing_the_root_storage_while_held_conflicts() {
    let mut ops = input(vec![block(
        &[
            (Op::StorageLive(SCOPED), 1),
            (Op::Init(SCOPED), 2),
            (
                Op::BorrowOpen {
                    tail: Box::default(),
                    borrow: 0,
                    kind: BorrowKind::Shared,
                    source: arg(SCOPED, 10),
                },
                10,
            ),
            (Op::StorageDead(SCOPED), 20),
            (Op::BorrowClose(0), 30),
        ],
        Edge::Return,
    )]);
    assert_eq!(
        check_flow(ops.clone()),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: SCOPED,
            span: at(20),
            conflict: Some(at(10)),
        })
    );
    // 宿主在作用域退出时先关闭借用，再关闭存储。
    ops.blocks[0].statements.swap(3, 4);
    assert_eq!(check_flow(ops), Ok(()));
}

#[test]
fn move_priority_uses_active_hold_kinds_but_labels_the_first_conflict() {
    // 对 Inout 形参尝试按值交付。普通共享持有不改变 L0133，预留接收者与迭代来源先报冲突。
    let mut flow = input(vec![block(
        &[
            (Op::Init(H), 1),
            (Op::Init(G), 2),
            open(0, 10),
            open(1, 15),
            call(LOOK, H, 19),
            call(TAKE, H, 20),
            (Op::BorrowClose(1), 25),
            (Op::BorrowClose(0), 30),
        ],
        Edge::Return,
    )]);
    flow.locals[H].root = Root::Exclusive;
    let borrowed = Err(Failure::Reject {
        code: "MOVE_BORROWED",
        local: H,
        span: at(20),
        conflict: None,
    });
    assert_eq!(check_flow(flow.clone()), borrowed);
    for priority in [BorrowKind::Reserved, BorrowKind::IterationSource] {
        for (index, local, expected) in [
            (2, H, conflict(20, 10)),
            (3, H, conflict(20, 10)),
            (3, G, borrowed.clone()),
        ] {
            let mut probe = flow.clone();
            let Op::BorrowOpen { kind, source, .. } = &mut probe.blocks[0].statements[index].op
            else {
                unreachable!()
            };
            *kind = priority;
            source.local = local;
            assert_eq!(check_flow(probe.clone()), expected);
            if index == 3 {
                // 关闭第二笔持有后，第一笔普通共享持有仍活跃，恢复 L0133。
                probe.blocks[0].statements.swap(5, 6);
                assert_eq!(check_flow(probe), borrowed);
            }
        }
    }
}

/// `if (c) { arm } else { other }` 之后执行 `rest`；借用在入口块开启。
fn diamond(arm: &[(Op, usize)], other: &[(Op, usize)], rest: &[(Op, usize)]) -> Input {
    input(vec![
        block(&[(Op::Init(H), 1), open(0, 10)], Edge::Branch(1, 2)),
        block(arm, Edge::Goto(3)),
        block(other, Edge::Goto(3)),
        block(rest, Edge::Return),
    ])
}

#[test]
fn p_n1_p_s4_c1_a_borrow_in_a_branching_block_holds_until_scope_exit() {
    // 宿主在非直线块里只在作用域出口关闭；合流后的移动与持有冲突。
    let [mv, drop] = move_out(40);
    let tail = [mv, drop, (Op::BorrowClose(0), 50)];
    let use_ = [(Op::BorrowUse(0), 20)];
    assert_eq!(check_flow(diamond(&use_, &[], &tail)), conflict(40, 10)); // p_n1
    assert_eq!(check_flow(diamond(&use_, &use_, &tail)), conflict(40, 10)); // p_s4
    // c1：另一臂内移动来源。
    let [mv, drop] = move_out(30);
    assert_eq!(
        check_flow(diamond(&use_, &[mv, drop], &[(Op::BorrowClose(0), 50)])),
        conflict(30, 10)
    );
}

#[test]
fn p_t2_a_move_inside_a_later_branch_conflicts_with_a_held_borrow() {
    let [mv, drop] = move_out(30);
    let input = input(vec![
        block(
            &[(Op::Init(H), 1), open(0, 10), (Op::BorrowUse(0), 20)],
            Edge::Branch(1, 2),
        ),
        block(&[mv, drop, (Op::BorrowClose(0), 50)], Edge::Return),
        block(&[(Op::BorrowClose(0), 50), (Op::Move(H), 60)], Edge::Return),
    ]);
    assert_eq!(check_flow(input), conflict(30, 10));
}

#[test]
fn p_n6_a_borrow_closed_inside_one_arm_does_not_reach_the_join() {
    let [mv, drop] = move_out(40);
    let input = input(vec![
        block(&[(Op::Init(H), 1)], Edge::Branch(1, 2)),
        block(
            &[
                open(0, 10),
                (Op::BorrowUse(0), 20),
                (Op::BorrowClose(0), 25),
            ],
            Edge::Goto(2),
        ),
        block(&[mv, drop], Edge::Return),
    ]);
    assert_eq!(check_flow(input), Ok(()));
}

#[test]
fn a_borrow_closed_on_only_one_path_is_a_host_error() {
    // 合流后持有表为 Maybe：再读取、再关闭或带着它返回都是宿主错误，合法输入到不了这里。
    let close = [(Op::BorrowClose(0), 20)];
    for later in [
        vec![(Op::BorrowUse(0), 40), (Op::Move(H), 50)],
        vec![(Op::BorrowClose(0), 40), (Op::Move(H), 50)],
        vec![(Op::Move(H), 50)],
    ] {
        assert!(matches!(
            check_flow(diamond(&close, &[], &later)),
            Err(Failure::Invalid(_))
        ));
    }
}

#[test]
fn a_loop_may_reopen_a_borrow_closed_before_its_backedge() {
    let input = input(vec![
        block(&[(Op::Init(H), 1)], Edge::Goto(1)),
        block(
            &[
                open(0, 10),
                (Op::BorrowUse(0), 20),
                (Op::BorrowClose(0), 30),
            ],
            Edge::Branch(1, 2),
        ),
        block(&[(Op::Move(H), 40)], Edge::Return),
    ]);
    assert_eq!(check_flow(input.clone()), Ok(()));
    // 回边前未关闭：下一轮重复开启是宿主错误。
    let mut leaked = input;
    leaked.blocks[1].statements.pop();
    leaked.blocks[2].statements.insert(
        0,
        Statement {
            op: Op::BorrowClose(0),
            span: at(35),
        },
    );
    assert!(matches!(check_flow(leaked), Err(Failure::Invalid(_))));
}

#[test]
fn borrowing_an_unavailable_root_reports_the_source() {
    assert_eq!(
        straight(&[
            (Op::Init(H), 1),
            (Op::Move(H), 5),
            open(0, 10),
            (Op::BorrowClose(0), 20),
        ]),
        Err(Failure::Reject {
            code: "LOAN_UNAVAILABLE",
            local: H,
            span: at(10),
            conflict: None,
        })
    );
}

#[test]
fn malformed_open_close_sequences_are_host_errors() {
    let invalid: [&[(Op, usize)]; 6] = [
        // 关闭后读取、重复关闭、未开启就关闭、返回时仍持有。
        &[
            (Op::Init(H), 1),
            open(0, 10),
            (Op::BorrowClose(0), 20),
            (Op::BorrowUse(0), 30),
        ],
        &[
            (Op::Init(H), 1),
            open(0, 10),
            (Op::BorrowClose(0), 20),
            (Op::BorrowClose(0), 30),
        ],
        &[(Op::Init(H), 1), (Op::BorrowClose(0), 20)],
        &[(Op::Init(H), 1), open(0, 10), (Op::Move(H), 90)],
        // 同一编号开启两处，或编号不稠密。
        &[
            (Op::Init(H), 1),
            open(0, 10),
            (Op::BorrowClose(0), 20),
            open(0, 30),
            (Op::BorrowClose(0), 40),
        ],
        &[(Op::Init(H), 1), open(1, 10), (Op::BorrowClose(1), 20)],
    ];
    for ops in invalid {
        assert!(matches!(straight(ops), Err(Failure::Invalid(_))), "{ops:?}");
    }
    // 编号超过语句总数（含溢出边界）是结构错误，不得越界或按编号分配。
    for borrow in [usize::MAX, 1 << 40, 3] {
        for op in [
            Op::BorrowUse(borrow),
            Op::BorrowClose(borrow),
            Op::BorrowOpen {
                tail: Box::default(),
                borrow,
                kind: BorrowKind::Shared,
                source: arg(H, 10),
            },
        ] {
            let ops = [(Op::Init(H), 1), (op, 10)];
            assert!(
                matches!(straight(&ops), Err(Failure::Invalid(_))),
                "{ops:?}"
            );
        }
    }
}

#[test]
fn other_flow_analyses_report_borrow_locals_out_of_scope() {
    let ops = input(vec![block(
        &[
            (Op::Init(H), 1),
            open(0, 10),
            (Op::BorrowClose(0), 20),
            (Op::Move(H), 30),
        ],
        Edge::Return,
    )]);
    assert_eq!(check_flow(ops.clone()), Ok(()));
    assert!(matches!(
        linear_diagnostics(&ops),
        Err(Failure::Unsupported(_))
    ));
}

#[test]
fn a_rejected_conflicting_access_has_no_effect() {
    // 前端把与持有中借用冲突的操作数视为未发生（s8：内层 `for` 中移动 source 再 break）；
    // 若照常移出，下一轮重新借用时会在更早的位置派生“不可用”，掩盖真正的冲突。
    let outer = input(vec![
        block(&[(Op::Init(H), 1)], Edge::Goto(1)),
        block(&[open(0, 49)], Edge::Branch(2, 3)),
        block(
            &[call(TAKE, H, 60), (Op::BorrowClose(0), 70)],
            Edge::Goto(1),
        ),
        block(&[(Op::BorrowClose(0), 80), (Op::Move(H), 90)], Edge::Return),
    ]);
    assert_eq!(check_flow(outer), conflict(60, 49));
}

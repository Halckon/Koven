//! 只读 `borrow var` 游标（SPEC-1381 候选规则，未启用）。终止点由宿主放置，这里手工放置：
//! 游标以整根共享开启，换绑为 `Op::BorrowRebind`，派生的 `borrow val` 各自开启同根持有。
//! 源码形状写在各测试的注释中，`list`、`other` 为两个可变根，`bump(&list)` 是对根的独占借用。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op,
    Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{check_flow, linear_diagnostics};

const LIST: usize = 0;
const OTHER: usize = 1;
/// `&cur` 与 `own` 消费的代理槽：借用局部没有可写的根，投影沿用 `borrow val` 的不可变 Shared 代理。
const SLOT: usize = 2;
/// 被调方：0 `look(borrow)`、1 `take(own)`、2 `bump(inout)`。
const LOOK: usize = 0;
const TAKE: usize = 1;
const BUMP: usize = 2;
/// 借用编号：游标与派生的 `borrow val old` / `node`。
const CUR: usize = 0;
const OLD: usize = 1;

type Step = (Op, usize);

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

fn open(borrow: usize, pos: usize) -> Step {
    (
        Op::BorrowOpen {
            borrow,
            source: arg(LIST, pos),
            tail: Box::default(),
            kind: BorrowKind::Shared,
        },
        pos,
    )
}

fn rebind(root: usize, pos: usize) -> Step {
    (
        Op::BorrowRebind {
            borrow: CUR,
            source: arg(root, pos),
        },
        pos,
    )
}

fn read(borrow: usize, pos: usize) -> Step {
    (Op::BorrowUse(borrow), pos)
}

fn close(borrow: usize, pos: usize) -> Step {
    (Op::BorrowClose(borrow), pos)
}

fn call(callee: usize, local: usize, pos: usize) -> Step {
    (
        Op::CallUnit {
            callee,
            arguments: vec![arg(local, pos)],
            reserved_receiver: false,
        },
        pos,
    )
}

fn block(steps: &[Step], edge: Edge) -> Block {
    Block {
        statements: steps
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

/// 入口块先初始化三个槽，再执行 `blocks[0]`。
fn input(mut blocks: Vec<Block>) -> Input {
    let init = [LIST, OTHER, SLOT].map(|local| Statement {
        op: Op::Init(local),
        span: at(local + 1),
    });
    blocks[0].statements.splice(0..0, init);
    let local = |mutable, root| Local {
        ty: 0,
        mutable,
        scoped: false,
        root,
    };
    Input {
        source_len: 100,
        types: vec![TypeClass::PureMoveOnly],
        locals: vec![
            local(true, Root::Owned),
            local(true, Root::Owned),
            local(false, Root::Shared),
        ],
        callees: [Mode::Shared, Mode::Own, Mode::Inout]
            .map(|mode| vec![Parameter { ty: 0, mode }])
            .to_vec(),
        blocks,
        entry: 0,
    }
}

fn straight(steps: &[Step]) -> Result<(), Failure> {
    check_flow(input(vec![block(steps, Edge::Return)]))
}

fn reject(
    code: &'static str,
    local: usize,
    pos: usize,
    label: Option<usize>,
) -> Result<(), Failure> {
    Err(Failure::Reject {
        code,
        local,
        span: at(pos),
        conflict: label.map(at),
    })
}

fn conflict(pos: usize, label: usize) -> Result<(), Failure> {
    reject("LOAN_CONFLICT", LIST, pos, Some(label))
}

/// `borrow var cur = list.head; while (cur != null) { 体 }; bump(&list)`：块 0 前置、1 条件、2 体、3 出口。
/// 游标在循环语句之后关闭；`exit` 是关闭前循环之后的语句。
fn walk(body: &[Step], exit: &[Step]) -> Input {
    let mut after = exit.to_vec();
    after.extend([close(CUR, 80), call(BUMP, LIST, 90)]);
    input(vec![
        block(&[open(CUR, 10)], Edge::Goto(1)),
        block(&[read(CUR, 20)], Edge::Branch(2, 3)),
        block(body, Edge::Goto(1)),
        block(&after, Edge::Return),
    ])
}

#[test]
fn advancing_through_the_old_value_is_accepted_and_the_root_thaws_after_the_last_use() {
    // `borrow var cur = list.head; cur = cur.next; look(cur); bump(&list)`
    let steps = [
        open(CUR, 10),
        read(CUR, 20),
        rebind(LIST, 21),
        read(CUR, 30),
        close(CUR, 31),
        call(BUMP, LIST, 40),
    ];
    assert_eq!(straight(&steps), Ok(()));
    // `bump(&list)` 提到最后一次读取之前：冲突，label 仍是游标声明。
    let early = [
        open(CUR, 10),
        read(CUR, 20),
        rebind(LIST, 21),
        call(BUMP, LIST, 25),
        read(CUR, 30),
        close(CUR, 31),
    ];
    assert_eq!(straight(&early), conflict(25, 10));
}

#[test]
fn the_old_loan_is_live_while_the_rebinding_source_is_evaluated() {
    // `cur = next(cur, bump(&list))`：先建新后结束旧，右侧中的独占借用与旧 loan 冲突。
    let steps = [
        open(CUR, 10),
        read(CUR, 20),
        call(BUMP, LIST, 22),
        rebind(LIST, 21),
        close(CUR, 31),
    ];
    assert_eq!(straight(&steps), conflict(22, 10));
    // 直线代码可用两个编号展开：先开新再关旧与换绑同判，先关旧再开新会漏掉这次冲突。
    let new_first = [
        open(CUR, 10),
        read(CUR, 20),
        call(BUMP, LIST, 22),
        open(OLD, 21),
        close(CUR, 24),
        close(OLD, 31),
    ];
    assert_eq!(straight(&new_first), conflict(22, 10));
    let old_first = [
        open(CUR, 10),
        read(CUR, 20),
        close(CUR, 20),
        call(BUMP, LIST, 22),
        open(OLD, 21),
        close(OLD, 31),
    ];
    assert_eq!(straight(&old_first), Ok(()));
}

#[test]
fn litmus_an_alias_of_the_old_value_keeps_its_own_loan_after_the_rebinding() {
    // 否定验收一：`borrow val old = cur; cur = old.next; look(old)`。旧别名在换绑后可读，因为它自己
    // 持有同根 loan；游标已关闭而别名仍存活时，根仍被冻结。
    let steps = |tail: &[Step]| {
        let mut all = vec![
            open(CUR, 10),
            read(CUR, 11),
            open(OLD, 12),
            read(OLD, 20),
            rebind(LIST, 21),
            read(CUR, 22),
            close(CUR, 23),
        ];
        all.extend_from_slice(tail);
        straight(&all)
    };
    let last = [read(OLD, 40), close(OLD, 41)];
    assert_eq!(
        steps(&[last[0].clone(), last[1].clone(), call(BUMP, LIST, 50)]),
        Ok(())
    );
    // 别名不能续命到根被改写之后：冲突报在改写处，label 是别名声明。
    assert_eq!(
        steps(&[call(BUMP, LIST, 30), last[0].clone(), last[1].clone()]),
        conflict(30, 12)
    );
    assert_eq!(
        steps(&[(Op::Move(LIST), 30), last[0].clone(), last[1].clone()]),
        conflict(30, 12)
    );
}

#[test]
fn litmus_the_binding_slot_has_no_exclusive_address() {
    // 否定验收二：`bump(&cur)`、`replace(&cur, null)` 要求游标槽的独占地址，沿用不可变代理槽拒绝，
    // 不因可换绑而放行；`take(cur)` 是从借用移出。拒绝后游标仍可换绑。
    for (access, code) in [(BUMP, "LOAN_IMMUTABLE"), (TAKE, "MOVE_BORROWED")] {
        let steps = [
            open(CUR, 10),
            read(CUR, 20),
            call(access, SLOT, 20),
            rebind(LIST, 30),
            close(CUR, 40),
        ];
        assert_eq!(straight(&steps), reject(code, SLOT, 20, None));
    }
    // 只读交付（`look(cur)`）只占调用期共享 loan，不暴露绑定槽。
    let steps = [
        open(CUR, 10),
        read(CUR, 20),
        call(LOOK, SLOT, 20),
        rebind(LIST, 30),
        close(CUR, 40),
    ];
    assert_eq!(straight(&steps), Ok(()));
}

#[test]
fn a_loop_walk_joins_its_backedge_sources_at_the_same_root() {
    // 体：`borrow val node = cur; look(node); cur = node.next`。零次执行经 1 → 3 直接离开。
    let node = [
        read(CUR, 30),
        open(OLD, 31),
        read(OLD, 40),
        read(OLD, 50),
        rebind(LIST, 51),
        close(OLD, 52),
    ];
    assert_eq!(check_flow(walk(&node, &[])), Ok(()));
    // 循环内改写、移动根都与跨回边存活的游标冲突，不留到下一轮读取才报。
    for access in [
        call(BUMP, LIST, 60),
        call(TAKE, LIST, 60),
        (Op::Move(LIST), 60),
        (Op::ReplaceFresh(LIST), 60),
    ] {
        let mut body = node.to_vec();
        body.push(access);
        assert_eq!(check_flow(walk(&body, &[])), conflict(60, 10));
    }
    // 循环之后仍读取游标：`bump(&list)` 须等到该读取之后。
    let exit = [call(BUMP, LIST, 70), read(CUR, 75)];
    assert_eq!(check_flow(walk(&node, &exit)), conflict(70, 10));
}

#[test]
fn break_continue_and_early_return_keep_or_end_the_cursor_on_their_own_edges() {
    // 0 前置；1 `while (true)`；2 `if (cur == null) break`；3 `if (skip) { cur = cur.next; continue }`；
    // 4 `if (done) return`；5 `cur = cur.next` 并回到 1；6 循环之后；7 continue 臂；8 return 臂。
    let program = |break_steps: &[Step], return_steps: &[Step]| {
        check_flow(input(vec![
            block(&[open(CUR, 10)], Edge::Goto(1)),
            block(&[], Edge::Goto(2)),
            block(&[read(CUR, 20)], Edge::Branch(6, 3)),
            block(&[read(CUR, 25)], Edge::Branch(7, 4)),
            block(&[], Edge::Branch(8, 5)),
            block(&[read(CUR, 40), rebind(LIST, 41)], Edge::Goto(1)),
            block(break_steps, Edge::Return),
            block(&[read(CUR, 30), rebind(LIST, 31)], Edge::Goto(1)),
            block(return_steps, Edge::Return),
        ]))
    };
    let leave = |pos| [close(CUR, pos), call(BUMP, LIST, pos + 1)];
    assert_eq!(program(&leave(60), &leave(50)), Ok(()));
    // 任一出口在关闭之前改写根都冲突。
    let early = |pos| [call(BUMP, LIST, pos), close(CUR, pos + 1)];
    assert_eq!(program(&early(60), &leave(50)), conflict(60, 10));
    assert_eq!(program(&leave(60), &early(50)), conflict(50, 10));
    // 漏关提前返回的游标是宿主错误，不会静默接受。
    assert!(matches!(program(&leave(60), &[]), Err(Failure::Invalid(_))));
}

#[test]
fn a_null_payload_does_not_end_the_loan_of_nullable_storage() {
    // `borrow var cur: Node? = list.head`；`if (cur == null) { bump(&list) }; look(cur)`：借用的是可空存储，
    // 为 null 的路径同样持有根。
    let program = |null_arm: &[Step]| {
        check_flow(input(vec![
            block(&[open(CUR, 10), read(CUR, 20)], Edge::Branch(1, 2)),
            block(null_arm, Edge::Goto(2)),
            block(&[read(CUR, 40), close(CUR, 41)], Edge::Return),
        ]))
    };
    assert_eq!(program(&[]), Ok(()));
    assert_eq!(program(&[rebind(LIST, 30)]), Ok(()));
    assert_eq!(program(&[call(BUMP, LIST, 30)]), conflict(30, 10));
}

#[test]
fn a_different_root_is_rejected_on_every_path_that_rebinds_to_it() {
    let expected = reject("BORROW_ROOT", OTHER, 30, Some(10));
    let to_other = [rebind(OTHER, 30)];
    // 直线、单臂与回边。主区间是右侧来源，label 是游标声明。
    assert_eq!(
        straight(&[open(CUR, 10), rebind(OTHER, 30), close(CUR, 40)]),
        expected
    );
    let one_arm = input(vec![
        block(&[open(CUR, 10)], Edge::Branch(1, 2)),
        block(&to_other, Edge::Goto(3)),
        block(&[rebind(LIST, 35)], Edge::Goto(3)),
        block(&[read(CUR, 40), close(CUR, 41)], Edge::Return),
    ]);
    assert_eq!(check_flow(one_arm), expected);
    assert_eq!(check_flow(walk(&to_other, &[])), expected);
    // 右侧先求值：来源已移出时先报不可用。
    assert_eq!(
        straight(&[
            open(CUR, 10),
            (Op::Move(OTHER), 20),
            rebind(OTHER, 30),
            close(CUR, 40),
        ]),
        reject("LOAN_UNAVAILABLE", OTHER, 30, None)
    );
}

#[test]
fn rebinding_reads_its_source_and_conflicts_with_an_exclusive_hold() {
    // 换绑建立共享 loan，等于读取来源：来源正被独占持有时先报冲突，不只报不同根。
    let exclusive = (
        Op::BorrowOpen {
            borrow: OLD,
            source: arg(OTHER, 20),
            tail: Box::default(),
            kind: BorrowKind::Exclusive,
        },
        20,
    );
    let steps = [
        open(CUR, 10),
        exclusive,
        rebind(OTHER, 30),
        close(OLD, 40),
        close(CUR, 41),
    ];
    assert_eq!(
        straight(&steps),
        reject("LOAN_CONFLICT", OTHER, 30, Some(20))
    );
}

#[test]
fn two_cursors_hold_the_same_root_independently() {
    // 快慢指针：`cur` 换绑到 `fast` 所在的同一根，关闭其一不影响另一。
    let steps = |bump_at_end: bool| {
        let mut all = vec![
            open(CUR, 10),
            open(OLD, 11),
            read(OLD, 20),
            rebind(LIST, 21),
            read(CUR, 22),
            close(CUR, 23),
        ];
        let bump = call(BUMP, LIST, 30);
        let last = [read(OLD, 40), close(OLD, 41)];
        if bump_at_end {
            all.extend(last);
            all.push(bump);
        } else {
            all.push(bump);
            all.extend(last);
        }
        straight(&all)
    };
    assert_eq!(steps(true), Ok(()));
    assert_eq!(steps(false), conflict(30, 11));
}

#[test]
fn malformed_rebindings_are_host_errors() {
    let field = FieldPlace {
        field: Field {
            owner: 0,
            ty: 0,
            span: at(90),
        },
        access: FieldAccess::Payload,
    };
    let invalid = |steps: &[Step]| {
        assert!(
            matches!(straight(steps), Err(Failure::Invalid(_))),
            "{steps:?}"
        );
    };
    // 未开启、已关闭或只在一条路径上持有时换绑。
    invalid(&[rebind(LIST, 20)]);
    invalid(&[open(CUR, 10), close(CUR, 20), rebind(LIST, 30)]);
    let maybe = input(vec![
        block(&[open(CUR, 10)], Edge::Branch(1, 2)),
        block(&[close(CUR, 20)], Edge::Goto(2)),
        block(&[rebind(LIST, 30), close(CUR, 40)], Edge::Return),
    ]);
    assert!(matches!(check_flow(maybe), Err(Failure::Invalid(_))));
    // 游标按字段或非普通共享开启：换绑到同根的另一处会失去保护。
    for change in 0..3 {
        let mut first = open(CUR, 10);
        let Op::BorrowOpen { source, kind, .. } = &mut first.0 else {
            unreachable!()
        };
        match change {
            0 => source.field = Some(field),
            1 => *kind = BorrowKind::Exclusive,
            _ => *kind = BorrowKind::Reserved,
        }
        invalid(&[first, rebind(LIST, 20), close(CUR, 30)]);
    }
    // 来源没有折算到整根，或区间越出语句。
    let mut by_field = rebind(LIST, 20);
    let mut outside = rebind(LIST, 20);
    if let Op::BorrowRebind { source, .. } = &mut by_field.0 {
        source.field = Some(field);
    }
    if let Op::BorrowRebind { source, .. } = &mut outside.0 {
        source.span = at(30);
    }
    invalid(&[open(CUR, 10), by_field, close(CUR, 40)]);
    invalid(&[open(CUR, 10), outside, close(CUR, 40)]);
    // 只由 `check_flow` 接纳。
    let flow = input(vec![block(
        &[open(CUR, 10), rebind(LIST, 20), close(CUR, 30)],
        Edge::Return,
    )]);
    assert!(matches!(
        linear_diagnostics(&flow),
        Err(Failure::Unsupported(_))
    ));
}

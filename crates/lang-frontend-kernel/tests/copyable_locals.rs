//! Copyable 局部（字段级 place 提案 K4）。只有 `check_flow` 接纳 Copyable 局部；初始化后始终可用。
//! 对 Copyable place 的使用分两种，都不改变可用性：
//! - 复制（Own 实参、`Move`/`Transfer`/`BindOwn`/`ReplaceFrom` 的来源）是瞬时读取：Guide 10 规定
//!   `own` 接收独立副本，前端不为它登记 loan。它只与同一调用中已生效的独占借用冲突，不进入调用内
//!   活跃借用表，也不是对借用局部根的排他访问；从 Inout、Borrow 形参根复制不是移出（不报 L0133）。
//! - 共享借用（Shared 实参、借用局部）与移动专属值相同，持续到调用结束或借用局部关闭。
//!
//! 独占借用与写入的可写性、冲突与移动专属值相同。前端对照见注释（`n: Int`）。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Input, Local, LocalId, Mode, Op, Parameter, Root, Span,
    Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{check_flow, linear_diagnostics};

/// 局部 0、1 是 Copyable（类型 0），局部 2 是移动专属（类型 1），三者入口初始化；局部 3 是未初始化的
/// Copyable 局部，作 `Transfer` 的目标（`val m = n`）。
fn locals(root: Root, mutable: bool) -> Vec<Local> {
    let local = |ty, root, mutable| Local {
        ty,
        mutable,
        scoped: false,
        root,
    };
    vec![
        local(0, root, mutable),
        local(0, Root::Owned, true),
        local(1, Root::Owned, false),
        local(0, Root::Owned, false),
    ]
}

fn at(start: usize) -> Span {
    Span {
        start,
        end: start + 1,
    }
}

fn argument(local: LocalId, start: usize) -> Argument {
    Argument {
        local,
        span: at(start),
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

/// 一次调用：实参依次落在 `(局部, 模式)` 上，区间从 `start` 起每个占 2 字节。
fn call(callees: &mut Vec<Vec<Parameter>>, start: usize, operands: &[(LocalId, Mode)]) -> Op {
    callees.push(
        operands
            .iter()
            .map(|&(local, mode)| Parameter {
                ty: if local == 2 { 1 } else { 0 },
                mode,
            })
            .collect(),
    );
    Op::CallUnit {
        reserved_receiver: false,
        callee: callees.len() - 1,
        arguments: operands
            .iter()
            .enumerate()
            .map(|(index, &(local, _))| argument(local, start + 2 * index))
            .collect(),
    }
}

/// 局部 0–2 入口初始化后依次执行 `ops`（每条语句占 10 字节，从 10 起）。
fn flow(root: Root, mutable: bool, ops: impl FnOnce(&mut Vec<Vec<Parameter>>) -> Vec<Op>) -> Input {
    let mut callees = Vec::new();
    let body = ops(&mut callees);
    let statements = [Op::Init(0), Op::Init(1), Op::Init(2)]
        .into_iter()
        .map(|op| Statement { op, span: at(0) })
        .chain(body.into_iter().enumerate().map(|(index, op)| Statement {
            op,
            span: Span {
                start: 10 * (index + 1),
                end: 10 * (index + 1) + 9,
            },
        }))
        .collect();
    Input {
        source_len: 200,
        types: vec![TypeClass::Copyable, TypeClass::PureMoveOnly],
        locals: locals(root, mutable),
        callees,
        entry: 0,
        blocks: vec![Block {
            statements,
            edge: Edge::Return,
            span: Span { start: 0, end: 200 },
        }],
    }
}

fn verdict(input: Input) -> Option<(&'static str, usize, Option<usize>)> {
    match check_flow(input) {
        Ok(()) => None,
        Err(Failure::Reject {
            code,
            span,
            conflict,
            ..
        }) => Some((code, span.start, conflict.map(|c| c.start))),
        Err(other) => panic!("{other:?}"),
    }
}

#[test]
fn a_copy_conflicts_only_with_an_exclusive_borrow_already_in_effect() {
    use Mode::{Inout, Own, Shared};
    for (operands, expected) in [
        // `ownin(n, &n)`（`own a: Int, inout b: Int`）：前端接受。
        (&[(0, Own), (0, Inout)][..], None),
        // `inown(&n, n)`：前端 L0135 `n`。
        (
            &[(0, Inout), (0, Own)],
            Some(("LOAN_CONFLICT", 12, Some(10))),
        ),
        // `valin(n, &n)`（Borrow 在前）：前端 L0135 `&`。
        (
            &[(0, Shared), (0, Inout)],
            Some(("LOAN_CONFLICT", 12, Some(10))),
        ),
        // `sh(n, n)` 与 `own2(n, n)`：前端接受。
        (&[(0, Shared), (0, Shared)], None),
        (&[(0, Own), (0, Own)], None),
        // 复制与共享借用相容。
        (&[(0, Shared), (0, Own)], None),
        (&[(0, Own), (0, Shared)], None),
        // 另一个 Copyable 局部的独占借用不影响复制。
        (&[(1, Inout), (0, Own)], None),
    ] {
        let input = flow(Root::Owned, true, |callees| {
            vec![call(callees, 10, operands)]
        });
        assert_eq!(verdict(input), expected, "{operands:?}");
    }
}

#[test]
fn copies_leave_the_local_available() {
    // `take(n); take(n); val m = n; bump(&n)`：复制不移出。
    let input = flow(Root::Owned, true, |callees| {
        vec![
            call(callees, 10, &[(0, Mode::Own)]),
            Op::Move(0),
            Op::ReplaceFrom {
                source: argument(0, 30),
                to: 1,
            },
            Op::Transfer { from: 0, to: 3 },
            call(callees, 50, &[(0, Mode::Inout), (1, Mode::Inout)]),
        ]
    });
    assert_eq!(verdict(input), None);
    // 移动专属局部照常移出。
    let input = flow(Root::Owned, true, |callees| {
        vec![Op::Move(2), call(callees, 20, &[(2, Mode::Shared)])]
    });
    assert_eq!(verdict(input), Some(("LOAN_UNAVAILABLE", 20, None)));
}

#[test]
fn a_copyable_local_is_still_unavailable_before_its_initialization() {
    let mut input = flow(Root::Owned, true, |callees| {
        vec![call(callees, 10, &[(0, Mode::Own)])]
    });
    input.blocks[0].statements.remove(0);
    assert_eq!(verdict(input), Some(("MOVE_UNAVAILABLE", 10, None)));
}

#[test]
fn copies_from_borrowed_parameter_roots_are_not_moves() {
    // `fun f(inout x: Int)`、`fun f(borrow x: Int)`：读取 `x` 交给 Own 形参或赋给局部都是复制。
    for (root, mutable) in [(Root::Exclusive, true), (Root::Shared, false)] {
        let input = flow(root, mutable, |callees| {
            vec![
                call(callees, 10, &[(0, Mode::Own)]),
                Op::Move(0),
                Op::Transfer { from: 0, to: 3 },
                Op::ReplaceFrom {
                    source: argument(0, 40),
                    to: 1,
                },
                call(callees, 50, &[(0, Mode::Shared)]),
            ]
        });
        assert_eq!(verdict(input), None, "{root:?}");
    }
}

#[test]
fn exclusive_borrows_of_copyable_locals_follow_writability() {
    // `val n` 与 Borrow 形参 `x` 的 `&n`：前端 L0134；`var n` 与 Inout 形参可写。
    for (root, mutable, expected) in [
        (Root::Owned, false, Some(("LOAN_IMMUTABLE", 10, None))),
        (Root::Shared, false, Some(("LOAN_IMMUTABLE", 10, None))),
        (Root::Owned, true, None),
        (Root::Exclusive, true, None),
    ] {
        let input = flow(root, mutable, |callees| {
            vec![call(callees, 10, &[(0, Mode::Inout)])]
        });
        assert_eq!(verdict(input), expected, "{root:?} {mutable}");
    }
}

#[test]
fn a_borrow_local_on_a_copyable_local_blocks_writes_but_not_copies() {
    let open = Op::BorrowOpen {
        tail: Box::default(),
        borrow: 0,
        kind: BorrowKind::Shared,
        source: argument(0, 11),
    };
    // `borrow val x = n; take(n); m = n; val k = n`：前端接受。
    let input = flow(Root::Owned, true, |callees| {
        vec![
            open.clone(),
            call(callees, 20, &[(0, Mode::Own)]),
            Op::Move(0),
            Op::ReplaceFrom {
                source: argument(0, 40),
                to: 1,
            },
            Op::Transfer { from: 0, to: 3 },
            Op::BorrowUse(0),
            Op::BorrowClose(0),
        ]
    });
    assert_eq!(verdict(input), None);
    // `borrow val x = n; bumpi(&n)` 与 `n = 3`：前端 L0135，冲突标注借用局部的开启。
    for write in [
        (|callees: &mut Vec<Vec<Parameter>>| call(callees, 20, &[(0, Mode::Inout)]))
            as fn(&mut Vec<Vec<Parameter>>) -> Op,
        |_| Op::ReplaceFresh(0),
    ] {
        let input = flow(Root::Owned, true, |callees| {
            vec![
                open.clone(),
                write(callees),
                Op::BorrowUse(0),
                Op::BorrowClose(0),
            ]
        });
        assert_eq!(verdict(input), Some(("LOAN_CONFLICT", 20, Some(10))));
    }
}

#[test]
fn other_entries_still_reject_copyable_locals() {
    // 逐条诊断、清理计划等入口不表达复制，继续报告不支持。
    let input = flow(Root::Owned, true, |callees| {
        vec![call(callees, 10, &[(0, Mode::Own)])]
    });
    assert!(matches!(
        linear_diagnostics(&input),
        Err(Failure::Unsupported(_))
    ));
}

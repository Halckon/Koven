//! 独占借用局部（闭包捕获提案 L0）：mutating closure 绑定到局部时，被独占捕获的 `var` 在闭包值存活
//! 期间不能在闭包外读、写或借用（Guide 07 Mutating Closure，冲突沿用 L0135）。终止点由宿主放置；
//! 这里手工放置，检查内核在独占持有下的冲突、可写性与可用性判定。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, FieldPlace, Input, Local, Mode, Op, Parameter, Root, Span,
    Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{check_flow, linear_diagnostics};

/// 槽 0 为可变 Copyable 局部 `x`，槽 1 为可变移动专属局部 `h`，槽 2 为不可变 Copyable 局部 `c`，
/// 槽 3 为可变 Copyable 局部 `y`，槽 4 为不可变移动专属局部 `k`。
const X: usize = 0;
const H: usize = 1;
const C: usize = 2;
const Y: usize = 3;
const K: usize = 4;
/// 被调方：0 `read(borrow Int)`、1 `copy(own Int)`、2 `poke(inout Int)`、3 `look(borrow H)`。
const READ: usize = 0;
const COPY: usize = 1;
const POKE: usize = 2;
const LOOK: usize = 3;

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

fn open(borrow: usize, local: usize, pos: usize, exclusive: bool) -> (Op, usize) {
    (
        Op::BorrowOpen {
            tail: Box::default(),
            borrow,
            source: arg(local, pos),
            kind: if exclusive {
                BorrowKind::Exclusive
            } else {
                BorrowKind::Shared
            },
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
    let local = |ty, mutable| Local {
        ty,
        mutable,
        scoped: false,
        root: Root::Owned,
    };
    let parameter = |ty, mode| vec![Parameter { ty, mode }];
    Input {
        source_len: 100,
        types: vec![TypeClass::Copyable, TypeClass::PureMoveOnly],
        locals: vec![
            local(0, true),
            local(1, true),
            local(0, false),
            local(0, true),
            local(1, false),
        ],
        callees: vec![
            parameter(0, Mode::Shared),
            parameter(0, Mode::Own),
            parameter(0, Mode::Inout),
            parameter(1, Mode::Shared),
        ],
        blocks,
        entry: 0,
    }
}

/// 五个局部先初始化（区间 1–5），再执行给定操作。
fn initialized(ops: &[(Op, usize)]) -> Vec<(Op, usize)> {
    let mut all = vec![
        (Op::Init(X), 1),
        (Op::Init(H), 2),
        (Op::Init(C), 3),
        (Op::Init(Y), 4),
        (Op::Init(K), 5),
    ];
    all.extend(ops.iter().cloned());
    all
}

fn verdict(ops: &[(Op, usize)]) -> Result<(), Failure> {
    check_flow(input(vec![block(&initialized(ops), Edge::Return)]))
}

fn conflict(at_pos: usize, open: usize) -> Result<(), Failure> {
    Err(Failure::Reject {
        code: "LOAN_CONFLICT",
        local: X,
        span: at(at_pos),
        conflict: Some(at(open)),
    })
}

#[test]
fn an_exclusive_hold_blocks_reads_copies_and_writes_of_its_root() {
    let held = |access: (Op, usize)| {
        verdict(&[
            open(0, X, 10, true),
            access,
            (Op::BorrowUse(0), 30),
            (Op::BorrowClose(0), 31),
        ])
    };
    // `pi(x); a()`、`val y = x; a()`、`x = 5; a()`、`poke(&x); a()`：前端 L0135，主区间是外部访问。
    assert_eq!(held(call(READ, X, 20)), conflict(20, 10));
    assert_eq!(held(call(COPY, X, 20)), conflict(20, 10));
    assert_eq!(held((Op::Move(X), 20)), conflict(20, 10));
    assert_eq!(held((Op::Write(arg(X, 20)), 20)), conflict(20, 10));
    assert_eq!(held(call(POKE, X, 20)), conflict(20, 10));
    // `y = x`（Copyable 的移交与替换来源）是读取。
    assert_eq!(
        held((Op::Transfer { from: X, to: Y }, 20)),
        conflict(20, 10)
    );
    let replace = Op::ReplaceFrom {
        source: arg(X, 20),
        to: Y,
    };
    assert_eq!(held((replace, 20)), conflict(20, 10));
    // 其他根不受影响。
    assert_eq!(held(call(LOOK, H, 20)), Ok(()));
}

#[test]
fn an_exclusive_hold_ends_at_its_close() {
    // `a(); pi(x)`：最后使用之后关闭，之后的读写接受。
    assert_eq!(
        verdict(&[
            open(0, X, 10, true),
            (Op::BorrowUse(0), 15),
            (Op::BorrowClose(0), 16),
            call(READ, X, 20),
            (Op::Write(arg(X, 21)), 21),
        ]),
        Ok(())
    );
}

#[test]
fn exclusive_and_shared_holds_exclude_each_other() {
    // 共享持有期间开启独占持有，主区间在独占开启处。
    assert_eq!(
        verdict(&[
            open(0, X, 10, false),
            open(1, X, 20, true),
            (Op::BorrowClose(0), 30),
            (Op::BorrowClose(1), 31),
        ]),
        conflict(20, 10)
    );
    // 独占持有期间开启共享持有（`val b = { pi(x) }` 在 mutating `a` 存活期间形成）。
    assert_eq!(
        verdict(&[
            open(0, X, 10, true),
            open(1, X, 20, false),
            (Op::BorrowClose(0), 30),
            (Op::BorrowClose(1), 31),
        ]),
        conflict(20, 10)
    );
    // 两个独占持有。
    assert_eq!(
        verdict(&[
            open(0, X, 10, true),
            open(1, X, 20, true),
            (Op::BorrowClose(0), 30),
            (Op::BorrowClose(1), 31),
        ]),
        conflict(20, 10)
    );
}

#[test]
fn an_exclusive_hold_needs_a_writable_available_root() {
    // `val c = 0; { c = 1 }`：前端 L0134，按 Inout 实参的可写性判定。
    assert_eq!(
        verdict(&[open(0, C, 10, true), (Op::BorrowClose(0), 11)]),
        Err(Failure::Reject {
            code: "LOAN_IMMUTABLE",
            local: C,
            span: at(10),
            conflict: None,
        })
    );
    // 不可写先于不可用（同 Inout 实参）。
    assert_eq!(
        verdict(&[
            (Op::Move(K), 6),
            open(0, K, 10, true),
            (Op::BorrowClose(0), 11)
        ]),
        Err(Failure::Reject {
            code: "LOAN_IMMUTABLE",
            local: K,
            span: at(10),
            conflict: None,
        })
    );
    // 已移出的来源：L0131。
    assert_eq!(
        verdict(&[
            (Op::Move(H), 6),
            open(0, H, 10, true),
            (Op::BorrowClose(0), 11),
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
fn an_exclusive_hold_is_whole_root_and_only_checked_by_flow() {
    let field = FieldPlace {
        field: lang_frontend_kernel::input::Field {
            owner: 0,
            ty: 0,
            span: at(90),
        },
        access: lang_frontend_kernel::input::FieldAccess::Inline,
    };
    let mut ops = vec![open(0, X, 10, true), (Op::BorrowClose(0), 11)];
    if let Op::BorrowOpen { source, .. } = &mut ops[0].0 {
        source.field = Some(field);
    }
    assert!(matches!(verdict(&ops), Err(Failure::Invalid(_))));
    // Guide 07：mutating closure 只写本函数的局部 `var`；`inout` 形参根上的独占持有是宿主错误。
    let mut inout = input(vec![block(
        &initialized(&[open(0, X, 10, true), (Op::BorrowClose(0), 11)]),
        Edge::Return,
    )]);
    inout.locals[X].root = Root::Exclusive;
    assert!(matches!(check_flow(inout), Err(Failure::Invalid(_))));
    // 借用局部只由 `check_flow` 接纳，独占持有同样。
    assert!(matches!(
        linear_diagnostics(&input(vec![block(
            &initialized(&[open(0, X, 10, true), (Op::BorrowClose(0), 11)]),
            Edge::Return
        )])),
        Err(Failure::Unsupported(_))
    ));
}

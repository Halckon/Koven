//! K02（`linear_flow_diagnostics`）核心无 BTree 判定逻辑的有界形式化证明（Kani）。
//!
//! 说明：与 `cleanup/c03_kani.rs` 一致，Kani 0.68.0 对 `loan::check_call` 中的大值
//! `BTreeMap<(usize, Place), ActiveLoans>` 生成 CBMC IR 会触发 `TryFromIntError(PosOverflow)` ICE，
//! 因此本模块直接对 `single_returning_block`、`LinearCollector::observe`、`copyable`
//! 与 `borrowed_move_source` 做有界符号证明；端到端 `linear_flow_diagnostics` 行为由
//! `tests/linear_flow_diagnostics_contract.rs` 与 2,413 函数全仓 K02 影子对照验证。

use super::{LinearCollector, PriorEntry, PriorSite, PriorState, single_returning_block};
use crate::{
    Failure,
    input::{
        Argument, Block, BorrowKind, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
    },
    ownership::{FlowEvent, borrowed_move_source, copyable},
};

fn any_span() -> Span {
    let start: usize = kani::any();
    let end: usize = kani::any();
    kani::assume(start < end && end <= 32);
    Span { start, end }
}

fn any_root() -> Root {
    match kani::any::<u8>() % 3 {
        0 => Root::Owned,
        1 => Root::Shared,
        _ => Root::Exclusive,
    }
}

fn any_type_class() -> TypeClass {
    match kani::any::<u8>() % 5 {
        0 => TypeClass::PureMoveOnly,
        1 => TypeClass::LexicalResource,
        2 => TypeClass::Copyable,
        3 => TypeClass::Unknown,
        _ => TypeClass::Error,
    }
}

fn dummy_stmt(op: Op, span: Span) -> Statement {
    Statement { op, span }
}

/// `single_returning_block` 接受输入当且仅当恰好有 1 个基本块且其出口为 `Edge::Return`。
#[kani::proof]
#[kani::unwind(5)]
fn linear_single_returning_block_exact_admission() {
    let s = Span { start: 0, end: 1 };
    let count: u8 = kani::any();
    kani::assume(count <= 2);
    let edge_kind: u8 = kani::any();
    kani::assume(edge_kind < 3);
    let edge = match edge_kind {
        0 => Edge::Return,
        1 => Edge::Goto(0),
        _ => Edge::Branch(0, 0),
    };
    let blocks = match count {
        0 => vec![],
        1 => vec![Block {
            statements: vec![],
            edge,
            span: s,
        }],
        _ => vec![
            Block {
                statements: vec![],
                edge: Edge::Goto(1),
                span: s,
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: s,
            },
        ],
    };
    let input = Input {
        source_len: 32,
        types: vec![TypeClass::PureMoveOnly],
        locals: vec![],
        callees: vec![],
        entry: 0,
        blocks,
    };

    let res = single_returning_block(&input);
    let expected_ok = count == 1 && edge_kind == 0;
    assert_eq!(res.is_ok(), expected_ok);
    if !expected_ok {
        assert!(matches!(res, Err(Failure::Unsupported(_))));
    }
    std::mem::forget(input);
}

/// `LinearCollector::observe` 对任意区间与错误码严格保持：
/// 1) 仅 `MOVE_UNAVAILABLE`/`LOAN_UNAVAILABLE` 附带最近一次 `Moved` 区间；
/// 2) `Forget` 必清空 `prior_move`；
/// 3) `MOVE_BORROWED`/`LOAN_CONFLICT` 永不附带 `prior_move`。
#[kani::proof]
#[kani::unwind(24)]
fn linear_collector_tracks_prior_move_and_forgets_on_reinit() {
    let s_move1 = any_span();
    let s_rej1 = any_span();
    let s_rej2 = any_span();
    let s_move2 = any_span();
    let s_rej3 = any_span();

    let block = Block {
        statements: vec![
            dummy_stmt(Op::Move(0), s_move1),
            dummy_stmt(Op::Move(0), s_rej1),
            dummy_stmt(Op::ReplaceFresh(0), s_rej2),
            dummy_stmt(Op::Move(0), s_move2),
            dummy_stmt(Op::Move(0), s_rej3),
        ],
        edge: Edge::Return,
        span: Span { start: 0, end: 32 },
    };

    let code_kind: u8 = kani::any();
    kani::assume(code_kind < 4);
    let code = match code_kind {
        0 => "MOVE_UNAVAILABLE",
        1 => "LOAN_UNAVAILABLE",
        2 => "MOVE_BORROWED",
        _ => "LOAN_CONFLICT",
    };

    let mut collector = LinearCollector::new(1);
    collector.observe(&block, 0, FlowEvent::Moved(0, s_move1));
    collector.observe(&block, 1, FlowEvent::Rejected((s_rej1, 0, code, None)));
    collector.observe(&block, 2, FlowEvent::Forget(0));
    collector.observe(
        &block,
        2,
        FlowEvent::Rejected((s_rej2, 0, "MOVE_UNAVAILABLE", None)),
    );
    collector.observe(&block, 3, FlowEvent::Moved(0, s_move2));
    collector.observe(
        &block,
        4,
        FlowEvent::Rejected((s_rej3, 0, "LOAN_UNAVAILABLE", None)),
    );

    assert_eq!(collector.errors.len(), 3);
    let expected_first_prior = if code_kind < 2 { Some(s_move1) } else { None };
    assert_eq!(collector.errors[0].prior_move, expected_first_prior);
    assert_eq!(collector.errors[1].prior_move, None);
    assert_eq!(collector.errors[2].prior_move, Some(s_move2));
    std::mem::forget(block);
    std::mem::forget(collector);
}

/// `LinearCollector::observe` 的 `BorrowOpen` 重复抑制仅在同局部且前序拒绝落入 `BorrowOpen`
/// 语句区间内时生效，绝不误吞不同局部或区间外的独立拒绝。
#[kani::proof]
#[kani::unwind(24)]
fn linear_collector_suppresses_duplicate_borrow_open_iff_contained_same_local() {
    let prev_local: usize = usize::from(kani::any::<bool>());
    let open_local: usize = usize::from(kani::any::<bool>());
    let prev_span = any_span();
    let open_stmt_span = any_span();
    let open_src_span = any_span();
    let is_loan_unavail: bool = kani::any();
    let code = if is_loan_unavail {
        "LOAN_UNAVAILABLE"
    } else {
        "LOAN_CONFLICT"
    };

    let block = Block {
        statements: vec![
            dummy_stmt(Op::Move(prev_local), prev_span),
            dummy_stmt(
                Op::BorrowOpen {
                    borrow: 0,
                    source: Argument {
                        local: open_local,
                        span: open_src_span,
                        field: None,
                        element: None,
                        receiver: false,
                        name: None,
                    },
                    tail: Box::new([]),
                    kind: BorrowKind::Shared,
                },
                open_stmt_span,
            ),
        ],
        edge: Edge::Return,
        span: Span { start: 0, end: 32 },
    };

    let mut collector = LinearCollector::new(2);
    collector.observe(
        &block,
        0,
        FlowEvent::Rejected((prev_span, prev_local, "LOAN_UNAVAILABLE", None)),
    );
    collector.observe(
        &block,
        1,
        FlowEvent::Rejected((open_src_span, open_local, code, None)),
    );

    let should_suppress = is_loan_unavail
        && prev_local == open_local
        && open_stmt_span.start <= prev_span.start
        && prev_span.end <= open_stmt_span.end;
    assert_eq!(collector.errors.len(), if should_suppress { 1 } else { 2 });
    std::mem::forget(block);
    std::mem::forget(collector);
}

/// `copyable` 与 `borrowed_move_source` 在所有 `(TypeClass, Root, Op)` 组合下满足：
/// - `Copyable` 局部在任何根种类上永不触发 `MOVE_BORROWED` 或 `ILLEGAL_OWNED_CAPTURE`；
/// - 非 `Owned` 的非 `Copyable` 根对 `Move`/`Transfer`/`BindOwn`/`ReplaceFrom` 必报 `MOVE_BORROWED`，
///   对 `MoveCapture` 必报 `ILLEGAL_OWNED_CAPTURE`；
/// - `Owned` 根永不触发 `borrowed_move_source`。
#[kani::proof]
#[kani::unwind(5)]
fn linear_copyable_and_borrowed_move_source_exact_rules() {
    let class = any_type_class();
    let root = any_root();
    let op_kind: u8 = kani::any();
    kani::assume(op_kind < 5);
    let s = any_span();
    let op = match op_kind {
        0 => Op::Move(0),
        1 => Op::MoveCapture(0),
        2 => Op::Transfer { from: 0, to: 0 },
        3 => Op::BindOwn { from: 0, to: 0 },
        _ => Op::ReplaceFrom {
            source: Argument {
                local: 0,
                span: s,
                field: None,
                element: None,
                receiver: false,
                name: None,
            },
            to: 0,
        },
    };
    let stmt = dummy_stmt(op, s);

    let input = Input {
        source_len: 32,
        types: vec![class],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root,
            mutable: false,
        }],
        callees: vec![],
        entry: 0,
        blocks: vec![],
    };

    assert_eq!(copyable(&input, 0), class == TypeClass::Copyable);

    let borrowed = borrowed_move_source(&input, &stmt);
    if root != Root::Owned && class != TypeClass::Copyable {
        let Some((local, span, code)) = borrowed else {
            panic!("expected borrowed move rejection");
        };
        assert_eq!(local, 0);
        assert_eq!(span, s);
        if op_kind == 1 {
            assert_eq!(code.as_bytes()[0], b'I');
            assert_eq!(code.len(), "ILLEGAL_OWNED_CAPTURE".len());
        } else {
            assert_eq!(code.as_bytes()[0], b'M');
            assert_eq!(code.len(), "MOVE_BORROWED".len());
        }
    } else {
        assert!(borrowed.is_none());
    }
    std::mem::forget(input);
}

/// `PriorEntry::admit` 多块先前移动格的不变量证明：
/// 1) 同一状态二次入队必被幂等拦截（返回 `None`），保证每块最多入队 3 次；
/// 2) 两个不同 `Moved(site)` 入队必合流为 `PriorState::Unknown`，避免错误合并多来源移动点；
/// 3) `Available` 与不可用通道正交，绝不污染或清除已记录的 `Moved(site)`。
#[kani::proof]
#[kani::unwind(6)]
fn linear_prior_entry_lattice_monotone_and_exact() {
    let s1 = PriorSite {
        block: usize::from(kani::any::<bool>()),
        statement: usize::from(kani::any::<bool>()),
        span: any_span(),
    };
    let s2 = PriorSite {
        block: usize::from(kani::any::<bool>()),
        statement: usize::from(kani::any::<bool>()),
        span: any_span(),
    };

    let mut entry = PriorEntry::default();
    assert_eq!(
        entry.admit(PriorState::Available),
        Some(PriorState::Available)
    );
    assert_eq!(entry.admit(PriorState::Available), None);

    assert_eq!(
        entry.admit(PriorState::Moved(s1)),
        Some(PriorState::Moved(s1))
    );
    assert_eq!(entry.admit(PriorState::Moved(s1)), None);

    let second = entry.admit(PriorState::Moved(s2));
    if s1 == s2 {
        assert_eq!(second, None);
    } else {
        assert_eq!(second, Some(PriorState::Unknown));
        assert_eq!(entry.admit(PriorState::Unknown), None);
        assert_eq!(entry.admit(PriorState::Moved(s1)), None);
    }
}

/// `select_loop_backedge_keeper` 严格遵守循环回边保留策略：
/// 1) 绝不选中自然循环外（如早退分支）或 `LOAN_UNAVAILABLE` 候选；
/// 2) 优先保留自然循环内 `prior_move == Some(span)` 的自指重复边移动点；
/// 3) 同类候选按源码区间 `(start, end)` 取最早者。
#[kani::proof]
#[kani::unwind(20)]
fn linear_loop_backedge_keeper_prefers_self_prior_move_in_natural_loop() {
    use super::{LinearRejection, select_loop_backedge_keeper};

    let s0 = any_span();
    let s1 = any_span();
    kani::assume(s0 != s1);

    let nat0: bool = kani::any();
    let nat1: bool = kani::any();
    let move0: bool = kani::any();
    let move1: bool = kani::any();
    let self0: bool = kani::any();
    let self1: bool = kani::any();

    let r0 = LinearRejection {
        statement: 0,
        code: if move0 {
            "MOVE_UNAVAILABLE"
        } else {
            "LOAN_UNAVAILABLE"
        },
        local: 0,
        span: s0,
        conflict: None,
        prior_move: if self0 { Some(s0) } else { Some(s1) },
    };
    let r1 = LinearRejection {
        statement: 1,
        code: if move1 {
            "MOVE_UNAVAILABLE"
        } else {
            "LOAN_UNAVAILABLE"
        },
        local: 0,
        span: s1,
        conflict: None,
        prior_move: if self1 { Some(s1) } else { Some(s0) },
    };

    let rows = [(nat0, r0), (nat1, r1)];
    let picked = select_loop_backedge_keeper(&[0, 1], |i| (rows[i].0, &rows[i].1));

    let elig0 = nat0 && move0;
    let elig1 = nat1 && move1;
    let pref0 = elig0 && self0;
    let pref1 = elig1 && self1;

    let expected = if pref0 && pref1 {
        if (s0.start, s0.end) < (s1.start, s1.end) {
            Some(0)
        } else {
            Some(1)
        }
    } else if pref0 {
        Some(0)
    } else if pref1 {
        Some(1)
    } else if elig0 && elig1 {
        if (s0.start, s0.end) < (s1.start, s1.end) {
            Some(0)
        } else {
            Some(1)
        }
    } else if elig0 {
        Some(0)
    } else if elig1 {
        Some(1)
    } else {
        None
    };

    assert_eq!(picked, expected);
}

/// `select_loop_backedge_keeper` 对候选排列顺序不敏感（不同区间下交换候选顺序必返回同一拒绝）。
#[kani::proof]
#[kani::unwind(20)]
fn linear_loop_backedge_keeper_is_permutation_invariant() {
    use super::{LinearRejection, select_loop_backedge_keeper};

    let s0 = any_span();
    let s1 = any_span();
    kani::assume(s0 != s1);

    let nat0: bool = kani::any();
    let nat1: bool = kani::any();
    let move0: bool = kani::any();
    let move1: bool = kani::any();
    let self0: bool = kani::any();
    let self1: bool = kani::any();

    let r0 = LinearRejection {
        statement: 0,
        code: if move0 {
            "MOVE_UNAVAILABLE"
        } else {
            "LOAN_UNAVAILABLE"
        },
        local: 0,
        span: s0,
        conflict: None,
        prior_move: if self0 { Some(s0) } else { None },
    };
    let r1 = LinearRejection {
        statement: 1,
        code: if move1 {
            "MOVE_UNAVAILABLE"
        } else {
            "LOAN_UNAVAILABLE"
        },
        local: 0,
        span: s1,
        conflict: None,
        prior_move: if self1 { Some(s1) } else { None },
    };

    let rows = [(nat0, r0), (nat1, r1)];
    let forward = select_loop_backedge_keeper(&[0, 1], |i| (rows[i].0, &rows[i].1));
    let reversed = select_loop_backedge_keeper(&[1, 0], |i| (rows[i].0, &rows[i].1));
    assert_eq!(forward, reversed);
}

/// `PriorEntry::admit` 对任意 5 步符号状态序列至多放行 3 次（`Available` 1 次 + 不可用通道至多 2 次），
/// 为多块先前移动工作表提供有界终止上界。
#[kani::proof]
#[kani::unwind(8)]
fn linear_prior_entry_admits_at_most_three_times_for_arbitrary_sequence() {
    let mut entry = PriorEntry::default();
    let mut admitted = 0usize;
    let mut step = 0usize;
    while step < 5 {
        let kind: u8 = kani::any();
        kani::assume(kind < 3);
        let state = match kind {
            0 => PriorState::Available,
            1 => PriorState::Moved(PriorSite {
                block: usize::from(kani::any::<bool>()),
                statement: usize::from(kani::any::<bool>()),
                span: any_span(),
            }),
            _ => PriorState::Unknown,
        };
        if entry.admit(state).is_some() {
            admitted += 1;
        }
        step += 1;
    }
    assert!(admitted <= 3);
}

/// `select_loop_backedge_keeper` 在 3 候选符号输入下满足三元排列不变性与重复候选幂等性。
#[kani::proof]
#[kani::unwind(20)]
fn linear_loop_backedge_keeper_three_candidates_idempotent_and_order_independent() {
    use super::{LinearRejection, select_loop_backedge_keeper};

    let s0 = any_span();
    let s1 = any_span();
    let s2 = any_span();
    kani::assume(s0 != s1 && s1 != s2 && s0 != s2);

    let make = |stmt: usize, span: Span| -> (bool, LinearRejection) {
        let in_nat: bool = kani::any();
        let is_move: bool = kani::any();
        let is_self: bool = kani::any();
        (
            in_nat,
            LinearRejection {
                statement: stmt,
                code: if is_move {
                    "MOVE_UNAVAILABLE"
                } else {
                    "LOAN_UNAVAILABLE"
                },
                local: 0,
                span,
                conflict: None,
                prior_move: if is_self { Some(span) } else { None },
            },
        )
    };

    let rows = [make(0, s0), make(1, s1), make(2, s2)];
    let p012 = select_loop_backedge_keeper(&[0, 1, 2], |i| (rows[i].0, &rows[i].1));
    let p210 = select_loop_backedge_keeper(&[2, 1, 0], |i| (rows[i].0, &rows[i].1));
    let p120 = select_loop_backedge_keeper(&[1, 2, 0], |i| (rows[i].0, &rows[i].1));
    let dup = select_loop_backedge_keeper(&[0, 1, 2, 1], |i| (rows[i].0, &rows[i].1));

    assert_eq!(p012, p210);
    assert_eq!(p012, p120);
    assert_eq!(p012, dup);
}

/// 空候选切片，或所有候选均不在自然循环内 / 均为 `LOAN_UNAVAILABLE` 时，
/// `select_loop_backedge_keeper` 必返回 `None`。
#[kani::proof]
#[kani::unwind(12)]
fn linear_loop_backedge_keeper_empty_or_non_natural_returns_none() {
    use super::{LinearRejection, select_loop_backedge_keeper};

    let s0 = any_span();
    let s1 = any_span();
    let r0 = LinearRejection {
        statement: 0,
        code: if kani::any() {
            "MOVE_UNAVAILABLE"
        } else {
            "LOAN_UNAVAILABLE"
        },
        local: 0,
        span: s0,
        conflict: None,
        prior_move: Some(s0),
    };
    let r1 = LinearRejection {
        statement: 1,
        code: "LOAN_UNAVAILABLE",
        local: 0,
        span: s1,
        conflict: None,
        prior_move: Some(s1),
    };
    let rows = [(false, r0), (kani::any::<bool>(), r1)];

    assert_eq!(
        select_loop_backedge_keeper(&[], |i| (rows[i].0, &rows[i].1)),
        None
    );
    assert_eq!(
        select_loop_backedge_keeper(&[0, 1], |i| (rows[i].0, &rows[i].1)),
        None
    );
}

/// 在干净的 `LinearCollector` 上执行 `FlowEvent::Forget` 不产生错误，且后续 `MOVE_UNAVAILABLE` 必无 `prior_move`。
#[kani::proof]
#[kani::unwind(24)]
fn linear_collector_forget_unknown_or_clean_local_is_noop() {
    let local: usize = usize::from(kani::any::<bool>());
    let s_rej = any_span();
    let block = Block {
        statements: vec![dummy_stmt(Op::Move(local), s_rej)],
        edge: Edge::Return,
        span: Span { start: 0, end: 32 },
    };

    let mut collector = LinearCollector::new(2);
    collector.observe(&block, 0, FlowEvent::Forget(local));
    assert!(collector.errors.is_empty());

    collector.observe(
        &block,
        0,
        FlowEvent::Rejected((s_rej, local, "MOVE_UNAVAILABLE", None)),
    );
    assert_eq!(collector.errors.len(), 1);
    assert_eq!(collector.errors[0].prior_move, None);
    std::mem::forget(block);
    std::mem::forget(collector);
}

/// 任何非 `MOVE_UNAVAILABLE`/`LOAN_UNAVAILABLE` 的拒绝码即使紧跟同局部 `Moved` 事件，
/// `LinearCollector::observe` 也绝不附带 `prior_move`。
#[kani::proof]
#[kani::unwind(24)]
fn linear_collector_non_move_code_ignores_prior_move() {
    let s_move = any_span();
    let s_rej = any_span();
    let block = Block {
        statements: vec![
            dummy_stmt(Op::Move(0), s_move),
            dummy_stmt(Op::Move(0), s_rej),
        ],
        edge: Edge::Return,
        span: Span { start: 0, end: 32 },
    };
    let code = match kani::any::<u8>() % 3 {
        0 => "MOVE_BORROWED",
        1 => "LOAN_CONFLICT",
        _ => "ILLEGAL_OWNED_CAPTURE",
    };

    let mut collector = LinearCollector::new(1);
    collector.observe(&block, 0, FlowEvent::Moved(0, s_move));
    collector.observe(&block, 1, FlowEvent::Rejected((s_rej, 0, code, None)));

    assert_eq!(collector.errors.len(), 1);
    assert_eq!(collector.errors[0].prior_move, None);
    std::mem::forget(block);
    std::mem::forget(collector);
}

/// `PriorEntry::admit` 中 `PriorState::Unknown` 是不可用通道的吸收元：
/// 一旦入队 `Unknown`，后续任意 `Moved` 或 `Unknown` 均返回 `None`，但正交的 `Available` 仍可入队一次。
#[kani::proof]
#[kani::unwind(6)]
fn linear_prior_entry_unknown_is_absorbing() {
    let site = PriorSite {
        block: usize::from(kani::any::<bool>()),
        statement: usize::from(kani::any::<bool>()),
        span: any_span(),
    };
    let mut entry = PriorEntry::default();
    assert_eq!(entry.admit(PriorState::Unknown), Some(PriorState::Unknown));
    assert_eq!(entry.admit(PriorState::Unknown), None);
    assert_eq!(entry.admit(PriorState::Moved(site)), None);
    assert_eq!(
        entry.admit(PriorState::Available),
        Some(PriorState::Available)
    );
    assert_eq!(entry.admit(PriorState::Available), None);
}

/// 连续两次执行 `FlowEvent::Forget` 保持幂等：不产生错误且后续 `MOVE_UNAVAILABLE` 无 `prior_move`。
#[kani::proof]
#[kani::unwind(24)]
fn linear_collector_repeated_forget_is_idempotent() {
    let local: usize = usize::from(kani::any::<bool>());
    let s_move = any_span();
    let s_rej = any_span();
    let block = Block {
        statements: vec![
            dummy_stmt(Op::Move(local), s_move),
            dummy_stmt(Op::Move(local), s_rej),
        ],
        edge: Edge::Return,
        span: Span { start: 0, end: 32 },
    };

    let mut collector = LinearCollector::new(2);
    collector.observe(&block, 0, FlowEvent::Moved(local, s_move));
    collector.observe(&block, 0, FlowEvent::Forget(local));
    collector.observe(&block, 0, FlowEvent::Forget(local));
    assert!(collector.errors.is_empty());

    collector.observe(
        &block,
        1,
        FlowEvent::Rejected((s_rej, local, "MOVE_UNAVAILABLE", None)),
    );
    assert_eq!(collector.errors.len(), 1);
    assert_eq!(collector.errors[0].prior_move, None);
    std::mem::forget(block);
    std::mem::forget(collector);
}

/// 空基本块或单块 `Edge::Goto` 输入必被 `single_returning_block` 拒绝（`Unsupported`）。
#[kani::proof]
#[kani::unwind(4)]
fn linear_single_returning_block_rejects_empty_and_goto() {
    let is_empty: bool = kani::any();
    let blocks = if is_empty {
        vec![]
    } else {
        vec![Block {
            statements: vec![],
            edge: Edge::Goto(0),
            span: Span { start: 0, end: 1 },
        }]
    };
    let input = Input {
        source_len: 8,
        types: vec![TypeClass::PureMoveOnly],
        locals: vec![],
        callees: vec![],
        entry: 0,
        blocks,
    };
    assert!(matches!(
        single_returning_block(&input),
        Err(Failure::Unsupported(_))
    ));
    std::mem::forget(input);
}

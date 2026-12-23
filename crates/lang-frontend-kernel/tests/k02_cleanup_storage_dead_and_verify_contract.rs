//! P1 / C03 `StorageDead`、`CallUnit` `Own` 实参交付与 `trace::Replay::verify` 契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：验证显式寿命槽 `StorageDead` 清理计划、
//! 调用 `Mode::Own` 实参的 `Disposition::Own { argument }` 序号记录，以及 `Replay::verify`
//! 对精确轨迹接受与篡改轨迹 fail-closed `Failure::Invalid` 的判定。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::{
    flow_flags,
    trace::{self, Disposition, Replay},
};
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn whole(local: usize, span: Span) -> Argument {
    Argument {
        local,
        span,
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

fn owned_local(ty: usize, scoped: bool, mutable: bool) -> Local {
    Local {
        ty,
        scoped,
        root: Root::Owned,
        mutable,
    }
}

#[test]
fn c03_scoped_storage_dead_emits_storage_dead_disposition_and_storage_ends_plan() {
    let input = Input {
        source_len: 64,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![owned_local(0, true, false)],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::StorageLive(0),
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::Init(0),
                    span: sp(6, 10),
                },
                Statement {
                    op: Op::StorageDead(0),
                    span: sp(12, 16),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 24),
        }],
    };

    let traces = trace::all_returns(&input).expect("scoped storage traces");
    let events = &traces[&vec![0]];
    assert_eq!(events.len(), 1);
    assert_eq!(
        (events[0].owner, events[0].disposition, events[0].statement),
        (0, Disposition::StorageDead, 2)
    );

    let plan = flow_flags(&input).expect("scoped storage flow flags");
    assert!(plan.returns.get(&0).is_none_or(Vec::is_empty));
    let ended = &plan.storage_ends[&(0, 2)];
    assert_eq!(ended.owner, 0);
    assert!(ended.always_owned);
}

#[test]
fn c03_call_own_argument_emits_own_disposition_with_argument_index() {
    // 实参 0 为 PureMoveOnly（Mode::Shared），实参 1 为 LexicalResource（Mode::Own），返回处不再析构。
    let input = Input {
        source_len: 64,
        types: vec![TypeClass::PureMoveOnly, TypeClass::LexicalResource],
        callees: vec![vec![
            Parameter {
                ty: 0,
                mode: Mode::Shared,
            },
            Parameter {
                ty: 1,
                mode: Mode::Own,
            },
        ]],
        locals: vec![owned_local(0, false, false), owned_local(1, false, false)],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::Init(1),
                    span: sp(6, 10),
                },
                Statement {
                    op: Op::CallUnit {
                        callee: 0,
                        arguments: vec![whole(0, sp(12, 16)), whole(1, sp(18, 22))],
                        reserved_receiver: false,
                    },
                    span: sp(12, 24),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 32),
        }],
    };

    let traces = trace::all_returns(&input).expect("call own traces");
    let events = &traces[&vec![0]];
    assert_eq!(events.len(), 1);
    assert_eq!(
        (events[0].owner, events[0].disposition),
        (1, Disposition::Own { argument: 1 })
    );

    let plan = flow_flags(&input).expect("call own flow flags");
    assert!(plan.returns.get(&0).is_none_or(Vec::is_empty));
}

#[test]
fn c03_trace_replay_verify_accepts_exact_and_rejects_tampered_trace() {
    let input = Input {
        source_len: 64,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![owned_local(0, false, false)],
        entry: 0,
        blocks: vec![Block {
            statements: vec![Statement {
                op: Op::Init(0),
                span: sp(0, 4),
            }],
            edge: Edge::Return,
            span: sp(0, 16),
        }],
    };

    let replay = Replay::new(&input).expect("valid replay");
    let events = replay.replay(&[0]).expect("replay single block");
    assert_eq!(events.len(), 1);
    assert_eq!(replay.verify(&[0], &events), Ok(()));

    // 篡改 disposition 或截断事件序列均须 fail-closed 返回 Failure::Invalid。
    let mut wrong_disp = events.clone();
    wrong_disp[0].disposition = Disposition::Move;
    assert!(matches!(
        replay.verify(&[0], &wrong_disp),
        Err(Failure::Invalid(_))
    ));
    assert!(matches!(replay.verify(&[0], &[]), Err(Failure::Invalid(_))));
}

//! P1 / C03 `cleanup::flow_flags` 与 `cleanup::trace::all_returns` 菱形、逆声明序与覆写契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：直接核对条件析构标志、双根逆声明序释放以及
//! `ReplaceFresh` 覆写事件在 `trace::all_returns` 与 `flow_flags` 之间的精确一致。

use lang_frontend_kernel::cleanup::{
    flow_flags,
    trace::{self, Disposition},
};
use lang_frontend_kernel::input::{
    Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
};

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn lexical_local(mutable: bool) -> Local {
    Local {
        ty: 0,
        scoped: false,
        root: Root::Owned,
        mutable,
    }
}

#[test]
fn c03_diamond_conditional_move_emits_conditional_return_drop_and_flag_clear() {
    // 入口初始化 slot 0；左臂（block 1）移出 slot 0，右臂（block 2）保留；合流出口（block 3）返回。
    let input = Input {
        source_len: 64,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![lexical_local(false)],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                }],
                edge: Edge::Branch(1, 2),
                span: sp(0, 8),
            },
            Block {
                statements: vec![Statement {
                    op: Op::Move(0),
                    span: sp(10, 14),
                }],
                edge: Edge::Goto(3),
                span: sp(10, 18),
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(3),
                span: sp(20, 24),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: sp(26, 32),
            },
        ],
    };

    let traces = trace::all_returns(&input).expect("diamond traces");
    assert_eq!(traces.len(), 2);
    let moved = &traces[&vec![0, 1, 3]];
    assert_eq!(moved.len(), 1);
    assert_eq!(
        (moved[0].owner, moved[0].disposition),
        (0, Disposition::Move)
    );
    let kept = &traces[&vec![0, 2, 3]];
    assert_eq!(kept.len(), 1);
    assert_eq!(
        (kept[0].owner, kept[0].disposition),
        (0, Disposition::Return)
    );

    let plan = flow_flags(&input).expect("diamond flow flags");
    let exit_drops = &plan.returns[&3];
    assert_eq!(exit_drops.len(), 1);
    assert_eq!(exit_drops[0].owner, 0);
    assert!(!exit_drops[0].always_owned);

    // 左臂（block 1）必须发出 owned=false 清标志写操作。
    let arm_writes = &plan.writes[&1];
    assert!(arm_writes.iter().any(|w| w.owner == 0 && !w.owned));
}

#[test]
fn c03_two_roots_drop_in_reverse_declaration_order_unconditionally() {
    let input = Input {
        source_len: 64,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![lexical_local(false), lexical_local(false)],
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
            ],
            edge: Edge::Return,
            span: sp(0, 24),
        }],
    };

    let traces = trace::all_returns(&input).expect("two-root traces");
    let events = &traces[&vec![0]];
    assert_eq!(events.len(), 2);
    assert_eq!(
        (events[0].owner, events[0].disposition),
        (1, Disposition::Return)
    );
    assert_eq!(
        (events[1].owner, events[1].disposition),
        (0, Disposition::Return)
    );

    let plan = flow_flags(&input).expect("two-root flow flags");
    let drops = &plan.returns[&0];
    assert_eq!(drops.len(), 2);
    assert_eq!((drops[0].owner, drops[0].always_owned), (1, true));
    assert_eq!((drops[1].owner, drops[1].always_owned), (0, true));
}

#[test]
fn c03_live_overwrite_emits_overwrite_then_return_with_distinct_sites() {
    let input = Input {
        source_len: 64,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![lexical_local(true)],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                },
                Statement {
                    op: Op::ReplaceFresh(0),
                    span: sp(8, 14),
                },
            ],
            edge: Edge::Return,
            span: sp(0, 24),
        }],
    };

    let traces = trace::all_returns(&input).expect("overwrite traces");
    let events = &traces[&vec![0]];
    assert_eq!(events.len(), 2);
    assert_eq!(
        (
            events[0].owner,
            events[0].disposition,
            events[0].instance.occurrence
        ),
        (0, Disposition::Overwrite, 1)
    );
    assert_eq!(
        (
            events[1].owner,
            events[1].disposition,
            events[1].instance.occurrence
        ),
        (0, Disposition::Return, 1)
    );
    assert_ne!(events[0].instance.site, events[1].instance.site);

    let plan = flow_flags(&input).expect("overwrite flow flags");
    let overwrite = &plan.overwrites[&(0, 1)];
    assert_eq!(overwrite.owner, 0);
    assert!(overwrite.always_owned);
    assert_eq!(overwrite.origins.len(), 1);
}

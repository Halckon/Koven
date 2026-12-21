//! `cleanup::trace` 的 `replay`、`all_returns` 与 `verify` 契约验证（SPEC-1136）。

use lang_frontend_kernel::cleanup::trace::{
    Disposition, Event, Instance, all_returns, replay, verify,
};
use lang_frontend_kernel::input::{
    Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
};

const S: Span = Span { start: 0, end: 8 };

fn lex_input(locals: usize, scoped: bool, blocks: Vec<Block>) -> Input {
    Input {
        source_len: 32,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![
            Local {
                ty: 0,
                scoped,
                root: Root::Owned,
                mutable: true,
            };
            locals
        ],
        entry: 0,
        blocks,
    }
}

#[test]
fn trace_verify_accepts_replay_and_rejects_tampered_events() {
    let input = lex_input(
        2,
        false,
        vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: S,
                },
                Statement {
                    op: Op::Init(1),
                    span: S,
                },
            ],
            edge: Edge::Return,
            span: S,
        }],
    );

    let events = replay(&input, &[0]).expect("replay should succeed");
    assert_eq!(events.len(), 2);
    assert_eq!(verify(&input, &[0], &events), Ok(()));

    // 与 all_returns 对应路径完全一致。
    let all = all_returns(&input).expect("all_returns should succeed");
    assert_eq!(all.get(&vec![0]), Some(&events));

    // 1. 交换顺序 -> 拒绝
    let mut swapped = events.clone();
    swapped.swap(0, 1);
    assert!(verify(&input, &[0], &swapped).is_err());

    // 2. 缺失事件 -> 拒绝
    let mut truncated = events.clone();
    truncated.pop();
    assert!(verify(&input, &[0], &truncated).is_err());

    // 3. 多余事件 -> 拒绝
    let mut extra = events.clone();
    extra.push(events[0]);
    assert!(verify(&input, &[0], &extra).is_err());

    // 4. 篡改 Disposition -> 拒绝
    let mut bad_disp = events.clone();
    bad_disp[0].disposition = Disposition::Overwrite;
    assert!(verify(&input, &[0], &bad_disp).is_err());

    // 5. 篡改 Instance::occurrence -> 拒绝
    let mut bad_occ = events;
    bad_occ[0].instance.occurrence = 2;
    assert!(verify(&input, &[0], &bad_occ).is_err());
}

#[test]
fn trace_replay_tracks_distinct_loop_occurrences_while_all_returns_rejects_cycle() {
    let input = lex_input(
        1,
        true,
        vec![
            Block {
                statements: vec![],
                edge: Edge::Branch(1, 2),
                span: S,
            },
            Block {
                statements: vec![
                    Statement {
                        op: Op::StorageLive(0),
                        span: S,
                    },
                    Statement {
                        op: Op::Init(0),
                        span: S,
                    },
                    Statement {
                        op: Op::StorageDead(0),
                        span: S,
                    },
                ],
                edge: Edge::Goto(0),
                span: S,
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: S,
            },
        ],
    );

    // 显式展开两轮循环：occurrence 依次为 0 与 1。
    let path = [0, 1, 0, 1, 0, 2];
    let events: Vec<Event> = replay(&input, &path).expect("two-iteration replay");
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].disposition, Disposition::StorageDead);
    assert_eq!(events[1].disposition, Disposition::StorageDead);
    assert_eq!(
        events[0].instance,
        Instance {
            site: lang_frontend_kernel::cleanup::ResourceId {
                block: 1,
                init_index: 1
            },
            occurrence: 1,
        }
    );
    assert_eq!(
        events[1].instance,
        Instance {
            site: lang_frontend_kernel::cleanup::ResourceId {
                block: 1,
                init_index: 1
            },
            occurrence: 2,
        }
    );
    assert_eq!(verify(&input, &path, &events), Ok(()));
    assert!(all_returns(&input).is_err());
}

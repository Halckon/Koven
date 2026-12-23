use super::reinitialized;
use crate::input::{Argument, Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass};

fn dummy_span() -> Span {
    Span { start: 0, end: 1 }
}

fn dummy_arg(local: usize) -> Argument {
    Argument {
        local,
        span: dummy_span(),
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

fn any_op(target: usize) -> (Op, bool) {
    match kani::any::<u8>() % 9 {
        0 => (Op::Init(target), true),
        1 => (Op::ReplaceFresh(target), true),
        2 => (
            Op::ReplaceFrom {
                source: dummy_arg(1),
                to: target,
            },
            true,
        ),
        3 => (
            Op::Transfer {
                from: 1,
                to: target,
            },
            true,
        ),
        4 => (
            Op::BindOwn {
                from: 1,
                to: target,
            },
            true,
        ),
        5 => (Op::Move(target), false),
        6 => (Op::MoveCapture(target), false),
        7 => (Op::StorageLive(target), false),
        _ => (Op::StorageDead(target), false),
    }
}

#[kani::proof]
fn loop_order_reinitialized_exact_single_following_stmt() {
    let target: usize = usize::from(kani::any::<bool>());
    let queried: usize = usize::from(kani::any::<bool>());
    let (op, is_reinit_op) = any_op(target);

    let input = Input {
        source_len: 10,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            },
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            },
        ],
        callees: vec![],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Move(queried),
                    span: dummy_span(),
                },
                Statement {
                    op,
                    span: dummy_span(),
                },
            ],
            edge: Edge::Return,
            span: dummy_span(),
        }],
    };

    // 第 0 条语句之后只有第 1 条语句：仅当 op 为五种重初始化操作之一且目标 == queried 时返回 true。
    assert_eq!(
        reinitialized(&input, 0, 0, queried),
        is_reinit_op && target == queried
    );
    // 最后一条语句之后没有任何语句，必返回 false。
    assert!(!reinitialized(&input, 0, 1, queried));
}

/// 证明 `natural_loop` 对任意 4 块单回边图满足：
/// 1. `header` 与 `source` 恒属于自然循环；
/// 2. 仅指向 `header` 的外部前驱块（preheader，不经非 `header` 路径到达 `source`）绝不被纳入自然循环。
#[kani::proof]
#[kani::unwind(8)]
fn loop_order_natural_loop_contains_header_and_source_and_excludes_preheader() {
    use super::natural_loop;

    // 4 块图：0 = preheader (仅连向 1 = header)，1 = header，2 = body，3 = optional latch。
    let use_latch: bool = kani::any();
    let preds: Vec<Vec<usize>> = if use_latch {
        vec![
            vec![],     // 0: preheader，无前驱
            vec![0, 3], // 1: header，前驱为 preheader(0) 与回边源 latch(3)
            vec![1],    // 2: body，前驱为 header(1)
            vec![2],    // 3: latch，前驱为 body(2)
        ]
    } else {
        vec![
            vec![],     // 0: preheader
            vec![0, 2], // 1: header，回边源为 body(2)
            vec![1],    // 2: body
            vec![1],    // 3: exit，不在回边可达前驱内
        ]
    };
    let source = if use_latch { 3 } else { 2 };
    let inside = natural_loop(&preds, source, 1);

    assert!(!inside[0]); // preheader 绝不在自然循环内
    assert!(inside[1]); // header 恒在自然循环内
    assert!(inside[2]); // body 恒在自然循环内
    assert_eq!(inside[3], use_latch); // latch 仅在作为回边源时属于自然循环
}

/// 证明 `quiet_exits` 仅对位于 `quiet` 且循环体入口 `body` 拥有唯一条件前驱的循环头给出正常出口：
/// - `header` 不在 `quiet` 时返回空；
/// - `header` 在 `quiet` 且条件块分支为 `(body, exit)` 或 `(exit, body)` 时精确返回 `[(header, Some(exit))]`；
/// - 条件块为无出口 `Edge::Goto(body)`（无限 `loop`）时返回 `[(header, None)]`。
#[kani::proof]
#[kani::unwind(6)]
fn loop_order_quiet_exits_exact_single_condition_predecessor_contract() {
    use super::quiet_exits;

    let is_quiet: bool = kani::any();
    let has_exit: bool = kani::any();
    let swap_arms: bool = kani::any();
    let span = dummy_span();

    let cond_edge = if !has_exit {
        Edge::Goto(2)
    } else if swap_arms {
        Edge::Branch(3, 2)
    } else {
        Edge::Branch(2, 3)
    };

    // 0 -> 1 (header/cond), 1 -> cond_edge, 2 -> 1 (body backedge), 3 -> Return (exit)
    let input = Input {
        source_len: 4,
        types: vec![],
        locals: vec![],
        callees: vec![],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![],
                edge: Edge::Goto(1),
                span,
            },
            Block {
                statements: vec![],
                edge: cond_edge,
                span,
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(1),
                span,
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span,
            },
        ],
    };

    let preds = [vec![], vec![0, 2], vec![1], vec![1]];
    let quiet: &[usize] = if is_quiet { &[1] } else { &[] };
    let exits = quiet_exits(&input, quiet, &[(1, 2)], &preds);

    if !is_quiet {
        assert!(exits.is_empty());
    } else if has_exit {
        assert_eq!(exits, vec![(1, Some(3))]);
    } else {
        assert_eq!(exits, vec![(1, None)]);
    }
}

/// 证明嵌套自然循环的包含关系：在 5 块嵌套循环图（`0 -> 1(outer) -> 2(inner) -> 3(inner_body) -> 2`，
/// `2 -> 4(outer_latch) -> 1`，可选 `3 -> 4` 跳出内层回外层）中，内层自然循环恒为外层自然循环的真子集，
/// 且外层 preheader `0` 恒被两者排除。
#[kani::proof]
#[kani::unwind(7)]
fn loop_order_natural_loop_nested_inner_is_subset_of_outer() {
    use super::natural_loop;

    let inner_breaks_to_latch: bool = kani::any();
    let preds: [Vec<usize>; 5] = if inner_breaks_to_latch {
        [
            vec![],     // 0: preheader
            vec![0, 4], // 1: outer header
            vec![1, 3], // 2: inner header
            vec![2],    // 3: inner body
            vec![2, 3], // 4: outer latch
        ]
    } else {
        [
            vec![],     // 0: preheader
            vec![0, 4], // 1: outer header
            vec![1, 3], // 2: inner header
            vec![2],    // 3: inner body
            vec![2],    // 4: outer latch
        ]
    };

    let outer = natural_loop(&preds, 4, 1);
    let inner = natural_loop(&preds, 3, 2);

    assert!(!outer[0] && !inner[0]);
    assert!(outer[1] && !inner[1]);
    assert!(outer[4] && !inner[4]);
    assert!(!inner[2] || outer[2]);
    assert!(!inner[3] || outer[3]);

    std::mem::forget(outer);
    std::mem::forget(inner);
    std::mem::forget(preds);
}

/// 单语句块在索引 0 处无后续语句，因此无论首条语句操作与查询局部为何，`reinitialized` 恒返回 `false`。
#[kani::proof]
#[kani::unwind(4)]
fn loop_order_reinitialized_single_stmt_block_always_false() {
    let target: usize = usize::from(kani::any::<bool>());
    let queried: usize = usize::from(kani::any::<bool>());
    let (op, _) = any_op(target);
    let input = Input {
        source_len: 4,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            },
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            },
        ],
        callees: vec![],
        entry: 0,
        blocks: vec![Block {
            statements: vec![Statement {
                op,
                span: dummy_span(),
            }],
            edge: Edge::Return,
            span: dummy_span(),
        }],
    };
    assert!(!reinitialized(&input, 0, 0, queried));
    std::mem::forget(input);
}

/// 自环（`header == source`）的 `natural_loop` 仅包含 `header` 本身，排除 preheader 与出口块。
#[kani::proof]
#[kani::unwind(6)]
fn loop_order_natural_loop_self_loop_contains_only_header() {
    use super::natural_loop;

    let preds: [Vec<usize>; 3] = [
        vec![],     // 0: preheader
        vec![0, 1], // 1: self-loop header
        vec![1],    // 2: exit
    ];
    let inside = natural_loop(&preds, 1, 1);
    assert!(!inside[0]);
    assert!(inside[1]);
    assert!(!inside[2]);
    std::mem::forget(inside);
    std::mem::forget(preds);
}

/// 后续唯一语句虽为重初始化操作，但若目标局部不同于查询局部，则 `reinitialized` 恒返回 `false`。
#[kani::proof]
#[kani::unwind(4)]
fn loop_order_reinitialized_ignores_non_target_reinit() {
    let queried: usize = usize::from(kani::any::<bool>());
    let target = 1 - queried;
    let (op, _) = any_op(target);

    let input = Input {
        source_len: 8,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            },
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            },
        ],
        callees: vec![],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Move(queried),
                    span: dummy_span(),
                },
                Statement {
                    op,
                    span: dummy_span(),
                },
            ],
            edge: Edge::Return,
            span: dummy_span(),
        }],
    };

    assert!(!reinitialized(&input, 0, 0, queried));
    std::mem::forget(input);
}

/// 双分支回边环（`0 -> 1 -> {2, 3}`，`2 -> 1`、`3 -> 1`）中，沿任一回边计算的 `natural_loop`
/// 仅包含 `header` 与该回边源分支，绝不包含 `preheader` 或另一独立分支。
#[kani::proof]
#[kani::unwind(8)]
fn loop_order_natural_loop_two_arm_backedges_isolate_arms() {
    use super::natural_loop;

    let use_right: bool = kani::any();
    let preds: [Vec<usize>; 4] = [
        vec![],        // 0: preheader
        vec![0, 2, 3], // 1: header
        vec![1],       // 2: left arm
        vec![1],       // 3: right arm
    ];
    let source = if use_right { 3 } else { 2 };
    let inside = natural_loop(&preds, source, 1);

    assert!(!inside[0]);
    assert!(inside[1]);
    assert_eq!(inside[2], !use_right);
    assert_eq!(inside[3], use_right);
    std::mem::forget(inside);
    std::mem::forget(preds);
}

/// 4 块环（`0 -> 1 -> 2 -> 3 -> 1`）中，回边源在 `{2, 3}` 内任取时，`header` 与 `source`
/// 恒属于 `natural_loop`，且 preheader `0` 恒被排除。
#[kani::proof]
#[kani::unwind(8)]
fn loop_order_natural_loop_header_and_source_always_included() {
    use super::natural_loop;

    let src_is_three: bool = kani::any();
    let preds: [Vec<usize>; 4] = if src_is_three {
        [vec![], vec![0, 3], vec![1], vec![2]]
    } else {
        [vec![], vec![0, 2], vec![1], vec![2]]
    };
    let source = if src_is_three { 3 } else { 2 };
    let inside = natural_loop(&preds, source, 1);

    assert!(!inside[0]);
    assert!(inside[1]);
    assert!(inside[source]);
    std::mem::forget(inside);
    std::mem::forget(preds);
}

/// 3 语句块 `[Move(0), stmt1, stmt2]` 中，`reinitialized(&input, 0, 0, 0)` 为真
/// 当且仅当 `stmt1` 或 `stmt2` 是目标为 `0` 的重初始化操作。
#[kani::proof]
#[kani::unwind(6)]
fn loop_order_reinitialized_accepts_only_target_match_after_index() {
    let t1: usize = usize::from(kani::any::<bool>());
    let t2: usize = usize::from(kani::any::<bool>());
    let (op1, r1) = any_op(t1);
    let (op2, r2) = any_op(t2);

    let input = Input {
        source_len: 12,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            },
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            },
        ],
        callees: vec![],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Move(0),
                    span: dummy_span(),
                },
                Statement {
                    op: op1,
                    span: dummy_span(),
                },
                Statement {
                    op: op2,
                    span: dummy_span(),
                },
            ],
            edge: Edge::Return,
            span: dummy_span(),
        }],
    };

    let expected = (r1 && t1 == 0) || (r2 && t2 == 0);
    assert_eq!(reinitialized(&input, 0, 0, 0), expected);
    std::mem::forget(input);
}

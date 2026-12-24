//! C03（v2-kernel-roadmap）：`cleanup` 路径预算、路径校验、调用效果过滤与标志清理状态机的
//! 有界形式化证明（Kani）。
//!
//! 说明：Kani 0.68.0 在对 `ownership::check_dag` 内部的大值 `BTreeMap<(usize, Place), ActiveLoans>`
//! 生成 CBMC IR 时会触发 `TryFromIntError(PosOverflow)` ICE，因此本模块直接对 `cleanup` 的核心
//! 无 BTree 判定函数（`check_profile`、`check_effects`、`validate_path`、`owned_arguments`）与
//! C03 分支/提前返回/循环回边标志机不变量做有界符号证明；真实 `dag_flags`/`flow_flags` 全组合
//! 穷举由 `tests/c03_cleanup_paths.rs` 覆盖。

use super::flags::is_owned_move_only;
use super::{MAX_PATH_PREFIXES, check_effects, check_profile, owned_arguments, validate_path};
use crate::Failure;
use crate::input::{
    Argument, Block, BlockId, Edge, ElementIndex, Field, FieldAccess, FieldPlace, Input, Local,
    Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};

const SITE: Span = Span { start: 1, end: 2 };

fn mk_stmt(op: Op) -> Statement {
    Statement { op, span: SITE }
}

fn mk_block(statements: Vec<Statement>, edge: Edge) -> Block {
    Block {
        statements,
        edge,
        span: SITE,
    }
}

fn mk_input(blocks: Vec<Block>, callees: Vec<Vec<Parameter>>) -> Input {
    Input {
        source_len: 2,
        types: vec![TypeClass::LexicalResource, TypeClass::PureMoveOnly],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            },
            Local {
                ty: 1,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            },
        ],
        callees,
        entry: 0,
        blocks,
    }
}

/// 任意 4 块菱形/提前返回 DAG 上：`check_profile` 永不溢出或下溢，且无不透明 `inout` 时恒接受。
#[kani::proof]
#[kani::unwind(6)]
fn c03_check_profile_diamond_and_early_return_bounded() {
    let early_ret: bool = kani::any();
    let has_inout: bool = kani::any();

    let call_op = Op::CallUnit {
        callee: 0,
        reserved_receiver: false,
        arguments: vec![Argument {
            local: 0,
            span: SITE,
            field: None,
            element: None,
            receiver: false,
            name: None,
        }],
    };
    let mode = if has_inout { Mode::Inout } else { Mode::Own };
    let b1_edge = if early_ret {
        Edge::Return
    } else {
        Edge::Goto(3)
    };
    let input = mk_input(
        vec![
            mk_block(vec![mk_stmt(Op::Init(0))], Edge::Branch(1, 2)),
            mk_block(vec![mk_stmt(call_op)], b1_edge),
            mk_block(Vec::new(), Edge::Goto(3)),
            mk_block(Vec::new(), Edge::Return),
        ],
        vec![vec![Parameter { ty: 0, mode }]],
    );

    let res = check_profile(&input, &[0, 1, 2, 3]);
    if has_inout {
        assert!(matches!(res, Err(Failure::Unsupported(_))));
    } else {
        assert!(res.is_ok());
    }
    assert!(MAX_PATH_PREFIXES == 4096);
    std::mem::forget(input);
}

/// `validate_path` 在 4 块菱形/提前返回 CFG 上：任意候选路径通过校验当且仅当起点为入口、
/// 每一步沿真实边前进且终点为 `Edge::Return`。
#[kani::proof]
#[kani::unwind(5)]
fn c03_validate_path_sound_and_complete_on_four_block_cfg() {
    let early_ret: bool = kani::any();
    let b1_edge = if early_ret {
        Edge::Return
    } else {
        Edge::Goto(3)
    };
    let input = mk_input(
        vec![
            mk_block(Vec::new(), Edge::Branch(1, 2)),
            mk_block(Vec::new(), b1_edge),
            mk_block(Vec::new(), Edge::Goto(3)),
            mk_block(Vec::new(), Edge::Return),
        ],
        Vec::new(),
    );

    let len: usize = kani::any();
    kani::assume((1..=3).contains(&len));
    let mut buf: [BlockId; 3] = [0; 3];
    for slot in buf.iter_mut().take(len) {
        let id: BlockId = kani::any();
        kani::assume(id < 4);
        *slot = id;
    }
    let path = &buf[..len];

    let ok = validate_path(&input, path).is_ok();
    let mut expected = path[0] == 0 && matches!(input.blocks[path[len - 1]].edge, Edge::Return);
    let mut i = 0;
    while i + 1 < len {
        let from = path[i];
        let to = path[i + 1];
        let step_ok = match input.blocks[from].edge {
            Edge::Return => false,
            Edge::Goto(t) => t == to,
            Edge::Branch(a, b) => a == to || b == to,
        };
        expected = expected && step_ok;
        i += 1;
    }
    assert_eq!(ok, expected);
    std::mem::forget(input);
}

/// `check_effects` 与 `owned_arguments`：仅 `Mode::Own` 实参进入交付序列，且不透明 `Mode::Inout`
/// 必被 `check_effects` 拒绝。
#[kani::proof]
#[kani::unwind(5)]
fn c03_check_effects_and_owned_arguments_match_callee_modes() {
    let m0_code: u8 = kani::any();
    let m1_code: u8 = kani::any();
    kani::assume(m0_code < 3 && m1_code < 3);
    let to_mode = |c: u8| match c {
        0 => Mode::Shared,
        1 => Mode::Own,
        _ => Mode::Inout,
    };
    let m0 = to_mode(m0_code);
    let m1 = to_mode(m1_code);

    let mk_arg = |local| Argument {
        local,
        span: SITE,
        field: None,
        element: None,
        receiver: false,
        name: None,
    };
    let args = [mk_arg(0), mk_arg(1)];
    let block = mk_block(
        vec![mk_stmt(Op::CallUnit {
            callee: 0,
            reserved_receiver: false,
            arguments: vec![mk_arg(0), mk_arg(1)],
        })],
        Edge::Return,
    );
    let input = mk_input(
        vec![block],
        vec![vec![
            Parameter { ty: 0, mode: m0 },
            Parameter { ty: 1, mode: m1 },
        ]],
    );

    let eff = check_effects(&input, &input.blocks[0]);
    if m0 == Mode::Inout || m1 == Mode::Inout {
        assert!(matches!(eff, Err(Failure::Unsupported(_))));
    } else {
        assert!(eff.is_ok());
    }

    let mut count = 0usize;
    for (idx, local) in owned_arguments(&input, 0, &args) {
        assert_eq!(idx, local);
        assert_eq!(input.callees[0][idx].mode, Mode::Own);
        count += 1;
    }
    let expected_count = usize::from(m0 == Mode::Own) + usize::from(m1 == Mode::Own);
    assert_eq!(count, expected_count);
    std::mem::forget(input);
}

/// C03 标志机抽象模型：对单槽资源在「初始化 / 移出 / 覆盖 / 离域 / 分支 / 回边」任意有限轨迹下，
/// 标志位 `flag` 恒等于实际存活状态 `live`，因此按标志释放永不双析构且永不泄漏。
#[kani::proof]
#[kani::unwind(8)]
fn c03_flag_state_machine_invariant_across_branch_and_backedge() {
    let mut live = false;
    let mut flag = false;
    let mut created: u32 = 0;
    let mut consumed_or_dropped: u32 = 0;

    // 模拟 6 步任意控制流事件（含回边迭代、分支合流与提前返回）。
    for _ in 0..6 {
        let op: u8 = kani::any();
        kani::assume(op < 5);
        match op {
            // Init（要求槽空）
            0 => {
                if !live {
                    live = true;
                    flag = true;
                    created += 1;
                }
            }
            // Move / Own 交付（要求槽满）
            1 => {
                if live {
                    live = false;
                    flag = false;
                    consumed_or_dropped += 1;
                }
            }
            // ReplaceFresh（若旧标志为真先析构旧值，再置入新值）
            2 => {
                if flag {
                    assert!(live, "overwrite drop must never hit an empty slot");
                    live = false;
                    consumed_or_dropped += 1;
                }
                assert!(!live, "overwrite must not leak previous live value");
                live = true;
                flag = true;
                created += 1;
            }
            // StorageDead（按标志清理并清零）
            3 => {
                if flag {
                    assert!(live, "storage_end drop must never hit an empty slot");
                    live = false;
                    consumed_or_dropped += 1;
                }
                flag = false;
            }
            // 提前返回：按标志清理后校验零泄漏、计数守恒并结束
            _ => {
                if flag {
                    assert!(live, "early-return drop must never hit an empty slot");
                    live = false;
                    consumed_or_dropped += 1;
                }
                assert!(!live);
                assert_eq!(created, consumed_or_dropped);
                return;
            }
        }
        assert_eq!(live, flag);
    }

    // 正常返回清理
    if flag {
        assert!(live, "return drop must never hit an empty slot");
        live = false;
        consumed_or_dropped += 1;
    }
    assert!(!live);
    assert_eq!(created, consumed_or_dropped);
}

/// `checked_flow_flags` 的资源过滤与字段拷贝防护：
/// 1) `is_owned_move_only` 仅对 `Root::Owned` 且 `PureMoveOnly | LexicalResource` 返回 true；
/// 2) `owned_arguments` 必过滤带字段/元素投影的实参，避免 `Copyable` 字段读取误消耗 move-only 宿主。
#[kani::proof]
#[kani::unwind(5)]
fn c03_is_owned_move_only_and_owned_arguments_filter_field_copies() {
    let ty_code: u8 = kani::any();
    let root_code: u8 = kani::any();
    let has_field: bool = kani::any();
    let has_element: bool = kani::any();
    kani::assume(ty_code < 3 && root_code < 3);

    let ty_class = match ty_code {
        0 => TypeClass::Copyable,
        1 => TypeClass::PureMoveOnly,
        _ => TypeClass::LexicalResource,
    };
    let root = match root_code {
        0 => Root::Owned,
        1 => Root::Shared,
        _ => Root::Exclusive,
    };

    let arg = Argument {
        local: 0,
        span: SITE,
        field: if has_field {
            Some(FieldPlace {
                field: Field {
                    owner: 0,
                    ty: 0,
                    span: SITE,
                },
                access: FieldAccess::Payload,
            })
        } else {
            None
        },
        element: if has_element {
            Some(ElementIndex::Known(0))
        } else {
            None
        },
        receiver: false,
        name: None,
    };
    let input = Input {
        source_len: 2,
        types: vec![ty_class],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root,
            mutable: true,
        }],
        callees: vec![vec![Parameter {
            ty: 0,
            mode: Mode::Own,
        }]],
        entry: 0,
        blocks: vec![mk_block(Vec::new(), Edge::Return)],
    };

    let expected_tracked = root == Root::Owned && ty_class != TypeClass::Copyable;
    assert_eq!(is_owned_move_only(&input, 0), expected_tracked);

    let args = [arg];
    let mut consumed = 0usize;
    for (idx, local) in owned_arguments(&input, 0, &args) {
        assert_eq!(idx, 0);
        assert_eq!(local, 0);
        consumed += 1;
    }
    let expected_consumed = usize::from(!has_field && !has_element);
    assert_eq!(consumed, expected_consumed);
    std::mem::forget(input);
}

/// C03 双槽独立标志机模型：两个资源槽在交错的「初始化 / 移出 / 覆盖 / 离域 / 提前返回」
/// 任意 5 步轨迹下，`live[i] == flag[i]` 彼此独立成立，按标志释放永不双析构且零泄漏。
#[kani::proof]
#[kani::unwind(7)]
fn c03_flag_state_machine_two_locals_independent_across_five_steps() {
    let mut live = [false; 2];
    let mut flag = [false; 2];
    let mut created = [0u32; 2];
    let mut consumed_or_dropped = [0u32; 2];

    for _ in 0..5 {
        let idx = usize::from(kani::any::<bool>());
        let op: u8 = kani::any();
        kani::assume(op < 5);
        match op {
            // Init
            0 => {
                if !live[idx] {
                    live[idx] = true;
                    flag[idx] = true;
                    created[idx] += 1;
                }
            }
            // Move / Own
            1 => {
                if live[idx] {
                    live[idx] = false;
                    flag[idx] = false;
                    consumed_or_dropped[idx] += 1;
                }
            }
            // ReplaceFresh
            2 => {
                if flag[idx] {
                    assert!(live[idx], "overwrite drop must hit live slot");
                    live[idx] = false;
                    consumed_or_dropped[idx] += 1;
                }
                assert!(!live[idx], "overwrite must not leak live slot");
                live[idx] = true;
                flag[idx] = true;
                created[idx] += 1;
            }
            // StorageDead
            3 => {
                if flag[idx] {
                    assert!(live[idx], "storage_end drop must hit live slot");
                    live[idx] = false;
                    consumed_or_dropped[idx] += 1;
                }
                flag[idx] = false;
            }
            // EarlyReturn: drop all flagged slots in reverse order
            _ => {
                for j in [1usize, 0usize] {
                    if flag[j] {
                        assert!(live[j], "early-return drop must hit live slot");
                        live[j] = false;
                        consumed_or_dropped[j] += 1;
                    }
                    assert!(!live[j]);
                    assert_eq!(created[j], consumed_or_dropped[j]);
                }
                return;
            }
        }
        assert_eq!(live[0], flag[0]);
        assert_eq!(live[1], flag[1]);
    }

    for j in [1usize, 0usize] {
        if flag[j] {
            assert!(live[j], "return drop must hit live slot");
            live[j] = false;
            consumed_or_dropped[j] += 1;
        }
        assert!(!live[j]);
        assert_eq!(created[j], consumed_or_dropped[j]);
    }
}

/// `validate_path` 必拒绝空路径及含越界块号的路径，单块路径 `[0]` 通过当且仅当块 0 以 `Edge::Return` 结束。
#[kani::proof]
#[kani::unwind(4)]
fn c03_validate_path_rejects_empty_and_out_of_bounds_block() {
    let is_ret: bool = kani::any();
    let edge0 = if is_ret { Edge::Return } else { Edge::Goto(1) };
    let input = mk_input(
        vec![
            mk_block(Vec::new(), edge0),
            mk_block(Vec::new(), Edge::Return),
        ],
        Vec::new(),
    );

    assert!(validate_path(&input, &[]).is_err());
    let oob: usize = kani::any();
    kani::assume(oob >= 2);
    assert!(validate_path(&input, &[0, oob]).is_err());
    assert_eq!(validate_path(&input, &[0]).is_ok(), is_ret);
    std::mem::forget(input);
}

/// 在双块顺序 CFG（`0 -> 1 -> Return`）上，`validate_path` 必拒绝非入口起点 `[1]` 与非返回终点 `[0]`，且必接受完整路径 `[0, 1]`。
#[kani::proof]
#[kani::unwind(4)]
fn c03_validate_path_rejects_wrong_entry_or_non_return_tail() {
    let input = mk_input(
        vec![
            mk_block(Vec::new(), Edge::Goto(1)),
            mk_block(Vec::new(), Edge::Return),
        ],
        Vec::new(),
    );

    assert!(validate_path(&input, &[1]).is_err());
    assert!(validate_path(&input, &[0]).is_err());
    assert!(validate_path(&input, &[0, 1]).is_ok());
    std::mem::forget(input);
}

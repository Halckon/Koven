//! `cleanup::checked_flow_flags` 契约测试：验证宽切片只读清理计划接纳 `Copyable`、
//! `Inout`/`Borrow` 形参根、两阶段 receiver、字段复制与跨根赋值，同时保持 `dag_flags`/`flow_flags` 窄切片不变。
use lang_frontend_kernel::{
    Failure,
    cleanup::{checked_flow_flags, dag_flags, flow_flags},
    input::{
        Argument, Block, BorrowKind, Edge, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op,
        Parameter, Root, Span, Statement, TypeClass,
    },
};

const fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn stmt(op: Op, start: usize, end: usize) -> Statement {
    Statement {
        op,
        span: sp(start, end),
    }
}

fn arg(local: usize, start: usize, end: usize) -> Argument {
    Argument {
        local,
        span: sp(start, end),
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

#[test]
fn checked_flow_flags_ignores_copyable_and_borrowed_roots_while_narrow_entries_stay_unsupported() {
    // 0: Copyable Owned, 1: LexicalResource Shared (Borrow param), 2: LexicalResource Owned, 3: PureMoveOnly Owned
    let input = Input {
        source_len: 64,
        types: vec![
            TypeClass::Copyable,
            TypeClass::LexicalResource,
            TypeClass::PureMoveOnly,
        ],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: false,
            },
            Local {
                ty: 1,
                scoped: false,
                root: Root::Shared,
                mutable: false,
            },
            Local {
                ty: 1,
                scoped: false,
                root: Root::Owned,
                mutable: false,
            },
            Local {
                ty: 2,
                scoped: false,
                root: Root::Owned,
                mutable: false,
            },
        ],
        callees: vec![],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                stmt(Op::Init(0), 0, 2),
                stmt(Op::Init(1), 3, 5),
                stmt(Op::Init(2), 6, 8),
                stmt(Op::Init(3), 9, 11),
            ],
            edge: Edge::Return,
            span: sp(0, 64),
        }],
    };

    assert!(matches!(dag_flags(&input), Err(Failure::Unsupported(_))));
    assert!(matches!(flow_flags(&input), Err(Failure::Unsupported(_))));

    let plan = checked_flow_flags(&input).unwrap();
    // 仅自有词法槽 2 进入 returns，仅自有纯移动槽 3 进入 immediate.returns；Copyable 0 与 Borrow 形参 1 不产生析构。
    let lex_owners: Vec<_> = plan.returns[&0].iter().map(|s| s.owner).collect();
    let imm_owners: Vec<_> = plan.immediate.returns[&0].iter().map(|s| s.owner).collect();
    assert_eq!(lex_owners, vec![2]);
    assert_eq!(imm_owners, vec![3]);
}

#[test]
fn checked_flow_flags_consumes_owned_source_assigned_into_inout_parameter() {
    // fun replace(inout dst: Handle, own src: Handle) { dst = src }
    // dst(0) 为 Exclusive 根（不由本函数出口析构），src(1) 为 Owned 根且被 ReplaceFrom 移走（同样不析构）。
    let input = Input {
        source_len: 64,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Exclusive,
                mutable: true,
            },
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: false,
            },
        ],
        callees: vec![],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                stmt(Op::Init(0), 0, 2),
                stmt(Op::Init(1), 3, 5),
                stmt(
                    Op::ReplaceFrom {
                        source: arg(1, 6, 8),
                        to: 0,
                    },
                    6,
                    10,
                ),
            ],
            edge: Edge::Return,
            span: sp(0, 64),
        }],
    };

    let plan = checked_flow_flags(&input).unwrap();
    assert!(plan.returns.get(&0).is_none_or(Vec::is_empty));
    assert!(plan.overwrites.is_empty());
}

#[test]
fn checked_flow_flags_preserves_owner_across_field_copy_borrow_local_and_inout_receiver() {
    // 0: LexicalResource Owned (mutable), 1: Copyable
    let mut field_copy = arg(0, 14, 18);
    field_copy.field = Some(FieldPlace {
        field: Field {
            owner: 0,
            ty: 1,
            span: sp(1, 3),
        },
        access: FieldAccess::Payload,
    });
    let mut recv = arg(0, 20, 22);
    recv.receiver = true;

    let input = Input {
        source_len: 64,
        types: vec![TypeClass::LexicalResource, TypeClass::Copyable],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: true,
        }],
        callees: vec![
            // callee 0: own Copyable（字段复制，不消费根 0）
            vec![Parameter {
                ty: 1,
                mode: Mode::Own,
            }],
            // callee 1: inout LexicalResource（两阶段 receiver，不移走根 0）
            vec![Parameter {
                ty: 0,
                mode: Mode::Inout,
            }],
        ],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                stmt(Op::Init(0), 0, 2),
                stmt(
                    Op::BorrowOpen {
                        borrow: 0,
                        source: arg(0, 4, 6),
                        tail: Box::new([]),
                        kind: BorrowKind::Shared,
                    },
                    4,
                    8,
                ),
                stmt(Op::BorrowUse(0), 9, 11),
                stmt(Op::BorrowClose(0), 12, 13),
                stmt(
                    Op::CallUnit {
                        callee: 0,
                        reserved_receiver: false,
                        arguments: vec![field_copy],
                    },
                    14,
                    18,
                ),
                stmt(
                    Op::CallUnit {
                        callee: 1,
                        reserved_receiver: true,
                        arguments: vec![recv],
                    },
                    20,
                    24,
                ),
            ],
            edge: Edge::Return,
            span: sp(0, 64),
        }],
    };

    assert!(matches!(dag_flags(&input), Err(Failure::Unsupported(_))));
    let plan = checked_flow_flags(&input).unwrap();
    let lex_owners: Vec<_> = plan.returns[&0].iter().map(|s| s.owner).collect();
    assert_eq!(lex_owners, vec![0]);
}

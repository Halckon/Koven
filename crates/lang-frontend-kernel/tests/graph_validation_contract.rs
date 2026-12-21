//! `graph::validate` 结构校验、不支持边界与拓扑序契约验证（SPEC-1128）。
//!
//! 本文件聚焦公开入口 `graph::validate`、`Edge::successors` 与 `ownership::check_flow`
//! 之间的结构/边界分流，覆盖：
//! - `Root` 能力与 `mutable`/`scoped` 组合的完整真值表；
//! - `StorageLive`/`StorageDead`/`BindOwn`/`ReplaceFresh`/`ReplaceFrom` 契约；
//! - `CallUnit`（含 `reserved_receiver`/`arg.receiver`）与 `CallSharedFieldOwn` 校验；
//! - `Write`/`MoveComponent`/`Escape` 的字段、类型与区间约束；
//! - `DuplicateFields::AllowIdentical` 下的字段可写规则冲突检测；
//! - 不可达块仍触发结构校验（`Invalid`），而 `outside_profile` 的 `Unsupported`
//!   仅在可达时触发；
//! - `validate` 与 `check_flow` 在环、显式寿命、非词法资源与借用根上的准入分流。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::graph::{self, validate};
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op, Parameter, Root,
    Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership;

const S: Span = Span { start: 0, end: 10 };
const S1: Span = Span { start: 0, end: 4 };
const S2: Span = Span { start: 5, end: 9 };

fn base_input() -> Input {
    Input {
        source_len: 16,
        types: vec![TypeClass::LexicalResource, TypeClass::Copyable],
        callees: vec![],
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
        entry: 0,
        blocks: vec![Block {
            statements: vec![],
            edge: Edge::Return,
            span: S,
        }],
    }
}

fn field_place(owner: usize, ty: usize, span: Span, access: FieldAccess) -> FieldPlace {
    FieldPlace {
        field: Field { owner, ty, span },
        access,
    }
}

fn arg(local: usize, span: Span) -> Argument {
    Argument {
        local,
        field: None,
        element: None,
        span,
        receiver: false,
        name: None,
    }
}

#[test]
fn root_capability_matrix_enforces_mutability_and_scope_rules() {
    for root in [Root::Owned, Root::Exclusive, Root::Shared] {
        for mutable in [false, true] {
            for scoped in [false, true] {
                let mut input = base_input();
                input.locals[0] = Local {
                    ty: 0,
                    scoped,
                    root,
                    mutable,
                };
                let expected_invalid = match root {
                    Root::Owned => false,
                    Root::Exclusive => !mutable || scoped,
                    Root::Shared | Root::Captured => mutable || scoped,
                };
                let res = validate(input);
                if expected_invalid {
                    assert!(
                        matches!(res, Err(Failure::Invalid(_))),
                        "expected Invalid for ({root:?}, mutable={mutable}, scoped={scoped}), got {res:?}"
                    );
                } else if root == Root::Owned {
                    assert!(
                        res.is_ok(),
                        "expected Ok for Owned ({mutable}, {scoped}), got {res:?}"
                    );
                } else {
                    assert!(
                        matches!(res, Err(Failure::Unsupported(_))),
                        "expected Unsupported in DAG validate for ({root:?}, {mutable}, {scoped}), got {res:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn storage_bind_and_replace_statement_contracts() {
    // StorageLive/StorageDead 要求 scoped=true。
    for op in [Op::StorageLive(0), Op::StorageDead(0)] {
        let mut input = base_input();
        input.blocks[0].statements.push(Statement { op, span: S });
        assert!(matches!(validate(input), Err(Failure::Invalid(_))));
    }

    // 不可达块中的 StorageLive/StorageDead 在 scoped=true 时仍允许 validate 通过。
    let mut unreachable_storage = base_input();
    unreachable_storage.locals[0].scoped = true;
    unreachable_storage.blocks.push(Block {
        statements: vec![Statement {
            op: Op::StorageLive(0),
            span: S,
        }],
        edge: Edge::Return,
        span: S,
    });
    assert!(validate(unreachable_storage).is_ok());

    // 可达块中的成对 StorageLive/StorageDead 会被 validate 以 Unsupported 拒绝，但 check_flow 接受。
    let mut reachable_storage = base_input();
    reachable_storage.locals[0].scoped = true;
    reachable_storage.blocks[0].statements.extend([
        Statement {
            op: Op::StorageLive(0),
            span: S1,
        },
        Statement {
            op: Op::StorageDead(0),
            span: S2,
        },
    ]);
    assert!(matches!(
        validate(reachable_storage.clone()),
        Err(Failure::Unsupported(_))
    ));
    assert!(ownership::check_flow(reachable_storage).is_ok());

    // BindOwn：要求目标不可变、scoped、且紧跟在对应 StorageLive 之后。
    let mut bad_bind_missing_live = base_input();
    bad_bind_missing_live.locals[1] = Local {
        ty: 0,
        scoped: true,
        root: Root::Owned,
        mutable: false,
    };
    bad_bind_missing_live.blocks[0].statements.push(Statement {
        op: Op::BindOwn { from: 0, to: 1 },
        span: S,
    });
    assert!(matches!(
        validate(bad_bind_missing_live),
        Err(Failure::Invalid(_))
    ));

    let mut bad_bind_mutable = base_input();
    bad_bind_mutable.locals[1].scoped = true;
    bad_bind_mutable.blocks[0].statements.extend([
        Statement {
            op: Op::StorageLive(1),
            span: S,
        },
        Statement {
            op: Op::BindOwn { from: 0, to: 1 },
            span: S,
        },
    ]);
    assert!(matches!(
        validate(bad_bind_mutable),
        Err(Failure::Invalid(_))
    ));

    let mut good_bind = base_input();
    good_bind.locals[1] = Local {
        ty: 0,
        scoped: true,
        root: Root::Owned,
        mutable: false,
    };
    good_bind.blocks[0].statements.extend([
        Statement {
            op: Op::Init(0),
            span: S1,
        },
        Statement {
            op: Op::StorageLive(1),
            span: S2,
        },
        Statement {
            op: Op::BindOwn { from: 0, to: 1 },
            span: S2,
        },
        Statement {
            op: Op::StorageDead(1),
            span: S2,
        },
    ]);
    assert!(ownership::check_flow(good_bind).is_ok());

    // ReplaceFresh：要求目标可变。
    let mut bad_replace = base_input();
    bad_replace.locals[0].mutable = false;
    bad_replace.blocks[0].statements.push(Statement {
        op: Op::ReplaceFresh(0),
        span: S,
    });
    assert!(matches!(validate(bad_replace), Err(Failure::Invalid(_))));

    // ReplaceFrom：拒绝 field/receiver/跨类型/越界 span/不可变目标。
    let mut bad_rf_field = base_input();
    let mut rhs = arg(1, S1);
    rhs.field = Some(field_place(0, 1, S1, FieldAccess::Inline));
    bad_rf_field.blocks[0].statements.push(Statement {
        op: Op::ReplaceFrom { source: rhs, to: 0 },
        span: S,
    });
    assert!(matches!(validate(bad_rf_field), Err(Failure::Invalid(_))));

    let mut bad_rf_receiver = base_input();
    let mut rhs = arg(1, S1);
    rhs.receiver = true;
    bad_rf_receiver.blocks[0].statements.push(Statement {
        op: Op::ReplaceFrom { source: rhs, to: 0 },
        span: S,
    });
    assert!(matches!(
        validate(bad_rf_receiver),
        Err(Failure::Invalid(_))
    ));

    let mut bad_rf_type = base_input();
    bad_rf_type.locals[1].ty = 1;
    bad_rf_type.blocks[0].statements.push(Statement {
        op: Op::ReplaceFrom {
            source: arg(1, S1),
            to: 0,
        },
        span: S,
    });
    assert!(matches!(validate(bad_rf_type), Err(Failure::Invalid(_))));

    let mut bad_rf_span = base_input();
    bad_rf_span.blocks[0].statements.push(Statement {
        op: Op::ReplaceFrom {
            source: arg(1, Span { start: 0, end: 12 }),
            to: 0,
        },
        span: S,
    });
    assert!(matches!(validate(bad_rf_span), Err(Failure::Invalid(_))));
}

#[test]
fn call_unit_and_shared_field_call_validation_rules() {
    // CallUnit：参数个数、顺序区间、receiver 标志、field 所有权类型。
    let mut bad_callee = base_input();
    bad_callee.blocks[0].statements.push(Statement {
        op: Op::CallUnit {
            callee: 0,
            arguments: vec![],
            reserved_receiver: false,
        },
        span: S,
    });
    assert!(matches!(validate(bad_callee), Err(Failure::Invalid(_))));

    let mut bad_order = base_input();
    bad_order.callees.push(vec![
        Parameter {
            ty: 0,
            mode: Mode::Shared,
        },
        Parameter {
            ty: 0,
            mode: Mode::Shared,
        },
    ]);
    bad_order.blocks[0].statements.push(Statement {
        op: Op::CallUnit {
            callee: 0,
            arguments: vec![arg(0, S2), arg(1, S1)],
            reserved_receiver: false,
        },
        span: S,
    });
    assert!(matches!(validate(bad_order), Err(Failure::Invalid(_))));

    let mut bad_receiver_pos = base_input();
    bad_receiver_pos.callees.push(vec![
        Parameter {
            ty: 0,
            mode: Mode::Shared,
        },
        Parameter {
            ty: 0,
            mode: Mode::Inout,
        },
    ]);
    let mut second = arg(1, S2);
    second.receiver = true;
    bad_receiver_pos.blocks[0].statements.push(Statement {
        op: Op::CallUnit {
            callee: 0,
            arguments: vec![arg(0, S1), second],
            reserved_receiver: false,
        },
        span: S,
    });
    assert!(matches!(
        validate(bad_receiver_pos),
        Err(Failure::Invalid(_))
    ));

    // Own 字段实参只允许 Copyable 字段。
    let mut bad_own_field = base_input();
    bad_own_field.callees.push(vec![Parameter {
        ty: 0,
        mode: Mode::Own,
    }]);
    let mut own_f = arg(0, S1);
    own_f.field = Some(field_place(0, 0, S1, FieldAccess::Inline));
    bad_own_field.blocks[0].statements.push(Statement {
        op: Op::CallUnit {
            callee: 0,
            arguments: vec![own_f],
            reserved_receiver: false,
        },
        span: S,
    });
    assert!(matches!(validate(bad_own_field), Err(Failure::Invalid(_))));

    // CallSharedFieldOwn：合法模式仅 (Shared, Own) 或 (Own, Shared)。
    let mut bad_sf_modes = base_input();
    bad_sf_modes.callees.push(vec![
        Parameter {
            ty: 1,
            mode: Mode::Shared,
        },
        Parameter {
            ty: 0,
            mode: Mode::Shared,
        },
    ]);
    bad_sf_modes.blocks[0].statements.push(Statement {
        op: Op::CallSharedFieldOwn {
            callee: 0,
            arguments: [arg(0, S1), arg(1, S2)],
            field: Field {
                owner: 0,
                ty: 1,
                span: Span { start: 1, end: 3 },
            },
        },
        span: S,
    });
    assert!(matches!(validate(bad_sf_modes), Err(Failure::Invalid(_))));

    // CallSharedFieldOwn 的非 Copyable 字段在不可达块中不触发 Unsupported，在可达块中触发。
    let mut sf_noncopy = base_input();
    sf_noncopy.callees.push(vec![
        Parameter {
            ty: 0,
            mode: Mode::Shared,
        },
        Parameter {
            ty: 0,
            mode: Mode::Own,
        },
    ]);
    sf_noncopy.blocks.push(Block {
        statements: vec![Statement {
            op: Op::CallSharedFieldOwn {
                callee: 0,
                arguments: [arg(0, S1), arg(1, S2)],
                field: Field {
                    owner: 0,
                    ty: 0,
                    span: Span { start: 1, end: 3 },
                },
            },
            span: S,
        }],
        edge: Edge::Return,
        span: S,
    });
    assert!(validate(sf_noncopy.clone()).is_ok());
    sf_noncopy.entry = 1;
    assert!(matches!(validate(sf_noncopy), Err(Failure::Unsupported(_))));
}

#[test]
fn write_component_escape_and_duplicate_field_access_contracts() {
    // 整值 Write 仅允许 Copyable 根，拒绝 LexicalResource 根。
    let mut bad_write_root = base_input();
    bad_write_root.blocks[0].statements.push(Statement {
        op: Op::Write(arg(0, S1)),
        span: S,
    });
    assert!(matches!(validate(bad_write_root), Err(Failure::Invalid(_))));

    // MoveComponent 在 element=true 时拒绝携带 field。
    let mut bad_elem = base_input();
    let mut p = arg(0, S1);
    p.field = Some(field_place(0, 1, S1, FieldAccess::Inline));
    bad_elem.blocks[0].statements.push(Statement {
        op: Op::MoveComponent {
            place: p,
            tail: Box::new([]),
            element: true,
        },
        span: S,
    });
    assert!(matches!(validate(bad_elem), Err(Failure::Invalid(_))));

    // Escape 拒绝携带 field。
    let mut bad_escape = base_input();
    let mut p = arg(0, S1);
    p.field = Some(field_place(0, 1, S1, FieldAccess::ReadOnly));
    bad_escape.blocks[0].statements.push(Statement {
        op: Op::Escape(p),
        span: S,
    });
    assert!(matches!(validate(bad_escape), Err(Failure::Invalid(_))));

    // 同一声明字段在两次写入中具有不一致的 FieldAccess，应报 Invalid。
    let mut conflicting_access = base_input();
    let mut p1 = arg(0, S1);
    p1.field = Some(field_place(0, 1, S1, FieldAccess::Inline));
    let mut p2 = arg(0, S1);
    p2.field = Some(field_place(0, 1, S1, FieldAccess::ReadOnly));
    conflicting_access.blocks[0].statements.extend([
        Statement {
            op: Op::Write(p1),
            span: S,
        },
        Statement {
            op: Op::Write(p2),
            span: S,
        },
    ]);
    assert!(matches!(
        validate(conflicting_access),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn validate_and_check_flow_diverge_on_cycles_and_edge_dedup() {
    // Edge::successors 对相同双分支去重，对不同分支保留声明顺序。
    assert_eq!(
        Edge::Return.successors().collect::<Vec<_>>(),
        Vec::<usize>::new()
    );
    assert_eq!(Edge::Goto(3).successors().collect::<Vec<_>>(), vec![3]);
    assert_eq!(Edge::Branch(2, 2).successors().collect::<Vec<_>>(), vec![2]);
    assert_eq!(
        Edge::Branch(2, 1).successors().collect::<Vec<_>>(),
        vec![2, 1]
    );

    // 含可达环的合法图：validate 拒绝（Unsupported），check_flow 接受。
    let mut cycle = base_input();
    cycle.blocks = vec![
        Block {
            statements: vec![],
            edge: Edge::Branch(1, 2),
            span: S,
        },
        Block {
            statements: vec![],
            edge: Edge::Goto(0),
            span: S,
        },
        Block {
            statements: vec![],
            edge: Edge::Return,
            span: S,
        },
    ];
    assert!(matches!(
        validate(cycle.clone()),
        Err(Failure::Unsupported("reachable cycle"))
    ));
    assert!(ownership::check_flow(cycle).is_ok());

    // 不可达自环不影响 DAG validate，且不会出现在拓扑序中。
    let mut dead_cycle = base_input();
    dead_cycle.blocks.push(Block {
        statements: vec![],
        edge: Edge::Goto(1),
        span: S,
    });
    let validated = graph::validate(dead_cycle).expect("dead cycle should pass DAG validate");
    assert_eq!(validated.order(), &[0]);
}

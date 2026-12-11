//! 调用实参的一级字段（字段级 place 提案 K1）。`Argument.field` 指向根局部的一级字段：同一根的整根
//! 与任一字段重叠，同一字段与自身重叠，不同字段不重叠（Guide 10：首个不同字段代表可证明不重叠的
//! 存储）；冲突矩阵不变。字段实参仍要求根可用。用例的字段按内联规则交付（可写性随根的可变性），
//! 可写规则本身见 `field_writability`。
use koven_offline_kernel::Failure;
use koven_offline_kernel::input::{
    Argument, Block, Edge, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op, Parameter, Root,
    Span, Statement, TypeClass,
};
use koven_offline_kernel::ownership::check_flow;

/// 类型 0 是持有者，类型 1 是字段类型。
const LEFT: Field = Field {
    owner: 0,
    ty: 1,
    span: Span { start: 1, end: 5 },
};
const RIGHT: Field = Field {
    owner: 0,
    ty: 1,
    span: Span { start: 6, end: 10 },
};

/// 按内联规则交付的字段：Inout 是否可写只看根的可变性。
const fn inline(field: Field) -> FieldPlace {
    FieldPlace {
        field,
        access: FieldAccess::Inline,
    }
}

/// 一个实参：根局部、可选字段与形参模式。
type Use = (usize, Option<Field>, Mode);

/// 槽 0 是可变根、槽 1 是不可变根，入口各初始化一次；`before` 在调用前执行。
fn input(before: &[Op], uses: &[Use]) -> Input {
    let local = |mutable| Local {
        ty: 0,
        mutable,
        scoped: false,
        root: Root::Owned,
    };
    let mut statements: Vec<Statement> = [Op::Init(0), Op::Init(1)]
        .into_iter()
        .chain(before.iter().cloned())
        .map(|op| Statement {
            op,
            span: Span { start: 20, end: 21 },
        })
        .collect();
    let arguments = uses
        .iter()
        .enumerate()
        .map(|(index, (local, field, _))| Argument {
            local: *local,
            span: at(index),
            field: field.map(inline),
            receiver: false,
        })
        .collect();
    let parameters = uses
        .iter()
        .map(|(_, field, mode)| Parameter {
            ty: if field.is_some() { 1 } else { 0 },
            mode: *mode,
        })
        .collect();
    statements.push(Statement {
        op: Op::CallUnit {
            callee: 0,
            arguments,
        },
        span: Span { start: 30, end: 60 },
    });
    Input {
        source_len: 100,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        locals: vec![local(true), local(false)],
        callees: vec![parameters],
        entry: 0,
        blocks: vec![Block {
            statements,
            edge: Edge::Return,
            span: Span { start: 0, end: 100 },
        }],
    }
}

/// 第 `index` 个实参的区间，按源码次序排列。
const fn at(index: usize) -> Span {
    Span {
        start: 31 + 5 * index,
        end: 34 + 5 * index,
    }
}

fn verdict(before: &[Op], uses: &[Use]) -> Option<(&'static str, usize)> {
    match check_flow(input(before, uses)) {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => Some((code, span.start)),
        Err(other) => panic!("{uses:?}: {other:?}"),
    }
}

#[test]
fn distinct_fields_of_one_root_do_not_overlap() {
    use Mode::{Inout, Shared};
    for uses in [
        [(0, Some(LEFT), Shared), (0, Some(RIGHT), Inout)],
        [(0, Some(LEFT), Inout), (0, Some(RIGHT), Inout)],
        [(0, Some(RIGHT), Inout), (0, Some(LEFT), Shared)],
        // 同一字段的共享借用彼此相容。
        [(0, Some(LEFT), Shared), (0, Some(LEFT), Shared)],
        // 不同根的同名字段不重叠。
        [(0, Some(LEFT), Inout), (1, Some(LEFT), Shared)],
    ] {
        assert_eq!(verdict(&[], &uses), None, "{uses:?}");
    }
}

#[test]
fn a_field_overlaps_itself_and_the_whole_root() {
    use Mode::{Inout, Own, Shared};
    let conflict = Some(("LOAN_CONFLICT", at(1).start));
    for uses in [
        [(0, Some(LEFT), Shared), (0, Some(LEFT), Inout)],
        [(0, Some(LEFT), Inout), (0, Some(LEFT), Shared)],
        [(0, Some(LEFT), Inout), (0, Some(LEFT), Inout)],
        // 整根与任一字段重叠，次序不论。
        [(0, None, Shared), (0, Some(RIGHT), Inout)],
        [(0, Some(RIGHT), Inout), (0, None, Shared)],
        [(0, Some(RIGHT), Shared), (0, None, Inout)],
        // `pk(&h.right, h)`：字段独占之后交付整根。
        [(0, Some(RIGHT), Inout), (0, None, Own)],
    ] {
        assert_eq!(verdict(&[], &uses), conflict, "{uses:?}");
    }
}

#[test]
fn a_conflict_names_the_earliest_overlapping_borrow() {
    // 整根独占与两个不同字段的共享借用都重叠，冲突的先前借用取最早者。
    use Mode::{Inout, Shared};
    let uses = [
        (0, Some(RIGHT), Shared),
        (0, Some(LEFT), Shared),
        (0, None, Inout),
    ];
    match check_flow(input(&[], &uses)) {
        Err(Failure::Reject {
            code,
            span,
            conflict,
            ..
        }) => assert_eq!(
            (code, span, conflict),
            ("LOAN_CONFLICT", at(2), Some(at(0)))
        ),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_field_argument_requires_the_root_to_be_available() {
    use Mode::{Inout, Own, Shared};
    for mode in [Shared, Inout] {
        // 根已移出。
        assert_eq!(
            verdict(&[Op::Move(0)], &[(0, Some(LEFT), mode)]),
            Some(("LOAN_UNAVAILABLE", at(0).start)),
            "{mode:?}"
        );
        // `pp(h, &h.right)`：同一调用中先交付整根。
        assert_eq!(
            verdict(&[], &[(0, None, Own), (0, Some(RIGHT), mode)]),
            Some(("LOAN_UNAVAILABLE", at(1).start)),
            "{mode:?}"
        );
    }
}

fn invalid(input: Input) -> bool {
    matches!(check_flow(input), Err(Failure::Invalid(_)))
}

#[test]
fn field_arguments_are_validated() {
    use Mode::{Inout, Own, Shared};
    // Own 实参只能交付整根。
    assert!(invalid(input(&[], &[(0, Some(LEFT), Own)])));
    // 字段的所属类型须是根的类型。
    let foreign = Field { owner: 1, ..LEFT };
    assert!(invalid(input(&[], &[(0, Some(foreign), Shared)])));
    // 形参类型须是字段类型。
    let mut mistyped = input(&[], &[(0, Some(LEFT), Inout)]);
    mistyped.callees[0][0].ty = 0;
    assert!(invalid(mistyped));
    // 同一声明在同一所属类型中只有一个身份。
    let twin = Field { ty: 0, ..LEFT };
    let mut split = input(&[], &[(0, Some(LEFT), Shared), (0, Some(twin), Shared)]);
    split.callees[0][1].ty = 0;
    assert!(invalid(split));
    // 字段区间须落在源码内。
    let outside = Field {
        span: Span {
            start: 99,
            end: 101,
        },
        ..LEFT
    };
    assert!(invalid(input(&[], &[(0, Some(outside), Shared)])));
}

#[test]
fn only_call_arguments_carry_fields() {
    fn field(local: usize) -> Argument {
        Argument {
            local,
            span: Span { start: 20, end: 21 },
            field: Some(inline(LEFT)),
            receiver: false,
        }
    }
    for ops in [
        vec![Op::ReplaceFrom {
            source: field(1),
            to: 0,
        }],
        // 借用局部须在返回前关闭，否则会因另一原因无效。
        vec![
            Op::BorrowOpen {
                borrow: 0,
                source: field(0),
            },
            Op::BorrowClose(0),
        ],
    ] {
        let mut input = input(&[], &[]);
        input.blocks[0].statements.pop();
        let mut whole = input.clone();
        for op in &ops {
            let statement = |op: &Op, with_field| Statement {
                op: match (op, with_field) {
                    (Op::ReplaceFrom { to, .. }, false) => Op::ReplaceFrom {
                        source: Argument {
                            field: None,
                            ..field(1)
                        },
                        to: *to,
                    },
                    (Op::BorrowOpen { borrow, .. }, false) => Op::BorrowOpen {
                        borrow: *borrow,
                        source: Argument {
                            field: None,
                            ..field(0)
                        },
                    },
                    _ => op.clone(),
                },
                span: Span { start: 20, end: 21 },
            };
            input.blocks[0].statements.push(statement(op, true));
            whole.blocks[0].statements.push(statement(op, false));
        }
        assert!(invalid(input), "{ops:?}");
        // 同样的操作交付整根时有效。
        assert!(check_flow(whole).is_ok(), "{ops:?}");
    }
}

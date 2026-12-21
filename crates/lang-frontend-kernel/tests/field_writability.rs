//! 字段的可写性（字段级 place 提案 K2）。Inout 实参落在一级字段上时，可写与否是静态判定，由字段
//! 声明的可写规则与根决定（前端 `is_mutable_place`，L0134）：`val` 字段不可写；普通 class 的 `var`
//! 字段独占的是 payload，根能力不是 Shared 即可写，不要求根可变；内联 value/enum 等其余类型的 `var`
//! 字段要求根本身可变。Shared 实参不看可写性。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op, Parameter, Root,
    Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::check_flow;

/// 类型 0 是持有者，类型 1 是字段类型。
const FIELD: Field = Field {
    owner: 0,
    ty: 1,
    span: Span { start: 1, end: 5 },
};

const fn place(access: FieldAccess) -> FieldPlace {
    FieldPlace {
        field: FIELD,
        access,
    }
}

/// 根的三种能力及其可变性：可变与不可变的拥有局部、Inout 形参槽、Borrow 形参槽。
const ROOTS: [(Root, bool); 4] = [
    (Root::Owned, true),
    (Root::Owned, false),
    (Root::Exclusive, true),
    (Root::Shared, false),
];

/// 根槽 0 入口初始化，`before` 之后以一个实参调用；实参为整根或一级字段。
fn input(
    (root, mutable): (Root, bool),
    before: &[Op],
    field: Option<FieldPlace>,
    mode: Mode,
) -> Input {
    let mut statements: Vec<Statement> = [Op::Init(0)]
        .into_iter()
        .chain(before.iter().cloned())
        .map(|op| Statement {
            op,
            span: Span { start: 20, end: 21 },
        })
        .collect();
    statements.push(Statement {
        op: Op::CallUnit {
            reserved_receiver: false,
            callee: 0,
            arguments: vec![Argument {
                local: 0,
                span: Span { start: 31, end: 34 },
                field,
                element: None,
                receiver: false,
                name: None,
            }],
        },
        span: Span { start: 30, end: 60 },
    });
    Input {
        source_len: 100,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        locals: vec![Local {
            ty: 0,
            mutable,
            scoped: false,
            root,
        }],
        callees: vec![vec![Parameter {
            ty: if field.is_some() { 1 } else { 0 },
            mode,
        }]],
        entry: 0,
        blocks: vec![Block {
            statements,
            edge: Edge::Return,
            span: Span { start: 0, end: 100 },
        }],
    }
}

fn verdict(input: Input) -> Option<&'static str> {
    match check_flow(input) {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => {
            assert_eq!(span.start, 31);
            Some(code)
        }
        Err(other) => panic!("{other:?}"),
    }
}

#[test]
fn an_inout_field_is_writable_by_its_declaration_and_root() {
    use FieldAccess::{Inline, Payload, ReadOnly};
    // 各行依次对应 ROOTS：可变拥有、不可变拥有、Inout 槽、Borrow 槽。
    for (access, writable) in [
        (ReadOnly, [false, false, false, false]),
        // `val node` 的 `&node.next` 可写，Borrow 形参 `held` 的 `&held.right` 不可写。
        (Payload, [true, true, true, false]),
        // `val point` 的 `&point.x` 不可写。
        (Inline, [true, false, true, false]),
    ] {
        for (root, writable) in ROOTS.into_iter().zip(writable) {
            let expected = (!writable).then_some("LOAN_IMMUTABLE");
            assert_eq!(
                verdict(input(root, &[], Some(place(access)), Mode::Inout)),
                expected,
                "{access:?} {root:?}"
            );
            // Shared 实参不看可写性。
            assert_eq!(
                verdict(input(root, &[], Some(place(access)), Mode::Shared)),
                None,
                "{access:?} {root:?}"
            );
        }
    }
}

#[test]
fn whole_root_writability_still_follows_mutability() {
    // 整根的 Inout 只看根是否可变：`val n` 的 `&n` 不可写，Inout 槽可写。
    for (root, writable) in ROOTS.into_iter().zip([true, false, true, false]) {
        assert_eq!(
            verdict(input(root, &[], None, Mode::Inout)),
            (!writable).then_some("LOAN_IMMUTABLE"),
            "{root:?}"
        );
    }
}

#[test]
fn immutability_is_judged_before_availability() {
    // 根已移出：不可写的字段先报不可变，可写的字段报不可用（可变性是静态判定）。
    let moved = (Root::Owned, false);
    assert_eq!(
        verdict(input(
            moved,
            &[Op::Move(0)],
            Some(place(FieldAccess::ReadOnly)),
            Mode::Inout
        )),
        Some("LOAN_IMMUTABLE")
    );
    assert_eq!(
        verdict(input(
            moved,
            &[Op::Move(0)],
            Some(place(FieldAccess::Payload)),
            Mode::Inout
        )),
        Some("LOAN_UNAVAILABLE")
    );
}

#[test]
fn one_declaration_has_one_access_rule() {
    // 同一字段声明在一份输入中的可写规则须一致。
    let mut split = input(
        (Root::Owned, true),
        &[],
        Some(place(FieldAccess::Payload)),
        Mode::Shared,
    );
    let parameter = split.callees[0][0];
    split.callees[0].push(parameter);
    let Op::CallUnit { arguments, .. } = &mut split.blocks[0].statements[1].op else {
        unreachable!()
    };
    let mut second = arguments[0];
    second.span = Span { start: 36, end: 39 };
    second.field = Some(place(FieldAccess::Inline));
    arguments.push(second);
    assert!(matches!(
        check_flow(split.clone()),
        Err(Failure::Invalid(_))
    ));
    // 规则一致时有效。
    let Op::CallUnit { arguments, .. } = &mut split.blocks[0].statements[1].op else {
        unreachable!()
    };
    arguments[1].field = Some(place(FieldAccess::Payload));
    assert!(check_flow(split).is_ok());
}

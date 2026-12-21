//! 两阶段 receiver（Guide 10 Two-Phase Borrows）。`CallUnit` 的 `reserved_receiver` 标出第一个实参是方法的
//! Inout receiver：实参求值期间它是 Reserved，只读访问（复制）不与之冲突；激活时仍存活的实参借用（交给
//! 被调的 Shared、Inout 实参）与移出照常冲突。普通实参位置的独占借用不适用。前端对照见注释
//! （`class C(var n: Int, var m: Int) { inout fun step(own k: Int) {} inout fun stepb(k: Int) {} }`）。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::graph;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op, Parameter, Root,
    Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{check_flow, linear_diagnostics};

/// 类型 0 是移动专属的持有者，类型 1 是 Copyable 字段类型；字段 `n`、`m` 以声明区间区分。
fn field(start: usize) -> FieldPlace {
    FieldPlace {
        field: Field {
            owner: 0,
            ty: 1,
            span: Span {
                start,
                end: start + 4,
            },
        },
        access: FieldAccess::Payload,
    }
}

const N: usize = 1;
const M: usize = 6;

/// 第 i 个实参区间从 `11 + 4i` 起；`Some(f)` 为字段，`None` 为整根。
fn arg(index: usize, place: Option<usize>, mode: Mode) -> (Argument, Parameter) {
    let start = 11 + 4 * index;
    (
        Argument {
            local: 0,
            span: Span {
                start,
                end: start + 3,
            },
            field: place.map(field),
            element: None,
            receiver: false,
            name: None,
        },
        Parameter {
            ty: usize::from(place.is_some()),
            mode,
        },
    )
}

/// 根槽 0 入口初始化后执行一次调用（语句区间 `[10, 29)`）。
fn call(reserved_receiver: bool, arguments: Vec<(Argument, Parameter)>) -> Input {
    let (arguments, parameters): (Vec<_>, Vec<_>) = arguments.into_iter().unzip();
    Input {
        source_len: 200,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        locals: vec![Local {
            ty: 0,
            mutable: true,
            scoped: false,
            root: Root::Owned,
        }],
        callees: vec![parameters],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: Span { start: 0, end: 1 },
                },
                Statement {
                    op: Op::CallUnit {
                        callee: 0,
                        arguments,
                        reserved_receiver,
                    },
                    span: Span { start: 10, end: 29 },
                },
            ],
            edge: Edge::Return,
            span: Span { start: 0, end: 200 },
        }],
    }
}

fn verdict(input: Input) -> Option<(&'static str, usize, Option<usize>)> {
    match check_flow(input) {
        Ok(()) => None,
        Err(Failure::Reject {
            code,
            span,
            conflict,
            ..
        }) => Some((code, span.start, conflict.map(|c| c.start))),
        Err(other) => panic!("{other:?}"),
    }
}

fn receiver() -> (Argument, Parameter) {
    arg(0, None, Mode::Inout)
}

#[test]
fn a_reserved_receiver_admits_copies_of_its_root() {
    use Mode::Own;
    // `c.step(c.n)`、`c.step(c.m)`：前端接受（复制在激活之前完成，不留借用）。
    for place in [N, M] {
        assert_eq!(
            verdict(call(true, vec![receiver(), arg(1, Some(place), Own)])),
            None
        );
    }
    // 激活时与仍存活的 Inout 实参重叠：`c.step2(&c.n, c.n)` 前端 L0135 `&`。
    assert_eq!(
        verdict(call(
            true,
            vec![
                receiver(),
                arg(1, Some(N), Mode::Inout),
                arg(2, Some(N), Own)
            ]
        )),
        Some(("LOAN_CONFLICT", 15, Some(11)))
    );
    // 两阶段只属于 receiver：另一根上的普通 Inout 实参立即生效，`c.step2(&d.n, d.n)` 前端 L0135 `n`。
    let mut other = call(
        true,
        vec![
            receiver(),
            arg(1, Some(N), Mode::Inout),
            arg(2, Some(N), Own),
        ],
    );
    other.locals.push(other.locals[0].clone());
    let Op::CallUnit { arguments, .. } = &mut other.blocks[0].statements[1].op else {
        unreachable!()
    };
    arguments[1].local = 1;
    arguments[2].local = 1;
    other.blocks[0].statements.insert(
        1,
        Statement {
            op: Op::Init(1),
            span: Span { start: 2, end: 3 },
        },
    );
    assert_eq!(verdict(other), Some(("LOAN_CONFLICT", 19, Some(15))));
    // 普通实参位置不推迟激活：`mutc(&c, c.n)` 前端 L0135 `n`。
    assert_eq!(
        verdict(call(false, vec![receiver(), arg(1, Some(N), Own)])),
        Some(("LOAN_CONFLICT", 15, Some(11)))
    );
}

#[test]
fn an_activated_receiver_conflicts_with_live_argument_loans() {
    use Mode::{Inout, Own, Shared};
    let conflict = Some(("LOAN_CONFLICT", 15, Some(11)));
    for (argument, expected) in [
        // `c.stepb(c.n)`：Borrow 实参持续到被调返回，激活时重叠，前端 L0135。
        (arg(1, Some(N), Shared), conflict),
        (arg(1, None, Shared), conflict),
        // `c.stepi(&c.n)`、`c.eat(c)`：独占借用与移出。
        (arg(1, Some(N), Inout), conflict),
        (arg(1, None, Own), conflict),
    ] {
        assert_eq!(
            verdict(call(true, vec![receiver(), argument])),
            expected,
            "{argument:?}"
        );
    }
}

#[test]
fn a_move_from_an_inout_receiver_conflicts_with_its_reservation_first() {
    // h.eat(h) 的实参在激活之前尝试移出，先于 Inout 形参本身的移出限制。
    let mut flow = call(true, vec![receiver(), arg(1, None, Mode::Own)]);
    flow.locals[0].root = Root::Exclusive;
    assert_eq!(verdict(flow), Some(("LOAN_CONFLICT", 15, Some(11))));
}

#[test]
fn a_reserved_receiver_still_needs_a_writable_available_root() {
    // `fun f(c: C) { c.step(c.n) }`：Borrow 根不可写，前端 L0134。
    let mut input = call(true, vec![receiver(), arg(1, Some(N), Mode::Own)]);
    input.locals[0].root = Root::Shared;
    input.locals[0].mutable = false;
    assert_eq!(verdict(input), Some(("LOAN_IMMUTABLE", 11, None)));
    // K3：不可变 handle receiver 与两阶段标记同时成立（`val c` 的 `c.step(c.n)`，前端接受）。
    let (mut handle, parameter) = receiver();
    handle.receiver = true;
    let mut input = call(true, vec![(handle, parameter), arg(1, Some(N), Mode::Own)]);
    input.locals[0].mutable = false;
    assert_eq!(verdict(input), None);
}

#[test]
fn reserved_receivers_are_well_formed() {
    let invalid = |input: Input| matches!(check_flow(input), Err(Failure::Invalid(_)));
    // 须有第一个实参，且是整根的 Inout。
    assert!(invalid(call(true, Vec::new())));
    assert!(invalid(call(true, vec![arg(0, None, Mode::Shared)])));
    assert!(invalid(call(true, vec![arg(0, Some(N), Mode::Inout)])));
    assert_eq!(verdict(call(true, vec![receiver()])), None);
}

#[test]
fn only_check_flow_admits_reserved_receivers() {
    // 其余入口不表达两阶段（与字段复制相同），报告不支持而不是丢弃标记。
    let reserved = call(true, vec![receiver()]);
    assert!(matches!(
        linear_diagnostics(&reserved),
        Err(Failure::Unsupported(_))
    ));
    // 清理计划只接受词法资源槽；换成词法资源后，拒绝来自两阶段门控。
    let mut lexical = reserved;
    lexical.types[0] = TypeClass::LexicalResource;
    assert!(matches!(
        graph::validate(lexical.clone()),
        Err(Failure::Unsupported(reason)) if reason.contains("两阶段")
    ));
    let plain = call(false, vec![receiver()]);
    assert!(linear_diagnostics(&plain).is_ok());
    let Op::CallUnit {
        reserved_receiver, ..
    } = &mut lexical.blocks[0].statements[1].op
    else {
        unreachable!()
    };
    *reserved_receiver = false;
    assert!(graph::validate(lexical).is_ok());
}

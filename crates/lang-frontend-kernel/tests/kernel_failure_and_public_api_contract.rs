//! lang-frontend-kernel 公开 Failure 枚举与只读 API 确定性契约测试。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::{dag_flags, flow_flags};
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{analyze, check_flow};

fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

#[test]
fn failure_variants_preserve_equality_clone_and_debug_contract() {
    let inv = Failure::Invalid("bad input");
    let unsup = Failure::Unsupported("out of scope");
    let rej = Failure::Reject {
        code: "MOVE_UNAVAILABLE",
        local: 2,
        span: span(4, 9),
        conflict: Some(span(1, 3)),
    };

    assert_eq!(inv.clone(), inv);
    assert_eq!(unsup.clone(), unsup);
    assert_eq!(rej.clone(), rej);
    assert_ne!(inv, unsup);
    assert_ne!(unsup, rej);
    assert!(format!("{rej:?}").contains("MOVE_UNAVAILABLE"));
    assert!(format!("{rej:?}").contains("conflict: Some"));
}

#[test]
fn public_read_only_entrypoints_are_deterministic_across_repeated_calls() {
    let input = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![Local {
            ty: 0,
            scoped: false,
            root: Root::Owned,
            mutable: true,
        }],
        callees: vec![vec![Parameter {
            ty: 0,
            mode: Mode::Own,
        }]],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: span(1, 2),
                },
                Statement {
                    op: Op::CallUnit {
                        callee: 0,
                        reserved_receiver: false,
                        arguments: vec![Argument {
                            local: 0,
                            span: span(10, 14),
                            field: None,
                            element: None,
                            receiver: false,
                            name: None,
                        }],
                    },
                    span: span(10, 15),
                },
            ],
            edge: Edge::Return,
            span: span(0, 20),
        }],
    };

    // 同一输入重复调用所有只读阶段入口，输出必须逐次完全一致。
    let v1 = validate(input.clone()).unwrap();
    let v2 = validate(input.clone()).unwrap();
    assert_eq!(v1.order(), v2.order());

    assert_eq!(check_flow(input.clone()), check_flow(input.clone()));
    assert_eq!(check_flow(input.clone()), Ok(()));

    let a1 = analyze(v1).unwrap();
    let a2 = analyze(v2).unwrap();
    assert_eq!(a1.graph().order(), a2.graph().order());

    let d1 = dag_flags(&input).unwrap();
    let d2 = dag_flags(&input).unwrap();
    let f1 = flow_flags(&input).unwrap();
    assert_eq!(d1, d2);
    assert_eq!(d1, f1);
}

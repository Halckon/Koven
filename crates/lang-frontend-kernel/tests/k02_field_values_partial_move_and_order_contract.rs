//! P1 / K02 `field_values::check` 与 `field_values::diagnostics` 部分移出与顺序契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：核对 Copyable 字段复制保留根、MoveOnly 字段
//! 部分移出报 `L0132` 且不消费根、整值交付后复用报 `L0131`，以及畸形输入 fail-closed。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::field_values::{
    self, Field, Input, Outcome, Rejection, ValueParameter, ValueUse,
};
use lang_frontend_kernel::input::{Mode, Span, TypeClass};

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn base_input() -> Input {
    // types: 0 = MoveOnly owner, 1 = Copyable field, 2 = MoveOnly field
    Input {
        source_len: 120,
        types: vec![
            TypeClass::LexicalResource,
            TypeClass::Copyable,
            TypeClass::PureMoveOnly,
        ],
        owner: 0,
        fields: vec![
            Field {
                owner: 0,
                ty: 1,
                span: sp(2, 6),
            },
            Field {
                owner: 0,
                ty: 2,
                span: sp(8, 12),
            },
        ],
        parameters: vec![
            ValueParameter {
                ty: 0,
                mode: Mode::Own,
                span: sp(14, 18),
            },
            ValueParameter {
                ty: 1,
                mode: Mode::Own,
                span: sp(20, 24),
            },
            ValueParameter {
                ty: 2,
                mode: Mode::Own,
                span: sp(26, 30),
            },
        ],
        uses: vec![],
    }
}

#[test]
fn k02_field_values_copyable_field_retains_root_and_whole_transfer_consumes() {
    let mut input = base_input();
    input.uses = vec![ValueUse {
        field: Some(0),
        parameter: 1,
        span: sp(40, 44),
    }];
    assert_eq!(field_values::check(&input), Ok(Outcome::Retained));

    input.uses.push(ValueUse {
        field: None,
        parameter: 0,
        span: sp(50, 54),
    });
    assert_eq!(field_values::check(&input), Ok(Outcome::Transferred));
}

#[test]
fn k02_field_values_partial_move_l0132_preserves_root_while_post_transfer_emits_l0131() {
    let mut input = base_input();
    input.uses = vec![
        // 1. 尝试部分移出 MoveOnly 字段 -> L0132，不消费根。
        ValueUse {
            field: Some(1),
            parameter: 2,
            span: sp(40, 44),
        },
        // 2. 随后整值交付仍合法并消费根。
        ValueUse {
            field: None,
            parameter: 0,
            span: sp(50, 54),
        },
        // 3. 整值交付后再读取 Copyable 字段 -> L0131，origin 指向整值交付点。
        ValueUse {
            field: Some(0),
            parameter: 1,
            span: sp(60, 64),
        },
    ];

    assert_eq!(
        field_values::check(&input),
        Ok(Outcome::Rejected {
            code: "L0132",
            primary: sp(40, 44),
            origin: sp(8, 12),
            parameter: sp(26, 30),
        })
    );

    let all: Vec<Rejection> = field_values::diagnostics(&input)
        .expect("valid input")
        .collect();
    assert_eq!(
        all,
        vec![
            Rejection {
                code: "L0132",
                primary: sp(40, 44),
                origin: sp(8, 12),
                parameter: sp(26, 30),
            },
            Rejection {
                code: "L0131",
                primary: sp(60, 64),
                origin: sp(50, 54),
                parameter: sp(20, 24),
            },
        ]
    );
}

#[test]
fn k02_field_values_malformed_types_and_modes_fail_closed() {
    // 形参类型与字段类型不匹配 -> Failure::Invalid。
    let mut bad_ty = base_input();
    bad_ty.uses.push(ValueUse {
        field: Some(0),
        parameter: 2,
        span: sp(40, 44),
    });
    assert!(matches!(
        field_values::check(&bad_ty),
        Err(Failure::Invalid(_))
    ));

    // 非 Own 形参 -> Failure::Unsupported。
    let mut shared_param = base_input();
    shared_param.parameters[1].mode = Mode::Shared;
    shared_param.uses.push(ValueUse {
        field: Some(0),
        parameter: 1,
        span: sp(40, 44),
    });
    assert!(matches!(
        field_values::check(&shared_param),
        Err(Failure::Unsupported(_))
    ));

    // Copyable 根 -> Failure::Unsupported。
    let mut copy_owner = base_input();
    copy_owner.types[0] = TypeClass::Copyable;
    assert!(matches!(
        field_values::check(&copy_owner),
        Err(Failure::Unsupported(_))
    ));
}

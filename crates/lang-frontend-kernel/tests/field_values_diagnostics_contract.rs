//! SPEC-1146：`field_values` 的 `Copyable`/部分移出/整值转移与 `diagnostics` 恢复契约。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::field_values::{self, Field, Input, Outcome, Rejection, ValueUse};
use lang_frontend_kernel::input::{Mode, Span, TypeClass, ValueParameter};

const fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn base_input(uses: Vec<ValueUse>) -> Input {
    Input {
        source_len: 200,
        types: vec![
            TypeClass::PureMoveOnly, // 0: owner
            TypeClass::Copyable,     // 1: copyable field
            TypeClass::PureMoveOnly, // 2: move-only field
        ],
        owner: 0,
        fields: vec![
            Field {
                owner: 0,
                ty: 1,
                span: span(1, 5),
            },
            Field {
                owner: 0,
                ty: 2,
                span: span(6, 10),
            },
        ],
        parameters: vec![
            ValueParameter {
                ty: 0,
                mode: Mode::Own,
                span: span(20, 26),
            },
            ValueParameter {
                ty: 1,
                mode: Mode::Own,
                span: span(28, 34),
            },
            ValueParameter {
                ty: 2,
                mode: Mode::Own,
                span: span(36, 42),
            },
        ],
        uses,
    }
}

#[test]
fn copyable_field_reads_retain_owner_until_whole_value_transfer() {
    let retained = base_input(vec![
        ValueUse {
            field: Some(0),
            parameter: 1,
            span: span(50, 55),
        },
        ValueUse {
            field: Some(0),
            parameter: 1,
            span: span(60, 65),
        },
    ]);
    assert_eq!(field_values::check(&retained), Ok(Outcome::Retained));

    let transferred = base_input(vec![
        ValueUse {
            field: Some(0),
            parameter: 1,
            span: span(50, 55),
        },
        ValueUse {
            field: None,
            parameter: 0,
            span: span(60, 65),
        },
    ]);
    assert_eq!(field_values::check(&transferred), Ok(Outcome::Transferred));
}

#[test]
fn partial_move_l0132_does_not_consume_owner_and_later_uses_report_l0131() {
    let input = base_input(vec![
        // 非法部分移出 MoveOnly 字段 -> L0132, origin 指向字段声明 6..10
        ValueUse {
            field: Some(1),
            parameter: 2,
            span: span(50, 55),
        },
        // 根未被消费，整值交付成功
        ValueUse {
            field: None,
            parameter: 0,
            span: span(60, 65),
        },
        // 整值交付后再读取 copyable 字段 -> L0131, origin 指向首次交付 60..65
        ValueUse {
            field: Some(0),
            parameter: 1,
            span: span(70, 75),
        },
        // 再次整值交付仍指向首次交付 60..65
        ValueUse {
            field: None,
            parameter: 0,
            span: span(80, 85),
        },
    ]);

    let diags: Vec<Rejection> = field_values::diagnostics(&input).unwrap().collect();
    assert_eq!(
        diags,
        [
            Rejection {
                code: "L0132",
                primary: span(50, 55),
                origin: span(6, 10),
                parameter: span(36, 42),
            },
            Rejection {
                code: "L0131",
                primary: span(70, 75),
                origin: span(60, 65),
                parameter: span(28, 34),
            },
            Rejection {
                code: "L0131",
                primary: span(80, 85),
                origin: span(60, 65),
                parameter: span(20, 26),
            },
        ]
    );
    assert_eq!(
        field_values::check(&input),
        Ok(Outcome::Rejected {
            code: "L0132",
            primary: span(50, 55),
            origin: span(6, 10),
            parameter: span(36, 42),
        })
    );
}

#[test]
fn invalid_order_owner_and_type_fail_before_semantic_diagnostics() {
    // 乱序操作数。
    let unordered = base_input(vec![
        ValueUse {
            field: Some(0),
            parameter: 1,
            span: span(60, 65),
        },
        ValueUse {
            field: Some(0),
            parameter: 1,
            span: span(55, 60),
        },
    ]);
    assert!(matches!(
        field_values::diagnostics(&unordered),
        Err(Failure::Invalid(_))
    ));

    // 字段 owner 与输入 owner 不匹配。
    let mut wrong_owner = base_input(vec![ValueUse {
        field: Some(0),
        parameter: 1,
        span: span(50, 55),
    }]);
    wrong_owner.fields[0].owner = 2;
    assert!(matches!(
        field_values::check(&wrong_owner),
        Err(Failure::Invalid(_))
    ));

    // 形参类型与所传值类型不匹配。
    let wrong_ty = base_input(vec![ValueUse {
        field: Some(0),
        parameter: 2,
        span: span(50, 55),
    }]);
    assert!(matches!(
        field_values::check(&wrong_ty),
        Err(Failure::Invalid(_))
    ));
}

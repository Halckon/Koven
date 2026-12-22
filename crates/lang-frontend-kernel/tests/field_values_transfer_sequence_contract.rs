//! SPEC-1202：`field_values::check` 与 `diagnostics` 的序列状态转移契约测试。
//! 覆盖 `Copyable` 字段移出保持 `Retained`、`MoveOnly` 字段部分移出报 `L0132` 但不消费整根、
//! 以及首次整根交付后所有后续字段/整根用途统一报 `L0131` 并溯源到首次整根交付。
use lang_frontend_kernel::field_values::{
    Field, Input, Outcome, Rejection, ValueParameter, ValueUse, check, diagnostics,
};
use lang_frontend_kernel::input::{Mode, Span, TypeClass};

fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn param(ty: usize, start: usize, end: usize) -> ValueParameter {
    ValueParameter {
        ty,
        mode: Mode::Own,
        span: span(start, end),
    }
}

fn value_use(field: Option<usize>, parameter: usize, start: usize, end: usize) -> ValueUse {
    ValueUse {
        field,
        parameter,
        span: span(start, end),
    }
}

#[test]
fn copyable_field_uses_retain_owner_without_diagnostics() {
    let input = Input {
        source_len: 120,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        owner: 0,
        fields: vec![Field {
            owner: 0,
            ty: 1,
            span: span(10, 14),
        }],
        parameters: vec![param(1, 20, 24)],
        uses: vec![value_use(Some(0), 0, 30, 36), value_use(Some(0), 0, 40, 46)],
    };
    assert_eq!(check(&input), Ok(Outcome::Retained));
    let diags: Vec<Rejection> = diagnostics(&input).expect("valid").collect();
    assert!(diags.is_empty());
}

#[test]
fn partial_move_only_field_rejection_does_not_mark_whole_root_moved() {
    let input = Input {
        source_len: 120,
        types: vec![TypeClass::PureMoveOnly, TypeClass::PureMoveOnly],
        owner: 0,
        fields: vec![Field {
            owner: 0,
            ty: 1,
            span: span(10, 14),
        }],
        parameters: vec![param(1, 20, 24), param(0, 26, 30)],
        uses: vec![
            // 部分移出 MoveOnly 字段 -> L0132（不消耗整根）。
            value_use(Some(0), 0, 32, 38),
            // 整根交付 -> 成为首次整根移动点。
            value_use(None, 1, 42, 46),
            // 整根交付后再访问字段或整根 -> 均报 L0131，origin 指向 (42, 46)。
            value_use(Some(0), 0, 50, 56),
            value_use(None, 1, 60, 64),
        ],
    };
    assert_eq!(
        check(&input),
        Ok(Outcome::Rejected {
            code: "L0132",
            primary: span(32, 38),
            origin: span(10, 14),
            parameter: span(20, 24),
        })
    );
    let diags: Vec<Rejection> = diagnostics(&input).expect("valid").collect();
    assert_eq!(
        diags,
        vec![
            Rejection {
                code: "L0132",
                primary: span(32, 38),
                origin: span(10, 14),
                parameter: span(20, 24),
            },
            Rejection {
                code: "L0131",
                primary: span(50, 56),
                origin: span(42, 46),
                parameter: span(20, 24),
            },
            Rejection {
                code: "L0131",
                primary: span(60, 64),
                origin: span(42, 46),
                parameter: span(26, 30),
            },
        ]
    );
}

#[test]
fn single_whole_root_use_reports_transferred() {
    let input = Input {
        source_len: 120,
        types: vec![TypeClass::PureMoveOnly],
        owner: 0,
        fields: Vec::new(),
        parameters: vec![param(0, 10, 14)],
        uses: vec![value_use(None, 0, 20, 24)],
    };
    assert_eq!(check(&input), Ok(Outcome::Transferred));
    let diags: Vec<Rejection> = diagnostics(&input).expect("valid").collect();
    assert!(diags.is_empty());
}

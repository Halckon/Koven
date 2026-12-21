//! SPEC-1183：`field_reborrow::check_with_bindings` 与 `diagnostics` 在三实参调用（`N = 3`）下的契约测试。
//! 覆盖重排形参绑定、失败访问不建立借用（后续同字段共享访问不误报 `L0135`）、
//! 共享父借用下多处独占借用的顺序诊断，以及不可变字段上的 `L0134` 归因。
use lang_frontend_kernel::field_reborrow::{
    Argument, FieldDecl, Input, Outcome, Rejection, Root, check_with_bindings, diagnostics,
};
use lang_frontend_kernel::input::{Field, Mode, Span, TypeClass, ValueParameter};

fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn field_decl(ty: usize, start: usize, end: usize, mutable: bool) -> FieldDecl {
    FieldDecl {
        field: Field {
            owner: 0,
            ty,
            span: span(start, end),
        },
        mutable,
    }
}

fn param(ty: usize, mode: Mode, start: usize, end: usize) -> ValueParameter {
    ValueParameter {
        ty,
        mode,
        span: span(start, end),
    }
}

fn arg(field: usize, place: Span, ampersand: Option<Span>) -> Argument {
    Argument {
        field,
        place,
        ampersand,
    }
}

#[test]
fn reordered_three_arg_bindings_accept_distinct_mutable_fields() {
    let input = Input::<3> {
        source_len: 120,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        root: Root::LocalOwner {
            ty: 0,
            span: span(1, 5),
        },
        fields: vec![
            field_decl(1, 10, 12, true),
            field_decl(1, 14, 16, true),
            field_decl(1, 18, 20, false),
        ],
        parameters: [
            param(1, Mode::Shared, 22, 26),
            param(1, Mode::Inout, 28, 32),
            param(1, Mode::Inout, 34, 38),
        ],
        arguments: [
            arg(0, span(42, 50), Some(span(40, 41))),
            arg(2, span(52, 60), None),
            arg(1, span(64, 72), Some(span(62, 63))),
        ],
    };
    assert_eq!(
        check_with_bindings(&input, [1, 0, 2]),
        Ok(Outcome::Accepted)
    );
    let diags: Vec<Rejection> = diagnostics(&input, [1, 0, 2]).expect("valid").collect();
    assert!(diags.is_empty());
}

#[test]
fn failed_immutable_write_does_not_establish_borrow_for_later_shared_read() {
    let input = Input::<3> {
        source_len: 120,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        root: Root::LocalOwner {
            ty: 0,
            span: span(1, 5),
        },
        fields: vec![field_decl(1, 10, 12, false)],
        parameters: [
            param(1, Mode::Inout, 20, 24),
            param(1, Mode::Shared, 26, 30),
            param(1, Mode::Inout, 32, 36),
        ],
        arguments: [
            // 第一个 Inout 写不可变字段 -> L0134（不建立独占借用）。
            arg(0, span(42, 50), Some(span(40, 41))),
            // 第二个 Borrow 读取同一字段 -> 应当允许，不能误报 L0135。
            arg(0, span(52, 60), None),
            // 第三个 Inout 仍报 L0134（而不是 L0135 冲突到第一个或第二个）。
            arg(0, span(64, 72), Some(span(62, 63))),
        ],
    };
    let diags: Vec<Rejection> = diagnostics(&input, [0, 1, 2]).expect("valid").collect();
    assert_eq!(
        diags,
        vec![
            Rejection {
                code: "L0134",
                primary: span(40, 41),
                origin: span(1, 5),
                parameter: span(20, 24),
            },
            Rejection {
                code: "L0134",
                primary: span(62, 63),
                origin: span(1, 5),
                parameter: span(32, 36),
            },
        ]
    );
    assert_eq!(
        check_with_bindings(&input, [0, 1, 2]),
        Ok(Outcome::Rejected {
            code: "L0134",
            primary: span(40, 41),
            origin: span(1, 5),
            parameter: span(20, 24),
        })
    );
}

#[test]
fn shared_parent_loan_rejects_every_exclusive_field_reborrow_with_root_origin() {
    let input = Input::<3> {
        source_len: 120,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        root: Root::ParentLoan(param(0, Mode::Shared, 1, 6)),
        fields: vec![field_decl(1, 10, 12, true), field_decl(1, 14, 16, true)],
        parameters: [
            param(1, Mode::Inout, 20, 24),
            param(1, Mode::Shared, 26, 30),
            param(1, Mode::Inout, 32, 36),
        ],
        arguments: [
            arg(0, span(42, 50), Some(span(40, 41))),
            arg(0, span(52, 60), None),
            arg(1, span(64, 72), Some(span(62, 63))),
        ],
    };
    let diags: Vec<Rejection> = diagnostics(&input, [0, 1, 2]).expect("valid").collect();
    assert_eq!(
        diags,
        vec![
            Rejection {
                code: "L0134",
                primary: span(40, 41),
                origin: span(1, 6),
                parameter: span(20, 24),
            },
            Rejection {
                code: "L0134",
                primary: span(62, 63),
                origin: span(1, 6),
                parameter: span(32, 36),
            },
        ]
    );
}

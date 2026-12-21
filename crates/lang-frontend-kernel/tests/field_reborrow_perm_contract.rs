//! SPEC-1145：`field_reborrow` 多实参置换、`diagnostics` 恢复与结构守卫契约。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::field_reborrow::{
    self, Argument, FieldDecl, Input, Outcome, Rejection, Root,
};
use lang_frontend_kernel::input::{Field, Mode, Span, TypeClass, ValueParameter};

const fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn param(ty: usize, mode: Mode, start: usize, end: usize) -> ValueParameter {
    ValueParameter {
        ty,
        mode,
        span: span(start, end),
    }
}

fn three_arg_input(
    root: Root,
    fields: Vec<FieldDecl>,
    parameters: [ValueParameter; 3],
    arguments: [Argument; 3],
) -> Input<3> {
    Input {
        source_len: 200,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        root,
        fields,
        parameters,
        arguments,
    }
}

#[test]
fn permutation_diagnostics_report_l0134_and_l0135_without_recording_failed_borrows() {
    let root = Root::LocalOwner {
        ty: 0,
        span: span(10, 14), // "item" width 4
    };
    let fields = vec![
        FieldDecl {
            field: Field {
                owner: 0,
                ty: 1,
                span: span(1, 3), // width 2
            },
            mutable: false,
        },
        FieldDecl {
            field: Field {
                owner: 0,
                ty: 1,
                span: span(4, 6), // width 2
            },
            mutable: true,
        },
    ];
    // 形参顺序: [0]=Shared, [1]=Inout, [2]=Inout
    let parameters = [
        param(1, Mode::Shared, 20, 26),
        param(1, Mode::Inout, 28, 34),
        param(1, Mode::Inout, 36, 42),
    ];
    // 源码实参顺序对应形参置换 [1, 2, 0]:
    // arg0 -> field 0 (immutable) with Inout (param 1) => L0134, 不写入 granted
    // arg1 -> field 1 (mutable)   with Inout (param 2) => 成功，写入 granted[1]
    // arg2 -> field 1 (mutable)   with Shared (param 0) => L0135, origin 指向 arg1
    let arguments = [
        Argument {
            field: 0,
            place: span(51, 58), // width 7 > 4+2
            ampersand: Some(span(50, 51)),
        },
        Argument {
            field: 1,
            place: span(61, 68),
            ampersand: Some(span(60, 61)),
        },
        Argument {
            field: 1,
            place: span(70, 77),
            ampersand: None,
        },
    ];
    let input = three_arg_input(root, fields, parameters, arguments);
    let perm = [1, 2, 0];

    let all: Vec<Rejection> = field_reborrow::diagnostics(&input, perm).unwrap().collect();
    assert_eq!(
        all,
        [
            Rejection {
                code: "L0134",
                primary: span(50, 51),
                origin: span(10, 14),
                parameter: span(28, 34),
            },
            Rejection {
                code: "L0135",
                primary: span(70, 77),
                origin: span(60, 61),
                parameter: span(20, 26),
            },
        ]
    );
    assert_eq!(
        field_reborrow::check_with_bindings(&input, perm),
        Ok(Outcome::Rejected {
            code: "L0134",
            primary: span(50, 51),
            origin: span(10, 14),
            parameter: span(28, 34),
        })
    );
}

#[test]
fn shared_parent_loan_allows_repeated_shared_reads_but_rejects_inout() {
    let root = Root::ParentLoan(param(0, Mode::Shared, 10, 14));
    let fields = vec![FieldDecl {
        field: Field {
            owner: 0,
            ty: 1,
            span: span(1, 3),
        },
        mutable: true,
    }];
    let parameters = [
        param(1, Mode::Shared, 20, 26),
        param(1, Mode::Shared, 28, 34),
        param(1, Mode::Shared, 36, 42),
    ];
    let arguments = [
        Argument {
            field: 0,
            place: span(50, 57),
            ampersand: None,
        },
        Argument {
            field: 0,
            place: span(60, 67),
            ampersand: None,
        },
        Argument {
            field: 0,
            place: span(70, 77),
            ampersand: None,
        },
    ];
    let ok_input = three_arg_input(root, fields.clone(), parameters, arguments);
    assert_eq!(field_reborrow::check(&ok_input), Ok(Outcome::Accepted));

    // 将第 2 个形参改为 Inout 并附 `&`：ParentLoan(Shared) 报 L0134。
    let mut bad_params = parameters;
    bad_params[1] = param(1, Mode::Inout, 28, 34);
    let mut bad_args = arguments;
    bad_args[1] = Argument {
        field: 0,
        place: span(61, 68),
        ampersand: Some(span(60, 61)),
    };
    let bad_input = three_arg_input(root, fields, bad_params, bad_args);
    assert_eq!(
        field_reborrow::check_with_bindings(&bad_input, [0, 1, 2]),
        Ok(Outcome::Rejected {
            code: "L0134",
            primary: span(60, 61),
            origin: span(10, 14),
            parameter: span(28, 34),
        })
    );
}

#[test]
fn invalid_permutation_and_marker_mismatch_fail_before_semantic_rejection() {
    let root = Root::LocalOwner {
        ty: 0,
        span: span(10, 14),
    };
    let fields = vec![FieldDecl {
        field: Field {
            owner: 0,
            ty: 1,
            span: span(1, 3),
        },
        mutable: false,
    }];
    let parameters = [
        param(1, Mode::Inout, 20, 26),
        param(1, Mode::Shared, 28, 34),
        param(1, Mode::Shared, 36, 42),
    ];
    let arguments = [
        Argument {
            field: 0,
            place: span(51, 58),
            ampersand: Some(span(50, 51)),
        },
        Argument {
            field: 0,
            place: span(60, 67),
            ampersand: None,
        },
        Argument {
            field: 0,
            place: span(70, 77),
            ampersand: None,
        },
    ];
    let input = three_arg_input(root, fields, parameters, arguments);

    // 重复或越界置换下标。
    assert!(matches!(
        field_reborrow::check_with_bindings(&input, [0, 0, 1]),
        Err(Failure::Invalid(_))
    ));
    assert!(matches!(
        field_reborrow::check_with_bindings(&input, [0, 1, 3]),
        Err(Failure::Invalid(_))
    ));

    // Inout 实参缺失 `&` 标记。
    let mut missing_amp = input;
    missing_amp.arguments[0].ampersand = None;
    assert!(matches!(
        field_reborrow::check_with_bindings(&missing_amp, [0, 1, 2]),
        Err(Failure::Invalid(_))
    ));
}

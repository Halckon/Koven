//! 字段重借：同一 owner 的兄弟字段按字段身份与授予先前 loan 的权限判定冲突，写入要求两种权限。
use lang_frontend_kernel::{
    Failure,
    field_reborrow::{
        Argument, FieldDecl, Input, Outcome, Rejection, Root, check, check_with_bindings,
        diagnostics,
    },
    field_values::{Field, ValueParameter},
    input::{Mode, Span, TypeClass},
};

fn s(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn parent(mode: Mode, span: Span) -> Root {
    Root::ParentLoan(ValueParameter { ty: 0, mode, span })
}

const ROOT_NAME: Span = Span {
    start: 144,
    end: 148,
};

// 基础区间来自 projected-reborrow-distinct-fields.ko；改变模式的单测使用合成位置。
fn example() -> Input {
    Input {
        source_len: 255,
        types: vec![TypeClass::PureMoveOnly, TypeClass::PureMoveOnly],
        root: parent(Mode::Inout, ROOT_NAME),
        fields: vec![
            FieldDecl {
                field: Field {
                    owner: 0,
                    ty: 1,
                    span: s(17, 21),
                },
                mutable: true,
            },
            FieldDecl {
                field: Field {
                    owner: 0,
                    ty: 1,
                    span: s(35, 40),
                },
                mutable: true,
            },
        ],
        parameters: [
            ValueParameter {
                ty: 1,
                mode: Mode::Shared,
                span: s(60, 79),
            },
            ValueParameter {
                ty: 1,
                mode: Mode::Inout,
                span: s(81, 101),
            },
        ],
        arguments: [
            Argument {
                field: 0,
                place: s(172, 181),
                ampersand: None,
            },
            Argument {
                field: 1,
                place: s(184, 194),
                ampersand: Some(s(183, 184)),
            },
        ],
    }
}

#[test]
fn siblings_use_field_identity_and_the_token_that_granted_the_earlier_loan() {
    let mut call = example();
    assert_eq!(check(&call), Ok(Outcome::Accepted));
    call.arguments[1].field = 0;
    assert_eq!(
        check(&call),
        Ok(Outcome::Rejected {
            code: "L0135",
            primary: s(183, 184),
            origin: s(172, 181),
            parameter: s(81, 101),
        })
    );
    call.parameters[0].mode = Mode::Inout;
    call.arguments[0].ampersand = Some(s(171, 172));
    call.parameters[1].mode = Mode::Shared;
    call.arguments[1].ampersand = None;
    assert_eq!(
        check(&call),
        Ok(Outcome::Rejected {
            code: "L0135",
            primary: s(184, 194),
            origin: s(171, 172),
            parameter: s(81, 101),
        })
    );
    call.parameters[0].mode = Mode::Shared;
    call.arguments[0].ampersand = None;
    assert_eq!(check(&call), Ok(Outcome::Accepted));
}

#[test]
fn a_write_requires_both_permissions_before_considering_sibling_conflicts() {
    for (mode, mutable) in [(Mode::Shared, true), (Mode::Inout, false)] {
        let mut call = example();
        call.root = parent(mode, ROOT_NAME);
        call.fields[0].mutable = mutable;
        call.arguments[1].field = 0;
        assert_eq!(
            check(&call),
            Ok(Outcome::Rejected {
                code: "L0134",
                primary: s(183, 184),
                origin: ROOT_NAME,
                parameter: s(81, 101),
            })
        );
    }
}

#[test]
fn only_a_granted_first_access_can_conflict_with_the_second() {
    let mut call = example();
    call.fields[0].mutable = false;
    call.arguments[1].field = 0;
    call.arguments[0].ampersand = Some(s(171, 172));
    call.arguments[1].ampersand = None;
    let errors = |input: &Input| diagnostics(input, [1, 0]).unwrap().collect::<Vec<_>>();
    let denied = Rejection {
        code: "L0134",
        primary: s(171, 172),
        origin: ROOT_NAME,
        parameter: s(81, 101),
    };
    assert_eq!(errors(&call), [denied]);
    call.fields[0].mutable = true;
    assert_eq!(
        errors(&call),
        [Rejection {
            code: "L0135",
            primary: s(184, 194),
            origin: s(171, 172),
            parameter: s(60, 79),
        }]
    );
    call.arguments[1].field = 1;
    assert!(errors(&call).is_empty());
}

#[test]
fn malformed_later_facts_cannot_be_hidden_by_an_earlier_user_error() {
    let mut base = example();
    base.root = parent(Mode::Shared, ROOT_NAME);
    base.parameters[0].mode = Mode::Inout;
    base.arguments[0].ampersand = Some(s(171, 172));
    assert_eq!(
        check(&base),
        Ok(Outcome::Rejected {
            code: "L0134",
            primary: s(171, 172),
            origin: s(144, 148),
            parameter: s(60, 79),
        })
    );
    assert_eq!(
        diagnostics(&base, [0, 1])
            .unwrap()
            .map(|r| (r.code, r.primary, r.origin, r.parameter))
            .collect::<Vec<_>>(),
        [
            ("L0134", s(171, 172), ROOT_NAME, s(60, 79)),
            ("L0134", s(183, 184), ROOT_NAME, s(81, 101)),
        ]
    );
    assert!(matches!(
        diagnostics(&base, [0, 0]),
        Err(Failure::Invalid(_))
    ));
    let corrupt: &[fn(&mut Input)] = &[
        |c| c.fields[1].field.span = c.fields[0].field.span,
        |c| c.fields[1].field.owner = 1,
        |c| c.fields[1].field.ty = 0,
        |c| c.arguments[1].field = usize::MAX,
        |c| c.arguments[1].place.end = c.source_len + 1,
        |c| c.arguments[1].ampersand = Some(s(180, 181)),
        |c| c.arguments[1].ampersand = Some(s(182, 184)),
        |c| c.arguments[1].ampersand = None,
        |c| c.parameters[1].span = c.parameters[0].span,
    ];
    for edit in corrupt {
        let mut call = base.clone();
        edit(&mut call);
        assert!(matches!(check(&call), Err(Failure::Invalid(_))));
        assert!(matches!(
            diagnostics(&call, [0, 1]),
            Err(Failure::Invalid(_))
        ));
    }
    base.types[1] = TypeClass::Unknown;
    assert!(matches!(check(&base), Err(Failure::Unsupported(_))));
    assert!(matches!(
        diagnostics(&base, [0, 1]),
        Err(Failure::Unsupported(_))
    ));
}

#[test]
fn disjoint_writes_may_coexist_and_the_first_write_is_the_alias_witness() {
    let mut call = example();
    call.arguments[0].ampersand = Some(s(171, 172));
    call.parameters[0].mode = Mode::Inout;
    assert_eq!(check(&call), Ok(Outcome::Accepted));
    call.arguments[1].field = 0;
    assert_eq!(
        check(&call),
        Ok(Outcome::Rejected {
            code: "L0135",
            primary: s(183, 184),
            origin: s(171, 172),
            parameter: s(81, 101),
        })
    );
    call.root = parent(Mode::Shared, ROOT_NAME);
    assert_eq!(
        check(&call),
        Ok(Outcome::Rejected {
            code: "L0134",
            primary: s(171, 172),
            origin: s(144, 148),
            parameter: s(60, 79),
        })
    );
}

#[test]
fn other_instantiations_can_share_declaration_offsets_but_not_supply_the_operand() {
    let mut call = example();
    call.types.push(TypeClass::PureMoveOnly);
    let mut other = call.fields[0];
    other.field.owner = 2;
    call.fields.push(other);
    assert_eq!(check(&call), Ok(Outcome::Accepted));
    call.arguments[0].field = 2;
    assert!(matches!(check(&call), Err(Failure::Invalid(_))));
}

#[test]
fn internally_impossible_source_evidence_is_invalid_before_checking_permissions() {
    let corrupt: &[fn(&mut Input)] = &[
        |c| c.arguments[1].ampersand = Some(s(181, 182)),
        |c| c.parameters[1].span.start = c.parameters[0].span.end,
        |c| c.root = parent(Mode::Inout, s(198, 202)),
        |c| c.root = parent(Mode::Inout, c.arguments[0].place),
        |c| c.arguments[1].place = s(184, 185),
        |c| c.parameters[1].mode = Mode::Own,
        |c| {
            c.types.push(TypeClass::PureMoveOnly);
            let mut other = c.fields[0];
            other.field.owner = 2;
            other.mutable = false;
            c.fields.push(other);
        },
    ];
    for (index, edit) in corrupt.iter().enumerate() {
        let mut call = example();
        edit(&mut call);
        assert!(
            matches!(check(&call), Err(Failure::Invalid(_))),
            "case {index}"
        );
    }
    let mut own = example();
    own.parameters[1].mode = Mode::Own;
    own.arguments[1].ampersand = None;
    assert!(matches!(check(&own), Err(Failure::Unsupported(_))));
}

#[test]
fn reversed_bindings_select_parameter_types_modes_and_labels_in_source_order() {
    let mut call = example();
    call.arguments[0].ampersand = Some(s(171, 172));
    call.arguments[1].ampersand = None;
    call.fields[0].field.ty = 0;
    call.parameters[1].ty = 0;
    assert_eq!(check_with_bindings(&call, [1, 0]), Ok(Outcome::Accepted));
    call.fields[0].field.ty = 1;
    assert!(matches!(
        check_with_bindings(&call, [1, 0]),
        Err(Failure::Invalid(_))
    ));

    call.parameters[1].ty = 1;
    call.arguments[1].field = 0;
    assert_eq!(
        check_with_bindings(&call, [1, 0]),
        Ok(Outcome::Rejected {
            code: "L0135",
            primary: s(184, 194),
            origin: s(171, 172),
            parameter: s(60, 79),
        })
    );
}

#[test]
fn reversed_bindings_check_write_permission_before_a_sibling_conflict() {
    let mut call = example();
    call.parameters[0].mode = Mode::Inout;
    call.parameters[1].mode = Mode::Shared;
    call.arguments[1].field = 0;
    call.root = parent(Mode::Shared, ROOT_NAME);
    assert_eq!(
        check_with_bindings(&call, [1, 0]),
        Ok(Outcome::Rejected {
            code: "L0134",
            primary: s(183, 184),
            origin: s(144, 148),
            parameter: s(60, 79),
        })
    );
}

#[test]
fn invalid_binding_or_later_argument_precedes_an_earlier_permission_error() {
    let mut call = example();
    call.root = parent(Mode::Shared, ROOT_NAME);
    call.parameters[0].mode = Mode::Inout;
    call.arguments[0].ampersand = Some(s(171, 172));
    // 两个形参的类型和模式相同，重复映射只能由排列校验捕获。
    for invalid in [[0, 0], [1, 1], [0, 2], [usize::MAX, 1]] {
        assert!(matches!(
            check_with_bindings(&call, invalid),
            Err(Failure::Invalid(_))
        ));
    }
    call.arguments[1].field = usize::MAX;
    assert!(matches!(
        check_with_bindings(&call, [1, 0]),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn local_fields_use_declaration_mutability_and_source_order_for_reversed_labels() {
    let mut call = example();
    call.root = Root::LocalOwner {
        ty: 0,
        span: ROOT_NAME,
    };
    call.arguments[0].ampersand = Some(s(171, 172));
    call.arguments[1].ampersand = None;
    // 第一个实参绑定第二个形参。另一个字段的 val 声明仍可共享读取。
    call.fields[1].mutable = false;
    assert_eq!(check_with_bindings(&call, [1, 0]), Ok(Outcome::Accepted));

    call.arguments[1].field = 0;
    assert_eq!(
        check_with_bindings(&call, [1, 0]),
        Ok(Outcome::Rejected {
            code: "L0135",
            primary: s(184, 194),
            origin: s(171, 172),
            parameter: s(60, 79),
        })
    );
    call.fields[0].mutable = false;
    assert_eq!(
        check_with_bindings(&call, [1, 0]),
        Ok(Outcome::Rejected {
            code: "L0134",
            primary: s(171, 172),
            origin: ROOT_NAME,
            parameter: s(81, 101),
        })
    );
    call.arguments[1].field = usize::MAX;
    assert!(matches!(
        check_with_bindings(&call, [1, 0]),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn a_local_root_requires_a_valid_move_only_binding_and_is_distinct_from_an_own_parameter() {
    let mut call = example();
    for (ty, span) in [
        (usize::MAX, ROOT_NAME),
        (1, ROOT_NAME),
        (0, s(144, 144)),
        (0, s(144, 256)),
        (0, s(198, 202)),
    ] {
        call.root = Root::LocalOwner { ty, span };
        assert!(matches!(check(&call), Err(Failure::Invalid(_))));
    }
    call.root = parent(Mode::Own, ROOT_NAME);
    assert!(matches!(check(&call), Err(Failure::Unsupported(_))));
    call.root = Root::LocalOwner {
        ty: 0,
        span: ROOT_NAME,
    };
    call.types[0] = TypeClass::LexicalResource;
    assert_eq!(check(&call), Ok(Outcome::Accepted));
    for class in [TypeClass::Unknown, TypeClass::Copyable, TypeClass::Error] {
        call.types[0] = class;
        assert!(matches!(check(&call), Err(Failure::Unsupported(_))));
    }
}

#[test]
fn interleaved_fields_keep_independent_loans_and_validate_the_last_binding_first() {
    let pair = example();
    let write = |field, start| Argument {
        field,
        place: s(start + 1, start + 11),
        ampersand: Some(s(start, start + 1)),
    };
    let mut call = Input {
        source_len: pair.source_len,
        types: pair.types,
        root: pair.root,
        fields: pair.fields,
        parameters: [60, 81, 102, 123].map(|start| ValueParameter {
            ty: 1,
            mode: Mode::Inout,
            span: s(start, start + 18),
        }),
        arguments: [write(0, 171), write(1, 185), write(0, 199), write(1, 213)],
    };
    let order = [2, 0, 3, 1];
    let errors: Vec<_> = diagnostics(&call, order).unwrap().collect();
    assert_eq!(
        errors,
        [
            Rejection {
                code: "L0135",
                primary: s(199, 200),
                origin: s(171, 172),
                parameter: s(123, 141)
            },
            Rejection {
                code: "L0135",
                primary: s(213, 214),
                origin: s(185, 186),
                parameter: s(81, 99)
            },
        ]
    );
    for invalid in [[2, 0, 3, 0], [2, 0, 3, usize::MAX]] {
        assert!(matches!(
            diagnostics(&call, invalid),
            Err(Failure::Invalid(_))
        ));
    }
    call.parameters[3].span = call.parameters[2].span;
    assert!(matches!(check(&call), Err(Failure::Invalid(_))));
    call.parameters[3].span = s(123, 141);
    call.arguments[3].field = usize::MAX;
    assert!(matches!(
        diagnostics(&call, order),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn a_field_call_requires_at_least_one_bound_place() {
    let pair = example();
    let single = Input {
        source_len: pair.source_len,
        types: pair.types,
        root: pair.root,
        fields: pair.fields,
        parameters: [pair.parameters[0]],
        arguments: [pair.arguments[0]],
    };
    assert_eq!(check(&single), Ok(Outcome::Accepted));
    let empty = Input {
        source_len: single.source_len,
        types: single.types,
        root: single.root,
        fields: single.fields,
        parameters: [],
        arguments: [],
    };
    assert!(matches!(check(&empty), Err(Failure::Invalid(_))));
}

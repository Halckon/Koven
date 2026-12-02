use koven_offline_kernel::{
    Failure,
    field_reborrow::{Argument, FieldDecl, Input, Outcome, check, check_with_bindings},
    field_values::{Field, ValueParameter},
    input::{Mode, Span, TypeClass},
};

fn s(start: usize, end: usize) -> Span {
    Span { start, end }
}

// 基础区间来自 projected-reborrow-distinct-fields.ko；改变模式的单测使用合成位置。
fn example() -> Input {
    Input {
        source_len: 255,
        types: vec![TypeClass::PureMoveOnly, TypeClass::PureMoveOnly],
        parent: ValueParameter {
            ty: 0,
            mode: Mode::Inout,
            span: s(144, 148),
        },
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
    for (parent, mutable) in [(Mode::Shared, true), (Mode::Inout, false)] {
        let mut call = example();
        call.parent.mode = parent;
        call.fields[0].mutable = mutable;
        call.arguments[1].field = 0;
        assert_eq!(
            check(&call),
            Ok(Outcome::Rejected {
                code: "L0134",
                primary: s(183, 184),
                origin: call.parent.span,
                parameter: s(81, 101),
            })
        );
    }
}

#[test]
fn malformed_later_facts_cannot_be_hidden_by_an_earlier_user_error() {
    let mut base = example();
    base.parent.mode = Mode::Shared;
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
    }
    base.types[1] = TypeClass::Unknown;
    assert!(matches!(check(&base), Err(Failure::Unsupported(_))));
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
    call.parent.mode = Mode::Shared;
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
        |c| c.parent.span = s(198, 202),
        |c| c.parent.span = c.arguments[0].place,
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
    call.parent.mode = Mode::Shared;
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
    call.parent.mode = Mode::Shared;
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

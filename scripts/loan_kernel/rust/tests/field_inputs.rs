//! 单 owner 字段查询的类型化输入契约。声明和用途均为同一合成源中的字节区间。
use koven_offline_kernel::Failure;
use koven_offline_kernel::field_values::{
    Field, Input, Outcome, Rejection, ValueParameter, ValueUse, check, diagnostics,
};
use koven_offline_kernel::input::{Mode, Span, TypeClass};

const PAIR: usize = 0;
const SWAPPED_PAIR: usize = 1;
const INT: usize = 2;
const CHAR: usize = 3;
const PAYLOAD: usize = 4;

fn span(start: usize) -> Span {
    Span {
        start,
        end: start + 1,
    }
}

fn usage(field: Option<usize>, parameter: usize, start: usize) -> ValueUse {
    ValueUse {
        field,
        parameter,
        span: span(start),
    }
}

fn input(uses: Vec<ValueUse>) -> Input {
    use TypeClass::{Copyable, PureMoveOnly};
    // 两个具体 Pair 实例共享字段的声明位置，替换后的 first/second 类型相反。
    let fields = [
        (PAIR, INT, 2),
        (PAIR, PAYLOAD, 4),
        (SWAPPED_PAIR, PAYLOAD, 2),
        (SWAPPED_PAIR, INT, 4),
    ];
    let types = vec![PureMoveOnly, PureMoveOnly, Copyable, Copyable, PureMoveOnly];
    let parameters = (0..types.len())
        .map(|ty| ValueParameter {
            ty,
            mode: Mode::Own,
            span: span(10 + ty),
        })
        .collect();
    Input {
        source_len: 100,
        types,
        owner: PAIR,
        fields: fields
            .map(|(owner, ty, pos)| Field {
                owner,
                ty,
                span: span(pos),
            })
            .into(),
        parameters,
        uses,
    }
}

#[test]
fn instantiated_owner_and_exact_value_type_control_the_selected_declarations() {
    let mut original = input(vec![usage(Some(0), INT, 25)]);
    assert_eq!(check(&original), Ok(Outcome::Retained));
    for (field, parameter) in [(Some(0), CHAR), (None, SWAPPED_PAIR)] {
        original.uses = vec![usage(field, parameter, 25)];
        assert!(matches!(check(&original), Err(Failure::Invalid(_))));
    }

    let mut swapped = input(vec![usage(Some(2), PAYLOAD, 25)]);
    swapped.owner = SWAPPED_PAIR;
    assert_eq!(
        check(&swapped),
        Ok(Outcome::Rejected {
            code: "L0132",
            primary: span(25),
            origin: span(2),
            parameter: span(10 + PAYLOAD),
        })
    );
    swapped.uses = vec![usage(Some(3), INT, 25)];
    assert_eq!(check(&swapped), Ok(Outcome::Retained));
    // 同类型且对应同一字段声明位置，换用另一实例的身份仍须拒绝。
    swapped.uses = vec![usage(Some(0), INT, 25)];
    assert!(matches!(check(&swapped), Err(Failure::Invalid(_))));
}

#[test]
fn a_second_identity_cannot_turn_a_move_only_field_into_a_copy() {
    let mut cfg = input(vec![usage(Some(4), INT, 25)]);
    // 同一 Pair 的第二个字段原本是 PAYLOAD。不能另给它一个可复制的身份。
    cfg.fields.push(Field {
        ty: INT,
        ..cfg.fields[1]
    });
    let result = check(&cfg);
    assert!(matches!(result, Err(Failure::Invalid(_))), "{result:?}");
}

#[test]
fn distinct_declarations_may_touch_but_cannot_overlap_even_if_unused() {
    let mut cfg = input(vec![usage(Some(1), PAYLOAD, 25)]);
    // 字段表按身份索引，允许乱序。另一实例化可复用完整声明区间。
    cfg.fields[0].span = Span { start: 1, end: 4 };
    cfg.fields[2].span = cfg.fields[0].span;
    assert!(matches!(
        check(&cfg),
        Ok(Outcome::Rejected { code: "L0132", .. })
    ));

    // 未使用的声明只重叠一部分时，先拒绝坏表，不能给出源码诊断。
    cfg.fields[2].span = span(2);
    assert!(matches!(check(&cfg), Err(Failure::Invalid(_))));
}

#[test]
fn last_value_use_and_empty_body_preserve_both_move_only_owner_classes() {
    for owner_class in [TypeClass::PureMoveOnly, TypeClass::LexicalResource] {
        let mut cfg = input(vec![]);
        cfg.types[PAIR] = owner_class;
        assert_eq!(check(&cfg), Ok(Outcome::Retained));
        cfg.uses = vec![usage(Some(0), INT, 20), usage(Some(0), INT, 21)];
        assert_eq!(check(&cfg), Ok(Outcome::Retained));
        assert_eq!(diagnostics(&cfg).unwrap().next(), None);
        cfg.uses.push(usage(None, PAIR, 22));
        assert_eq!(check(&cfg), Ok(Outcome::Transferred));
        assert_eq!(diagnostics(&cfg).unwrap().next(), None);
    }
    for owner_class in [TypeClass::Copyable, TypeClass::Unknown, TypeClass::Error] {
        let mut cfg = input(vec![]);
        cfg.types[PAIR] = owner_class;
        assert!(matches!(check(&cfg), Err(Failure::Unsupported(_))));
    }
}

#[test]
fn move_origin_precedes_partial_move_for_both_noncopyable_field_classes() {
    for field_class in [TypeClass::PureMoveOnly, TypeClass::LexicalResource] {
        let mut cfg = input(vec![usage(Some(1), PAYLOAD, 27)]);
        cfg.types[PAYLOAD] = field_class;
        assert_eq!(
            check(&cfg),
            Ok(Outcome::Rejected {
                code: "L0132",
                primary: span(27),
                origin: span(4),
                parameter: span(10 + PAYLOAD),
            })
        );
        cfg.uses.insert(0, usage(None, PAIR, 21));
        assert_eq!(
            check(&cfg),
            Ok(Outcome::Rejected {
                code: "L0131",
                primary: span(27),
                origin: span(21),
                parameter: span(10 + PAYLOAD),
            })
        );
    }
}

#[test]
fn rejected_field_moves_leave_the_root_available_until_the_first_whole_handoff() {
    let cfg = input(vec![
        usage(Some(1), PAYLOAD, 20),
        usage(Some(1), PAYLOAD, 21),
        usage(Some(0), INT, 22),
        usage(None, PAIR, 23),
        usage(None, PAIR, 24),
        usage(Some(1), PAYLOAD, 25),
        usage(Some(0), INT, 26),
    ]);
    let rejection = |code, primary, origin, parameter| Rejection {
        code,
        primary: span(primary),
        origin: span(origin),
        parameter: span(10 + parameter),
    };
    assert_eq!(
        diagnostics(&cfg).unwrap().collect::<Vec<_>>(),
        [
            rejection("L0132", 20, 4, PAYLOAD),
            rejection("L0132", 21, 4, PAYLOAD),
            rejection("L0131", 24, 23, PAIR),
            rejection("L0131", 25, 23, PAYLOAD),
            rejection("L0131", 26, 23, INT),
        ]
    );
    assert_eq!(
        check(&cfg),
        Ok(Outcome::Rejected {
            code: "L0132",
            primary: span(20),
            origin: span(4),
            parameter: span(10 + PAYLOAD),
        })
    );
}

#[test]
fn all_referenced_ids_and_ranges_are_validated_before_user_rejections() {
    // 第一处本应触发 L0132，后续任何未解析的输入都须使整项查询失效。
    let graph = || input(vec![usage(Some(1), PAYLOAD, 25), usage(Some(0), INT, 30)]);
    type Mutation = fn(&mut Input);
    let invalid: &[(&str, Mutation)] = &[
        ("owner type", |cfg| cfg.owner = usize::MAX),
        ("field type", |cfg| cfg.fields[0].ty = usize::MAX),
        ("field owner", |cfg| cfg.fields[0].owner = usize::MAX),
        // 即使类型相同，重复访问也应复用同一个字段下标。
        ("duplicate field identity", |cfg| {
            cfg.fields.push(cfg.fields[0])
        }),
        ("parameter type", |cfg| cfg.parameters[INT].ty = usize::MAX),
        ("field index", |cfg| cfg.uses[1].field = Some(usize::MAX)),
        ("parameter index", |cfg| cfg.uses[1].parameter = usize::MAX),
        ("mismatched value type", |cfg| cfg.uses[1].parameter = CHAR),
        ("overlapping uses", |cfg| {
            cfg.uses[1].span = cfg.uses[0].span
        }),
        ("reversed uses", |cfg| cfg.uses[1].span = span(24)),
    ];
    for (reason, change) in invalid {
        let mut cfg = graph();
        change(&mut cfg);
        assert!(matches!(check(&cfg), Err(Failure::Invalid(_))), "{reason}");
        assert!(
            matches!(diagnostics(&cfg), Err(Failure::Invalid(_))),
            "{reason}"
        );
    }
    for span in [
        Span { start: 30, end: 30 },
        Span { start: 31, end: 30 },
        span(100),
    ] {
        let mut cfg = graph();
        cfg.uses[1].span = span;
        assert!(matches!(check(&cfg), Err(Failure::Invalid(_))));
        let mut cfg = graph();
        cfg.fields[0].span = span;
        assert!(matches!(check(&cfg), Err(Failure::Invalid(_))));
        let mut cfg = graph();
        cfg.parameters[INT].span = span;
        assert!(matches!(check(&cfg), Err(Failure::Invalid(_))));
    }
}

#[test]
fn unsupported_later_parameter_precedes_an_earlier_source_rejection() {
    let graph = || input(vec![usage(Some(1), PAYLOAD, 25), usage(Some(0), INT, 30)]);
    for mode in [Mode::Shared, Mode::Inout] {
        let mut cfg = graph();
        cfg.parameters[INT].mode = mode;
        assert!(matches!(check(&cfg), Err(Failure::Unsupported(_))));
        assert!(matches!(diagnostics(&cfg), Err(Failure::Unsupported(_))));
    }
    for class in [TypeClass::Unknown, TypeClass::Error] {
        let mut cfg = graph();
        cfg.types[INT] = class;
        assert!(matches!(check(&cfg), Err(Failure::Unsupported(_))));
        assert!(matches!(diagnostics(&cfg), Err(Failure::Unsupported(_))));
    }
}

#[test]
fn both_consumers_can_share_the_selected_parameter_and_its_full_span() {
    use koven_offline_kernel::{input as neutral, return_origin::caller};

    let declaration = Span { start: 10, end: 24 };
    let selected: neutral::ValueParameter = caller::ValueParameter {
        ty: PAYLOAD,
        mode: Mode::Own,
        span: declaration,
    };
    let mut cfg = input(vec![usage(Some(1), PAYLOAD, 30)]);
    cfg.parameters[PAYLOAD] = selected;
    assert_eq!(
        check(&cfg),
        Ok(Outcome::Rejected {
            code: "L0132",
            primary: span(30),
            origin: span(4),
            parameter: declaration,
        })
    );
}

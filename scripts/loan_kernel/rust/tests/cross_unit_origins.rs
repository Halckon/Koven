//! 直接交付双文件基线的已解析事实；所有位置都是所属文件内的字节区间。
use koven_offline_kernel::{
    input::{Mode, Span, TypeClass},
    return_origin::{
        Field, FieldReturn, Formal, Forward, Input, OriginUnit, Signature, UnitFailure,
        UnitLengths, check_units, prove_units,
    },
};

const LEAF: &str = include_str!("../../differential_cases/wrapper-origin-project/src/lib/Leaf.ko");
const WRAPPER: &str =
    include_str!("../../differential_cases/wrapper-origin-project/src/app/Wrap.ko");

fn site(source: &str, start: usize, token: &str) -> Span {
    let end = start + token.len();
    assert_eq!(&source[start..end], token);
    Span { start, end }
}

fn fixture() -> Input<UnitLengths> {
    let signature = |parameters: [Span; 2], from| Signature {
        parameters: parameters.map(|span| Formal {
            ty: 0,
            mode: Mode::Shared,
            span,
        }),
        from,
        result: 1,
    };
    Input {
        source_len: UnitLengths {
            leaf: LEAF.len(),
            wrapper: WRAPPER.len(),
        },
        types: vec![TypeClass::PureMoveOnly, TypeClass::PureMoveOnly],
        fields: vec![Field {
            owner: 0,
            ty: 1,
            stable: true,
            span: site(LEAF, 29, "name"),
        }],
        leaf: signature([site(LEAF, 60, "spare"), site(LEAF, 82, "selected")], 1),
        returned: FieldReturn {
            root: 1,
            field: 0,
            span: site(LEAF, 131, "selected.name"),
        },
        wrapper: signature(
            [site(WRAPPER, 64, "source"), site(WRAPPER, 87, "second")],
            0,
        ),
        exits: vec![
            Forward {
                arguments: [1, 0],
                span: site(WRAPPER, 170, "leaf(second, source)"),
            },
            Forward {
                arguments: [1, 0],
                span: site(WRAPPER, 204, "leaf(second, source)"),
            },
        ],
    }
}

#[test]
fn leaf_declarations_must_agree_before_any_wrapper_exit_is_judged() {
    let mut input = fixture();
    let field = input.fields[0];
    // 同一声明在另一实例化下可以有不同类型。所选行及其下标仍属于原表。
    input.types.push(TypeClass::PureMoveOnly);
    input.fields.insert(
        0,
        Field {
            owner: 2,
            ty: 0,
            ..field
        },
    );
    input.returned.field = 1;
    let proof = prove_units(&input).unwrap();
    assert_eq!(proof.field(), 1);
    assert!(std::ptr::eq(proof.field_declaration(), &input.fields[1]));

    input.wrapper.from = 1;
    assert!(matches!(
        check_units(&input),
        Err(UnitFailure::Mismatch { .. })
    ));
    for invalid in [
        Field {
            owner: 2,
            stable: false,
            ..field
        },
        Field { ty: 0, ..field },
        Field {
            span: Span {
                start: field.span.start + 1,
                ..field.span
            },
            ..field
        },
    ] {
        input.fields[0] = invalid;
        assert!(
            matches!(check_units(&input), Err(UnitFailure::Invalid(_))),
            "{invalid:?}"
        );
    }
}

#[test]
fn project_baseline_and_each_files_own_origin_mismatch() {
    assert_eq!(check_units(&fixture()), Ok(()));
    let leaf = LEAF.replace("selected.name", "spare.name");
    let mut input = fixture();
    input.source_len.leaf = leaf.len();
    input.returned = FieldReturn {
        root: 0,
        field: 0,
        span: site(&leaf, 131, "spare.name"),
    };
    assert_eq!(
        check_units(&input),
        Err(UnitFailure::Mismatch {
            unit: OriginUnit::Leaf,
            local: 0,
            span: site(&leaf, 131, "spare.name"),
            declared: site(&leaf, 82, "selected"),
        })
    );
    let wrapper = WRAPPER.replace(
        "    return leaf(second, source)",
        "    return leaf(source, second)",
    );
    let mut input = fixture();
    input.exits[1] = Forward {
        arguments: [0, 1],
        span: site(&wrapper, 204, "leaf(source, second)"),
    };
    assert_eq!(
        check_units(&input),
        Err(UnitFailure::Mismatch {
            unit: OriginUnit::Wrapper,
            local: 1,
            span: site(&wrapper, 204, "leaf(source, second)"),
            declared: site(&wrapper, 64, "source"),
        })
    );
}

#[test]
fn identical_offsets_in_two_units_keep_the_origin_of_each_failure() {
    let mut input = fixture();
    let span = input.returned.span;
    let declared = input.leaf.parameters[1].span;
    input.wrapper.from = 1;
    input.wrapper.parameters[1].span = declared;
    input.exits[0].span = span;
    input.exits.reverse(); // 不匹配出口的枚举顺序与源码顺序相反。
    input.returned.root = 0;
    let error = |unit| {
        Err(UnitFailure::Mismatch {
            unit,
            local: 0,
            span,
            declared,
        })
    };
    assert_eq!(check_units(&input), error(OriginUnit::Leaf));
    input.returned.root = 1;
    assert_eq!(check_units(&input), error(OriginUnit::Wrapper));
}

#[test]
fn every_span_uses_its_own_units_limit_before_origin_comparison() {
    for role in 0..5 {
        let mut input = fixture();
        input.returned.root = 0; // 同时存在来源错误，必须先报告不完整的输入。
        let invalid = if role < 3 {
            Span {
                start: LEAF.len(),
                end: LEAF.len() + 1,
            }
        } else {
            // 加长 leaf，确保错误 wrapper 位置完全落在另一文件的有效范围。
            input.source_len.leaf = WRAPPER.len() + 20;
            Span {
                start: WRAPPER.len(),
                end: WRAPPER.len() + 1,
            }
        };
        let target = match role {
            0 => &mut input.leaf.parameters[1].span,
            1 => &mut input.fields[0].span,
            2 => &mut input.returned.span,
            3 => &mut input.wrapper.parameters[1].span,
            _ => &mut input.exits[1].span,
        };
        *target = invalid;
        assert!(
            matches!(check_units(&input), Err(UnitFailure::Invalid(_))),
            "role {role}"
        );
    }
}

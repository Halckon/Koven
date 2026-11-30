//! 手工关联同一份 .ko 的声明和每个正常返回，不读取 Python 或 v1 的来源判定。
use koven_offline_kernel::Failure;
use koven_offline_kernel::input::{Mode, Span, TypeClass};
use koven_offline_kernel::return_origin::{
    Field, FieldReturn, Formal, Forward, Input, Signature, check,
};

const LAST_USE: &str = include_str!("../../differential_cases/wrapper-origin-last-use.ko");
const LIVE_SOURCE: &str = include_str!("../../differential_cases/wrapper-origin-live-source.ko");
const WRONG_LEAF: &str = include_str!("../../differential_cases/wrapper-origin-wrong-leaf.ko");
const WRONG_BRANCH: &str = include_str!("../../differential_cases/wrapper-origin-wrong-branch.ko");

// 每个锚点在前缀限定后必须唯一。仅用于把已给出的身份定位到原始源码字节。
fn anchor(source: &str, prefix: &str, text: &str) -> Span {
    let needle = format!("{prefix}{text}");
    let mut matches = source.match_indices(&needle);
    let start = matches.next().unwrap().0 + prefix.len();
    assert!(matches.next().is_none());
    Span {
        start,
        end: start + text.len(),
    }
}

fn fixture(source: &str, returned_root: usize, calls: &[(&str, [usize; 2])]) -> Input {
    let formal = |name| Formal {
        ty: 0,
        mode: Mode::Shared,
        span: anchor(source, "borrow ", name),
    };
    let body = if returned_root == 1 {
        "selected.name"
    } else {
        "spare.name"
    };
    Input {
        source_len: source.len(),
        types: vec![TypeClass::PureMoveOnly, TypeClass::PureMoveOnly],
        fields: vec![Field {
            owner: 0,
            ty: 1,
            span: anchor(source, "val ", "name"),
            stable: true,
        }],
        leaf: Signature {
            parameters: [formal("spare"), formal("selected")],
            from: 1,
            result: 1,
        },
        returned: FieldReturn {
            root: returned_root,
            field: 0,
            span: anchor(source, "= ", body),
        },
        wrapper: Signature {
            parameters: [formal("source"), formal("second")],
            from: 0,
            result: 1,
        },
        exits: calls
            .iter()
            .map(|(expression, arguments)| Forward {
                arguments: *arguments,
                span: anchor(source, "", expression),
            })
            .collect(),
    }
}

#[test]
fn both_caller_bodies_share_the_same_valid_callee_proof() {
    for source in [LAST_USE, LIVE_SOURCE] {
        let input = fixture(source, 1, &[("leaf(second, source)", [1, 0])]);
        let proof = check(&input).unwrap();
        assert_eq!((proof.source_parameter(), proof.field()), (0, 0));
        assert!(std::ptr::eq(proof.signature(), &input.wrapper));
    }
}

#[test]
fn the_wrong_leaf_reports_the_actual_field_expression_and_leaf_declaration() {
    let input = fixture(WRONG_LEAF, 0, &[("leaf(second, source)", [1, 0])]);
    assert_eq!(
        check(&input).err(),
        Some(Failure::Reject {
            code: "L0162",
            local: 0,
            span: Span {
                start: 119,
                end: 129
            },
            conflict: Some(Span { start: 70, end: 78 }),
        })
    );
}

#[test]
fn each_wrapper_exit_remaps_the_leafs_result_parameter_independently() {
    let input = fixture(
        WRONG_BRANCH,
        1,
        &[
            ("leaf(second, source)", [1, 0]),
            ("leaf(source, second)", [0, 1]),
        ],
    );
    assert_eq!(
        check(&input).err(),
        Some(Failure::Reject {
            code: "L0162",
            local: 1,
            span: Span {
                start: 291,
                end: 311
            },
            conflict: Some(Span {
                start: 151,
                end: 157
            }),
        })
    );
}

#[test]
fn the_same_slot_in_two_inputs_keeps_each_proofs_own_declaration() {
    let left = fixture(LAST_USE, 1, &[("leaf(second, source)", [1, 0])]);
    let mut right = fixture(LIVE_SOURCE, 1, &[("leaf(second, source)", [1, 0])]);
    right.fields[0].span = Span { start: 0, end: 1 };
    let l = check(&left).unwrap();
    let r = check(&right).unwrap();
    assert_eq!(l.field(), r.field());
    assert!(std::ptr::eq(l.field_declaration(), &left.fields[0]));
    assert!(std::ptr::eq(r.field_declaration(), &right.fields[0]));
    assert_ne!(l.field_declaration().span, r.field_declaration().span);
}

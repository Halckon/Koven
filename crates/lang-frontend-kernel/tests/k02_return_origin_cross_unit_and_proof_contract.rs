//! P1 / K02 `return_origin` 跨文件证明、`check_parameter` 与最早出口诊断契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：核对 `prove_units`/`check_units` 双文件长度与证明字段、
//! leaf 优先与 wrapper 最早不匹配出口（`L0162`），以及不稳定字段与畸形区间 fail-closed。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{Mode, Span, TypeClass};
use lang_frontend_kernel::return_origin::{
    self, Field, FieldReturn, Formal, Forward, Input, OriginUnit, Signature, UnitFailure,
    UnitLengths,
};

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn sig(from: usize, base: usize) -> Signature {
    Signature {
        parameters: [
            Formal {
                ty: 0,
                mode: Mode::Shared,
                span: sp(base, base + 2),
            },
            Formal {
                ty: 0,
                mode: Mode::Shared,
                span: sp(base + 3, base + 5),
            },
        ],
        from,
        result: 1,
    }
}

fn cross_unit_input() -> Input<UnitLengths> {
    Input {
        source_len: UnitLengths {
            leaf: 40,
            wrapper: 120,
        },
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        fields: vec![Field {
            owner: 0,
            ty: 1,
            span: sp(2, 6),
            stable: true,
        }],
        leaf: sig(1, 10),
        returned: FieldReturn {
            root: 1,
            field: 0,
            span: sp(24, 32),
        },
        wrapper: sig(0, 50),
        exits: vec![
            Forward {
                arguments: [1, 0],
                span: sp(70, 80),
            },
            Forward {
                arguments: [0, 0],
                span: sp(95, 105),
            },
        ],
    }
}

#[test]
fn k02_return_origin_prove_units_tracks_cross_file_lengths_and_field_declaration() {
    let input = cross_unit_input();
    let proof = return_origin::prove_units(&input).expect("valid cross-unit proof");
    assert_eq!(proof.source_parameter(), 0);
    assert_eq!(proof.field(), 0);
    assert!(proof.field_declaration().stable);
    assert_eq!(return_origin::check_units(&input), Ok(()));
}

#[test]
fn k02_return_origin_mismatch_reports_leaf_first_and_earliest_wrapper_exit() {
    // 1. 直接核对 check_parameter：同槽放行、异槽报 L0162。
    assert_eq!(
        return_origin::check_parameter((0, sp(2, 4)), (0, sp(10, 14))),
        Ok(())
    );
    assert_eq!(
        return_origin::check_parameter((0, sp(2, 4)), (1, sp(10, 14))),
        Err(Failure::Reject {
            code: "L0162",
            local: 1,
            span: sp(10, 14),
            conflict: Some(sp(2, 4)),
        })
    );

    // 2. wrapper 两个出口均错且逆序排列 -> 报告源码更早的出口 sp(70, 80)。
    let mut bad_wrapper = cross_unit_input();
    bad_wrapper.exits[0].arguments = [0, 1];
    bad_wrapper.exits[1].arguments = [0, 1];
    bad_wrapper.exits.reverse();
    assert_eq!(
        return_origin::check_units(&bad_wrapper),
        Err(UnitFailure::Mismatch {
            unit: OriginUnit::Wrapper,
            local: 1,
            span: sp(70, 80),
            declared: sp(50, 52),
        })
    );

    // 3. leaf 自身亦错 -> leaf 优先于 wrapper 报错。
    bad_wrapper.returned.root = 0;
    assert_eq!(
        return_origin::check_units(&bad_wrapper),
        Err(UnitFailure::Mismatch {
            unit: OriginUnit::Leaf,
            local: 0,
            span: sp(24, 32),
            declared: sp(13, 15),
        })
    );
}

#[test]
fn k02_return_origin_unstable_field_and_malformed_spans_fail_closed() {
    // 不稳定字段 -> UnitFailure::Unsupported。
    let mut unstable = cross_unit_input();
    unstable.fields[0].stable = false;
    assert!(matches!(
        return_origin::check_units(&unstable),
        Err(UnitFailure::Unsupported(_))
    ));

    // leaf 区间越过 UnitLengths::leaf（即使小于 wrapper 长度）-> UnitFailure::Invalid。
    let mut bad_leaf_span = cross_unit_input();
    bad_leaf_span.returned.span = sp(35, 45);
    assert!(matches!(
        return_origin::check_units(&bad_leaf_span),
        Err(UnitFailure::Invalid(_))
    ));

    // 无正常出口 -> UnitFailure::Unsupported。
    let mut no_exits = cross_unit_input();
    no_exits.exits.clear();
    assert!(matches!(
        return_origin::check_units(&no_exits),
        Err(UnitFailure::Unsupported(_))
    ));
}

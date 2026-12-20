//! `return_origin::check_parameter`、`check_units`、`prove_units` 契约验证（SPEC-1135）。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{Mode, Span, TypeClass};
use lang_frontend_kernel::return_origin::{
    self, Field, FieldReturn, Formal, Forward, Input, OriginUnit, Signature, UnitFailure,
    UnitLengths,
};

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn make_unit_input(leaf_root: usize, wrapper_args: [usize; 2]) -> Input<UnitLengths> {
    let sig = Signature {
        parameters: [
            Formal {
                ty: 0,
                mode: Mode::Shared,
                span: sp(0, 4),
            },
            Formal {
                ty: 0,
                mode: Mode::Shared,
                span: sp(5, 9),
            },
        ],
        from: 0,
        result: 1,
    };

    Input {
        source_len: UnitLengths {
            leaf: 40,
            wrapper: 40,
        },
        types: vec![TypeClass::LexicalResource, TypeClass::Copyable],
        fields: vec![Field {
            owner: 0,
            ty: 1,
            span: sp(10, 14),
            stable: true,
        }],
        leaf: sig,
        returned: FieldReturn {
            root: leaf_root,
            field: 0,
            span: sp(21, 28),
        },
        wrapper: sig,
        exits: vec![Forward {
            arguments: wrapper_args,
            span: sp(21, 30),
        }],
    }
}

#[test]
fn check_parameter_accepts_same_root_and_rejects_mismatch_with_l0162() {
    let declared = sp(2, 6);
    let expr = sp(10, 18);

    assert_eq!(
        return_origin::check_parameter((0, declared), (0, expr)),
        Ok(())
    );
    assert_eq!(
        return_origin::check_parameter((0, declared), (1, expr)),
        Err(Failure::Reject {
            code: "L0162",
            local: 1,
            span: expr,
            conflict: Some(declared),
        })
    );
}

#[test]
fn check_units_and_prove_units_distinguish_leaf_and_wrapper_failures() {
    let valid = make_unit_input(0, [0, 1]);
    assert_eq!(return_origin::check_units(&valid), Ok(()));
    assert!(return_origin::prove_units(&valid).is_ok());

    // leaf 返回了错误根 1 -> UnitFailure::Mismatch { unit: OriginUnit::Leaf, .. }
    let bad_leaf = make_unit_input(1, [0, 1]);
    assert!(matches!(
        return_origin::check_units(&bad_leaf),
        Err(UnitFailure::Mismatch {
            unit: OriginUnit::Leaf,
            local: 1,
            ..
        })
    ));

    // wrapper 转发了错误根 1 -> UnitFailure::Mismatch { unit: OriginUnit::Wrapper, .. }
    let bad_wrapper = make_unit_input(0, [1, 0]);
    assert!(matches!(
        return_origin::check_units(&bad_wrapper),
        Err(UnitFailure::Mismatch {
            unit: OriginUnit::Wrapper,
            local: 1,
            ..
        })
    ));
}

//! Pure Unit production ownership regressions (SPEC-0392 §655–§656):
//! - Element assignment diverging-operand drop truncation (`drop_planner/assignment.rs`)
//! - Field-projection assignment target liveness (`dataflow/liveness.rs`)

#[path = "support/borrow_rejection_unit.rs"]
mod borrow_rejection_unit;
#[path = "support/parser_test_assertions.rs"]
mod parser_test_assertions;

use lang_frontend::{
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    type_checking::standard_environments,
};

#[test]
fn unit_element_assignment_diverging_index_or_value_emits_no_replaced_element_drop() {
    for case in [
        "fun run(inout slots: Array<String>) { slots[return] = \"new\" }",
        "fun run(inout slots: Array<String>) { slots[0] = (return) }",
    ] {
        for rooted in [false, true] {
            let (_, unit) = borrow_rejection_unit::checked(
                case,
                "unit_flow_liveness.ko",
                rooted,
                standard_environments(),
            );
            assert!(
                unit.diagnostics().is_empty(),
                "Unit ({rooted}) diagnostics for `{case}`: {:?}",
                unit.diagnostics()
            );
            assert!(
                !unit
                    .drops()
                    .iter()
                    .any(|d| matches!(d.target(), UnitDropTarget::ReplacedElement(_))),
                "Unit ({rooted}) must not emit ReplacedElement drop for diverging `{case}`: {:?}",
                unit.drops()
            );
        }
    }

    // Negative control: normal non-diverging element assignment still emits ReplacedElement drop.
    let normal = "fun run(inout slots: Array<String>) { slots[0] = \"new\" }";
    for rooted in [false, true] {
        let (_, unit) = borrow_rejection_unit::checked(
            normal,
            "unit_flow_liveness.ko",
            rooted,
            standard_environments(),
        );
        assert!(
            unit.diagnostics().is_empty(),
            "Unit ({rooted}) diagnostics: {:?}",
            unit.diagnostics()
        );
        assert!(
            unit.drops()
                .iter()
                .any(|d| matches!(d.target(), UnitDropTarget::ReplacedElement(_))),
            "Unit ({rooted}) normal element assignment should emit ReplacedElement drop: {:?}",
            unit.drops()
        );
    }
}

#[test]
fn unit_field_projection_assignment_keeps_owner_live_until_after_assignment() {
    let text = "class Holder(var item: String)\n\
                fun peek(borrow h: Holder): Int = 0\n\
                fun run(): Int {\n\
                    var h = Holder(\"a\")\n\
                    val n = peek(h)\n\
                    h.item = \"b\"\n\
                    return n\n\
                }";
    for rooted in [false, true] {
        let (_, unit) = borrow_rejection_unit::checked(
            text,
            "unit_flow_liveness.ko",
            rooted,
            standard_environments(),
        );
        assert!(
            unit.diagnostics().is_empty(),
            "Unit ({rooted}) diagnostics: {:?}",
            unit.diagnostics()
        );
        assert!(
            !unit.drops().iter().any(|d| {
                matches!(d.target(), UnitDropTarget::Named(_))
                    && matches!(
                        d.point(),
                        UnitDropPoint::AfterExpression(_) | UnitDropPoint::CallReturn(_)
                    )
            }),
            "Unit ({rooted}) must not drop `h` prematurely at `peek(h)` before `h.item = \"b\"`: {:?}",
            unit.drops()
        );
        assert!(
            unit.drops().iter().any(|d| {
                matches!(d.target(), UnitDropTarget::Named(_))
                    && matches!(d.point(), UnitDropPoint::ControlTransfer(_))
            }),
            "Unit ({rooted}) should drop `h` at `return n` after `h.item = \"b\"`: {:?}",
            unit.drops()
        );
        assert!(
            unit.drops()
                .iter()
                .any(|d| matches!(d.target(), UnitDropTarget::ReplacedField { .. })),
            "Unit ({rooted}) should still emit ReplacedField drop for `h.item = \"b\"`: {:?}",
            unit.drops()
        );
    }
}

#[test]
fn unit_elvis_with_diverging_rhs_preserves_owner_liveness_across_non_null_path() {
    let text = "fun maybe(borrow s: String): Int? = 1\n\
                fun peek(borrow s: String): Int = 0\n\
                fun run(): Int {\n\
                    val s = \"a\"\n\
                    val x = maybe(s) ?: return 0\n\
                    return x + peek(s)\n\
                }";
    for rooted in [false, true] {
        let (_, unit) = borrow_rejection_unit::checked(
            text,
            "unit_flow_liveness.ko",
            rooted,
            standard_environments(),
        );
        assert!(
            unit.diagnostics().is_empty(),
            "Unit ({rooted}) diagnostics: {:?}",
            unit.diagnostics()
        );
        assert!(
            !unit.drops().iter().any(|d| {
                matches!(d.target(), UnitDropTarget::Named(_))
                    && matches!(
                        d.point(),
                        UnitDropPoint::AfterExpression(_) | UnitDropPoint::CallReturn(_)
                    )
            }),
            "Unit ({rooted}) must not drop `s` at `maybe(s)` when non-null path continues to `peek(s)`: {:?}",
            unit.drops()
        );
        assert!(
            unit.drops().iter().any(|d| {
                matches!(d.target(), UnitDropTarget::Named(_))
                    && matches!(d.point(), UnitDropPoint::ControlTransfer(_))
            }),
            "Unit ({rooted}) should drop `s` at control transfers after `maybe(s)`: {:?}",
            unit.drops()
        );
    }
}

#[test]
fn unit_call_with_diverging_argument_does_not_keep_owner_live_for_dead_trailing_argument() {
    let text = "fun sink(a: Int, b: Int, c: Int): Int = 0\n\
                fun peek(borrow s: String): Int = 0\n\
                fun run(cond: Boolean): Int {\n\
                    val s = \"a\"\n\
                    if (cond) {\n\
                        sink(peek(s), return 0, peek(s))\n\
                    }\n\
                    return 0\n\
                }";
    for rooted in [false, true] {
        let (_, unit) = borrow_rejection_unit::checked(
            text,
            "unit_flow_liveness.ko",
            rooted,
            standard_environments(),
        );
        assert!(
            unit.diagnostics().is_empty(),
            "Unit ({rooted}) diagnostics: {:?}",
            unit.diagnostics()
        );
        assert!(
            unit.drops().iter().any(|d| {
                matches!(d.target(), UnitDropTarget::Named(_))
                    && matches!(d.point(), UnitDropPoint::CallReturn(_))
            }),
            "Unit ({rooted}) should drop `s` at `peek(s)` CallReturn when trailing `peek(s)` after `return 0` is dead: {:?}",
            unit.drops()
        );
    }
}

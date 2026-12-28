//! Pure Unit production ownership regressions (SPEC-0392 §655–§661):
//! - Element assignment diverging-operand drop truncation (`drop_planner/assignment.rs`)
//! - Field-projection assignment target liveness (`dataflow/liveness.rs`)
//! - Generic Elvis non-null liveness & Call diverging-argument truncation (`dataflow/liveness.rs`)
//! - Propagate & generic Elvis drop-planner divergence handling (`drop_planner/expression.rs`)
//! - Binary/Index/Call diverging prefix liveness truncation (`dataflow/liveness.rs`)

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
fn unit_element_assignment_keeps_the_last_receiver_until_commit_or_return() {
    for body in [
        "var ys = arrayOf<Unit?>(null); ys[0] = xs[if (stop) { return } else 0]",
        "var ys = arrayOf(0); ys[0] = if (stop) { return } else 1",
        "var ys = arrayOf(0); ys[if (stop) { return } else 0] = 1",
    ] {
        let source = format!("fun run(xs: List<Unit>, stop: Boolean) {{ {body} }}");
        for rooted in [false, true] {
            let (_, unit) = borrow_rejection_unit::checked(
                &source,
                "unit_flow_liveness.ko",
                rooted,
                standard_environments(),
            );
            assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
            // Only ys is owned. Its two mutually exclusive drops must not
            // become a BranchExit drop before the element has been replaced.
            let points = unit
                .drops()
                .iter()
                .filter(|drop| matches!(drop.target(), UnitDropTarget::Named(_)))
                .map(|drop| drop.point())
                .collect::<Vec<_>>();
            assert!(
                matches!(
                    points.as_slice(),
                    [
                        UnitDropPoint::ControlTransfer(_),
                        UnitDropPoint::AfterExpression(_)
                    ]
                ),
                "{body} (rooted={rooted}): {points:?}"
            );
        }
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
fn unit_field_projection_assignment_rhs_call_keeps_owner_live_until_after_assignment() {
    let text = "class Holder(var item: String)\n\
                fun read(borrow h: Holder): String = \"b\"\n\
                fun run(): Int {\n\
                    var h = Holder(\"a\")\n\
                    h.item = read(h)\n\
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
            !unit.drops().iter().any(|d| {
                matches!(d.target(), UnitDropTarget::Named(_))
                    && matches!(d.point(), UnitDropPoint::CallReturn(_))
            }),
            "Unit ({rooted}) must not drop `h` prematurely at `read(h)` CallReturn before `h.item = read(h)` writes: {:?}",
            unit.drops()
        );
        assert!(
            unit.drops()
                .iter()
                .any(|d| matches!(d.target(), UnitDropTarget::ReplacedField { .. })),
            "Unit ({rooted}) should still emit ReplacedField drop for `h.item = read(h)`: {:?}",
            unit.drops()
        );
        assert!(
            unit.drops().iter().any(|d| {
                matches!(d.target(), UnitDropTarget::Named(_))
                    && matches!(d.point(), UnitDropPoint::ControlTransfer(_))
            }),
            "Unit ({rooted}) should drop `h` at `return 0` after `h.item = read(h)`: {:?}",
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
                    val y = peek(s)\n\
                    return x + y\n\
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
        let call_return_drops: Vec<_> = unit
            .drops()
            .iter()
            .filter(|d| {
                matches!(d.target(), UnitDropTarget::Named(_))
                    && matches!(d.point(), UnitDropPoint::CallReturn(_))
            })
            .collect();
        assert_eq!(
            call_return_drops.len(),
            1,
            "Unit ({rooted}) should emit only 1 CallReturn drop for `s` (at second `peek(s)`, not `maybe(s)`), got {call_return_drops:?}"
        );
        assert!(
            unit.drops().iter().any(|d| {
                matches!(d.target(), UnitDropTarget::Named(_))
                    && matches!(d.point(), UnitDropPoint::ControlTransfer(_))
            }),
            "Unit ({rooted}) should drop `s` at control transfer `return 0` as well: {:?}",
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

#[test]
fn unit_propagate_with_diverging_operand_emits_no_duplicate_control_transfer_drop() {
    let text = "fun run(): Int? {\n\
                    val s = \"a\"\n\
                    val x = (return null)?\n\
                    return x\n\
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
        let named_drops: Vec<_> = unit
            .drops()
            .iter()
            .filter(|d| matches!(d.target(), UnitDropTarget::Named(_)))
            .collect();
        assert_eq!(
            named_drops.len(),
            1,
            "Unit ({rooted}) should emit exactly 1 ControlTransfer drop for `s` (at inner `return`), not a duplicate at outer `?`: {named_drops:?}"
        );
    }
}

#[test]
fn unit_generic_elvis_with_diverging_rhs_keeps_following_scope_drops_reachable() {
    let text = "fun maybe(): Int? = 1\n\
                fun run(): Int {\n\
                    val s = \"a\"\n\
                    val x = maybe() ?: return 0\n\
                    val y = s\n\
                    return x\n\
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
                    && matches!(d.point(), UnitDropPoint::ControlTransfer(_))
            }),
            "Unit ({rooted}) should still emit ControlTransfer drop for `y` after `maybe() ?: return 0`: {:?}",
            unit.drops()
        );
    }
}

#[test]
fn unit_diverging_binary_lhs_ignores_dead_rhs_liveness() {
    let text = "fun peek(borrow s: String): Int = 0\n\
                fun run(cond: Boolean): Int {\n\
                    val s = \"a\"\n\
                    if (cond) {\n\
                        val _ = (return 0) == peek(s)\n\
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
            !unit.drops().iter().any(|d| {
                matches!(d.target(), UnitDropTarget::Named(_))
                    && matches!(d.point(), UnitDropPoint::CallReturn(_))
            }),
            "Unit ({rooted}) should not emit CallReturn drop on dead `peek(s)` RHS: {:?}",
            unit.drops()
        );
    }
}

#[test]
fn unit_generic_and_escaping_elvis_preserve_non_null_path_moves_when_rhs_diverges() {
    let normal_elvis = "fun maybe(): Int? = 1\n\
                        fun take(own value: String): Int = 0\n\
                        fun run(own value: String): Int {\n\
                            val x = maybe() ?: return 0\n\
                            val a = take(value)\n\
                            return x + a + take(value)\n\
                        }";
    let escaping_elvis = "fun maybe(): Int? = 1\n\
                          fun sink(own x: Int): Int = x\n\
                          fun take(own value: String): Int = 0\n\
                          fun run(own value: String): Int {\n\
                              val _ = sink(maybe() ?: return 0)\n\
                              val a = take(value)\n\
                              return a + take(value)\n\
                          }";
    for (label, text) in [("normal", normal_elvis), ("escaping", escaping_elvis)] {
        for rooted in [false, true] {
            let (_, unit) = borrow_rejection_unit::checked(
                text,
                "unit_flow_liveness.ko",
                rooted,
                standard_environments(),
            );
            assert!(
                unit.diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == "L0131"),
                "{label} Unit ({rooted}) should report L0131 on non-null path after diverging Elvis RHS, got {:?}",
                unit.diagnostics()
            );
        }
    }
}

#[test]
fn unit_diverging_string_interpolation_and_when_condition_truncate_dead_liveness() {
    let string_text = "fun peek(borrow s: String): Int = 0\n\
                       fun run(cond: Boolean): Int {\n\
                           val s = \"a\"\n\
                           if (cond) {\n\
                               val _ = \"${peek(s)}-${return 0}-${peek(s)}\"\n\
                           }\n\
                           return 0\n\
                       }";
    let when_text = "fun peek(borrow s: String): Int = 0\n\
                     fun run(x: Int): Int {\n\
                         val s = \"a\"\n\
                         val _ = when (x) {\n\
                             return 0 -> peek(s)\n\
                             else -> 0\n\
                         }\n\
                         return 0\n\
                     }";
    for (label, text) in [("string", string_text), ("when", when_text)] {
        for rooted in [false, true] {
            let (_, unit) = borrow_rejection_unit::checked(
                text,
                "unit_flow_liveness.ko",
                rooted,
                standard_environments(),
            );
            assert!(
                unit.diagnostics().is_empty(),
                "{label} Unit ({rooted}) diagnostics: {:?}",
                unit.diagnostics()
            );
            if label == "string" {
                assert!(
                    unit.drops().iter().any(|d| {
                        matches!(d.target(), UnitDropTarget::Named(_))
                            && matches!(d.point(), UnitDropPoint::CallReturn(_))
                    }),
                    "{label} Unit ({rooted}) should drop `s` at live `peek(s)` CallReturn when trailing `${{peek(s)}}` is dead: {:?}",
                    unit.drops()
                );
            } else {
                assert!(
                    !unit.drops().iter().any(|d| {
                        matches!(d.target(), UnitDropTarget::Named(_))
                            && matches!(d.point(), UnitDropPoint::CallReturn(_))
                    }),
                    "{label} Unit ({rooted}) should not emit CallReturn drop for dead `when` arm `peek(s)`: {:?}",
                    unit.drops()
                );
            }
        }
    }
}

#[test]
fn unit_element_and_map_assignment_diverging_index_truncate_dead_value_liveness() {
    let element_text = "fun peek(borrow s: String): String = \"b\"\n\
                        fun run(cond: Boolean, inout slots: Array<String>): Int {\n\
                            val s = \"a\"\n\
                            if (cond) {\n\
                                slots[return 0] = peek(s)\n\
                            }\n\
                            return 0\n\
                        }";
    let map_text = "fun peek(borrow s: String): String = \"b\"\n\
                    fun run(cond: Boolean, inout m: MutableMap<Int, String>): Int {\n\
                        val s = \"a\"\n\
                        if (cond) {\n\
                            m[return 0] = peek(s)\n\
                        }\n\
                        return 0\n\
                    }";
    for (label, text) in [("element", element_text), ("map", map_text)] {
        for rooted in [false, true] {
            let (_, unit) = borrow_rejection_unit::checked(
                text,
                "unit_flow_liveness.ko",
                rooted,
                standard_environments(),
            );
            assert!(
                unit.diagnostics().is_empty(),
                "{label} Unit ({rooted}) diagnostics: {:?}",
                unit.diagnostics()
            );
            assert!(
                !unit.drops().iter().any(|d| {
                    matches!(d.target(), UnitDropTarget::Named(_))
                        && matches!(d.point(), UnitDropPoint::CallReturn(_))
                }),
                "{label} Unit ({rooted}) should not emit CallReturn drop for dead `peek(s)` value: {:?}",
                unit.drops()
            );
            assert!(
                !unit
                    .drops()
                    .iter()
                    .any(|d| matches!(d.target(), UnitDropTarget::ReplacedElement(_))),
                "{label} Unit ({rooted}) should not emit ReplacedElement drop: {:?}",
                unit.drops()
            );
        }
    }
}

#[test]
fn unit_diverging_binary_rhs_non_null_assert_and_assignment_rhs_truncate_dead_liveness() {
    let binary_rhs = "fun peek(borrow s: String): Int = 0\n\
                      fun run(cond: Boolean): Int {\n\
                          val s = \"a\"\n\
                          if (cond) {\n\
                              val _ = peek(s) == error(\"boom\")\n\
                          }\n\
                          return peek(s)\n\
                      }";
    let non_null_nothing = "fun peek(borrow s: String): Int = 0\n\
                            fun run(cond: Boolean, x: Nothing?): Int {\n\
                                val s = \"a\"\n\
                                if (cond) {\n\
                                    val a = peek(s)\n\
                                    val b = x!!\n\
                                }\n\
                                return peek(s)\n\
                            }";
    let field_assign_rhs = "class Holder(var item: String)\n\
                            fun peek(borrow s: String): Int = 0\n\
                            fun fail(): String = error(\"boom\")\n\
                            fun run(cond: Boolean): Int {\n\
                                val s = \"a\"\n\
                                var h = Holder(\"init\")\n\
                                if (cond) {\n\
                                    val a = peek(s)\n\
                                    h.item = fail()\n\
                                }\n\
                                return peek(s)\n\
                            }";
    let index_rhs = "fun peek(borrow s: String): Int = 0\n\
                     fun failIndex(): Int = error(\"boom\")\n\
                     fun run(cond: Boolean, borrow slots: Array<Int>): Int {\n\
                         val s = \"a\"\n\
                         if (cond) {\n\
                             val a = peek(s)\n\
                             val b = slots[failIndex()]\n\
                         }\n\
                         return peek(s)\n\
                     }";
    for (label, text) in [
        ("binary_rhs", binary_rhs),
        ("non_null_nothing", non_null_nothing),
        ("field_assign_rhs", field_assign_rhs),
        ("index_rhs", index_rhs),
    ] {
        for rooted in [false, true] {
            let (_, unit) = borrow_rejection_unit::checked(
                text,
                "unit_flow_liveness.ko",
                rooted,
                standard_environments(),
            );
            assert!(
                unit.diagnostics().is_empty(),
                "{label} Unit ({rooted}) diagnostics: {:?}",
                unit.diagnostics()
            );
            assert!(
                unit.drops().iter().any(|d| {
                    matches!(d.target(), UnitDropTarget::Named(_))
                        && matches!(d.point(), UnitDropPoint::CallReturn(_))
                }),
                "{label} Unit ({rooted}) should emit CallReturn drop on `peek(s)` before unreachable trailing branch: {:?}",
                unit.drops()
            );
        }
    }
}

#[test]
fn unit_diverging_elvis_and_map_element_assignment_rhs_and_index_root_truncate_dead_liveness() {
    let elvis_lhs = "fun peek(borrow s: String): Int = 0\n\
                     fun failOpt(): Int? = error(\"boom\")\n\
                     fun run(cond: Boolean): Int {\n\
                         val s = \"a\"\n\
                         if (cond) {\n\
                             val a = peek(s)\n\
                             val b = failOpt() ?: peek(s)\n\
                         }\n\
                         return peek(s)\n\
                     }";
    let elvis_rhs = "fun peek(borrow s: String): Int = 0\n\
                     fun failInt(): Int = error(\"boom\")\n\
                     fun run(cond: Boolean, opt: Int?): Int {\n\
                         val s = \"a\"\n\
                         if (cond) {\n\
                             val a = opt ?: (peek(s) + failInt())\n\
                             return a\n\
                         }\n\
                         return peek(s)\n\
                     }";
    let map_rhs = "fun peek(borrow s: String): Int = 0\n\
                   fun failStr(): String = error(\"boom\")\n\
                   fun run(cond: Boolean, inout m: MutableMap<Int, String>): Int {\n\
                       val s = \"a\"\n\
                       if (cond) {\n\
                           val a = peek(s)\n\
                           m[0] = failStr()\n\
                       }\n\
                       return peek(s)\n\
                   }";
    let elem_rhs = "fun peek(borrow s: String): Int = 0\n\
                    fun failStr(): String = error(\"boom\")\n\
                    fun run(cond: Boolean, inout slots: Array<String>): Int {\n\
                        val s = \"a\"\n\
                        if (cond) {\n\
                            val a = peek(s)\n\
                            slots[0] = failStr()\n\
                        }\n\
                        return peek(s)\n\
                    }";
    for (label, text) in [
        ("elvis_lhs", elvis_lhs),
        ("elvis_rhs", elvis_rhs),
        ("map_rhs", map_rhs),
        ("elem_rhs", elem_rhs),
    ] {
        for rooted in [false, true] {
            let (_, unit) = borrow_rejection_unit::checked(
                text,
                "unit_flow_liveness.ko",
                rooted,
                standard_environments(),
            );
            assert!(
                unit.diagnostics().is_empty(),
                "{label} Unit ({rooted}) diagnostics: {:?}",
                unit.diagnostics()
            );
            assert!(
                unit.drops().iter().any(|d| {
                    matches!(d.target(), UnitDropTarget::Named(_))
                        && matches!(d.point(), UnitDropPoint::CallReturn(_))
                }),
                "{label} Unit ({rooted}) should emit CallReturn drop on `peek(s)` when following branch diverges: {:?}",
                unit.drops()
            );
        }
    }
}

#[test]
fn unit_diverging_non_nothing_typed_operands_truncate_dead_liveness() {
    let binary_call_lhs = "fun makeInt(x: Int): Int = x\n\
                           fun peek(borrow s: String): Int = 0\n\
                           fun run(cond: Boolean): Int {\n\
                               val s = \"a\"\n\
                               if (cond) {\n\
                                   val a = peek(s)\n\
                                   val _ = makeInt(return 0) == peek(s)\n\
                               }\n\
                               return 0\n\
                           }";
    let call_diverging_arg = "fun makeInt(x: Int): Int = x\n\
                              fun sink(a: Int, b: Int, c: Int): Int = 0\n\
                              fun peek(borrow s: String): Int = 0\n\
                              fun run(cond: Boolean): Int {\n\
                                  val s = \"a\"\n\
                                  if (cond) {\n\
                                      sink(peek(s), makeInt(return 0), peek(s))\n\
                                  }\n\
                                  return 0\n\
                              }";
    let string_diverging_part = "fun makeInt(x: Int): Int = x\n\
                                 fun peek(borrow s: String): Int = 0\n\
                                 fun run(cond: Boolean): Int {\n\
                                     val s = \"a\"\n\
                                     if (cond) {\n\
                                         val _ = \"${peek(s)}-${makeInt(return 0)}-${peek(s)}\"\n\
                                     }\n\
                                     return 0\n\
                                 }";
    for (label, text) in [
        ("binary_call_lhs", binary_call_lhs),
        ("call_diverging_arg", call_diverging_arg),
        ("string_diverging_part", string_diverging_part),
    ] {
        for rooted in [false, true] {
            let (_, unit) = borrow_rejection_unit::checked(
                text,
                "unit_flow_liveness.ko",
                rooted,
                standard_environments(),
            );
            assert!(
                unit.diagnostics().is_empty(),
                "{label} Unit ({rooted}) diagnostics: {:?}",
                unit.diagnostics()
            );
            let call_return_drops: Vec<_> = unit
                .drops()
                .iter()
                .filter(|d| {
                    matches!(d.target(), UnitDropTarget::Named(_))
                        && matches!(d.point(), UnitDropPoint::CallReturn(_))
                })
                .collect();
            assert_eq!(
                call_return_drops.len(),
                1,
                "{label} Unit ({rooted}) should emit 1 CallReturn drop on live `peek(s)` when trailing `peek(s)` after diverging non-Nothing operand is dead, got {call_return_drops:?}"
            );
        }
    }
}

#[test]
fn unit_diverging_for_source_and_when_subject_truncate_dead_liveness() {
    let for_source = "fun makeInt(x: Int): Int = x\n\
                      fun peek(borrow s: String): Int = 0\n\
                      fun run(cond: Boolean): Int {\n\
                          val s = \"a\"\n\
                          if (cond) {\n\
                              val a = peek(s)\n\
                              for (item in makeInt(return 0)..1) {\n\
                                  val b = peek(s)\n\
                              }\n\
                          }\n\
                          return peek(s)\n\
                      }";
    let when_subject = "fun makeInt(x: Int): Int = x\n\
                        fun peek(borrow s: String): Int = 0\n\
                        fun run(cond: Boolean): Int {\n\
                            val s = \"a\"\n\
                            if (cond) {\n\
                                val a = peek(s)\n\
                                val _ = when (makeInt(return 0)) {\n\
                                    1 -> peek(s)\n\
                                    else -> 0\n\
                                }\n\
                            }\n\
                            return peek(s)\n\
                        }";
    for (label, text) in [("for_source", for_source), ("when_subject", when_subject)] {
        for rooted in [false, true] {
            let (_, unit) = borrow_rejection_unit::checked(
                text,
                "unit_flow_liveness.ko",
                rooted,
                standard_environments(),
            );
            assert!(
                unit.diagnostics().is_empty(),
                "{label} Unit ({rooted}) diagnostics: {:?}",
                unit.diagnostics()
            );
            let call_return_drops: Vec<_> = unit
                .drops()
                .iter()
                .filter(|d| {
                    matches!(d.target(), UnitDropTarget::Named(_))
                        && matches!(d.point(), UnitDropPoint::CallReturn(_))
                })
                .collect();
            assert_eq!(
                call_return_drops.len(),
                2,
                "{label} Unit ({rooted}) should emit 2 CallReturn drops (one before diverging `{label}`, one at `return peek(s)`), got {call_return_drops:?}"
            );
        }
    }
}

#[test]
fn unit_diverging_non_nothing_index_does_not_keep_array_root_live() {
    let text = "fun peek(borrow slots: Array<Int>): Int = 0\n\
                fun makeIndex(a: Int, b: Int): Int = a + b\n\
                fun run(cond: Boolean): Int {\n\
                    val slots = arrayOf(1, 2)\n\
                    if (cond) {\n\
                        val _ = slots[makeIndex(peek(slots), return 0)]\n\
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
            "Unit ({rooted}) should emit CallReturn drop on `peek(slots)` when diverging non-Nothing index never accesses `slots[...]`: {:?}",
            unit.drops()
        );
    }
}

#[test]
fn type_test_retires_only_a_move_only_temporary_after_its_tag_read() {
    for (operand, payload, needs_drop) in [
        ("make()", "String", true),
        ("(make())", "String", true),
        ("make()", "Int", false),
        ("arg", "String", false),
    ] {
        let source = format!(
            "enum class Choice {{ Yes, No(reason: {payload}) }}\n\
             fun make(): Choice = Choice.Yes\n\
             fun test(arg: Choice): Boolean = {operand} is Choice.Yes"
        );
        for rooted in [false, true] {
            let (sources, unit) = borrow_rejection_unit::checked(
                &source,
                "type_test.ko",
                rooted,
                standard_environments(),
            );
            assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
            let drops = unit.drops();
            if !needs_drop {
                assert!(drops.is_empty(), "{operand}: {drops:?}");
                continue;
            }
            let [drop] = drops else {
                panic!("expected exactly one carrier drop: {drops:?}")
            };
            let UnitDropTarget::Temporary(owner) = drop.target() else {
                panic!("type test must not release the caller's binding")
            };
            assert_eq!(drop.point(), UnitDropPoint::AfterExpression(owner));
            assert_eq!(sources.slice(drop.value_origin()).unwrap(), operand);
        }
    }
}

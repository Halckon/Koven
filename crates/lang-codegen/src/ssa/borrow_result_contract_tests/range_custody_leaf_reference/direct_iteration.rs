use crate::{
    native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order},
    ssa::{
        model::{BlockId, EntityId, Operation, PlaceAccess, TerminatorKind},
        range_lowering_tests::unit_with_provider_order,
    },
};

#[test]
fn direct_inline_range_iteration_ends_actual_source_only_on_exhaustion() {
    assert_direct_iteration(None, true);
}

#[test]
fn direct_inline_range_iteration_break_and_exhaustion_retire_move_once() {
    assert_direct_iteration(Some("break"), true);
}

#[test]
fn direct_inline_range_iteration_continue_retires_only_its_element() {
    assert_direct_iteration(Some("continue"), true);
    assert_direct_iteration(Some("continue"), false);
}

#[test]
fn direct_inline_range_iteration_prefix_jumps_skip_observer_and_retire_the_exact_scope() {
    for (jump, guard) in [
        ("continue", "stop"),
        ("return", "stop"),
        ("return", "stop == true"),
    ] {
        for app_first in [true, false] {
            assert_direct_iteration_shape(Some(jump), app_first, false, true, guard);
        }
    }
}

#[test]
fn direct_inline_range_iteration_early_return_ends_ephemeral_range_and_owner() {
    assert_direct_iteration(Some("return"), true);
    assert_direct_iteration(Some("return"), false);
}

#[test]
fn direct_inline_range_iteration_else_return_uses_only_its_actual_terminal_edge() {
    assert_direct_iteration_arm(Some("return"), true, true);
    assert_direct_iteration_arm(Some("return"), false, true);
}

#[test]
fn direct_inline_range_iteration_grouped_guard_preserves_false_return_cleanup() {
    for app_first in [true, false] {
        assert_direct_iteration_shape(Some("return"), app_first, true, false, "((stop))");
    }
}

#[test]
fn direct_inline_range_iteration_else_break_and_continue_have_distinct_cleanup() {
    for jump in ["break", "continue"] {
        assert_direct_iteration_arm(Some(jump), true, true);
        assert_direct_iteration_arm(Some(jump), false, true);
    }
}

#[test]
fn direct_inline_range_iteration_early_int_return_uses_separate_operands_and_cleanup() {
    assert_direct_iteration(Some("return 7"), true);
    assert_direct_iteration(Some("return 7"), false);
}

#[test]
fn direct_inline_range_iteration_else_int_return_preserves_real_false_edge() {
    assert_direct_iteration_arm(Some("return 7"), true, true);
    assert_direct_iteration_arm(Some("return 7"), false, true);
}

#[test]
fn direct_inline_range_iteration_zero_result_is_distinct_from_zero_iterations() {
    assert_direct_iteration(Some("return 0"), true);
    assert_direct_iteration(Some("return 0"), false);
}

#[test]
fn direct_inline_range_iteration_returns_the_actual_entry_scalar() {
    assert_direct_iteration(Some("return code"), true);
    assert_direct_iteration(Some("return code"), false);
}

#[test]
fn direct_inline_range_iteration_copies_element_before_early_retirement() {
    assert_direct_iteration(Some("return item"), true);
    assert_direct_iteration(Some("return item"), false);
}

#[test]
fn direct_inline_range_iteration_copies_element_on_false_edge_before_retirement() {
    assert_direct_iteration_arm(Some("return item"), true, true);
    assert_direct_iteration_arm(Some("return item"), false, true);
}

#[test]
fn direct_inline_range_iteration_returns_the_actual_entry_scalar_on_false_edge() {
    assert_direct_iteration_arm(Some("return code"), true, true);
    assert_direct_iteration_arm(Some("return code"), false, true);
}

#[test]
fn direct_inline_range_iteration_false_entry_scalar_keeps_neighboring_shapes_closed() {
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};
    let provider = include_str!("../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    for (parameter, then_arm, value) in [
        ("code", "", "(code)"),
        ("code", "", "n"),
        ("code", "", "item + 1"),
        ("code", "observe(item)", "item"),
        ("own code", "", "code"),
        ("inout code", "", "code"),
        ("code", "", "code + 1"),
        ("code", "observe(item)", "code"),
    ] {
        let source = format!(
            "{provider}
            fun id(xs: List<Int>): borrow List<Int> from xs = xs
            fun observe(item: Int): Unit {{}}
            fun run(stop: Boolean, {parameter}: Int): Int {{
                val xs = listOf(7, 9)
                val n: Int = 2
                for (item in take(id(xs), n)) {{
                    observe(item); if (stop) {{ {then_arm} }} else {{ return {value} }}
                }}
                return 9
            }}"
        );
        let rejected = UnitSource::analyze_with_type_environment(
            "direct-inline-range-false-entry-neighbor.ko",
            &source,
            |sources, source, types| {
                types.authorize_range_source(sources, source).unwrap();
                types
                    .authorize_range_extension_source(sources, source)
                    .unwrap();
            },
        )
        .err()
        .expect("neighbor has no exact receiver-independent return proof");
        assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
        let [(stage, diagnostic)] = rejected.report.diagnostics.as_slice() else {
            panic!("one ownership diagnostic for {parameter}/{then_arm}/{value}: {rejected:?}");
        };
        assert_eq!(*stage, "ownership");
        assert_eq!(diagnostic.code().to_string(), "L0164");
        let span = diagnostic.primary_span();
        assert_eq!(&source[span.start()..span.end()], "id(xs)");
    }
}

#[test]
fn direct_inline_range_iteration_false_element_still_rejects_move_only_return() {
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};
    let provider = include_str!("../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    let source = format!(
        r#"{provider}
        fun id(xs: List<String>): borrow List<String> from xs = xs
        fun observe(item: String): Unit {{}}
        fun run(stop: Boolean): String {{
            val xs = listOf("first", "last")
            val n: Int = 2
            for (item in take(id(xs), n)) {{
                observe(item); if (stop) {{}} else {{ return item }}
            }}
            return "normal"
        }}"#,
    );
    let rejected = UnitSource::analyze_with_type_environment(
        "direct-inline-range-false-move-only.ko",
        &source,
        |sources, source, types| {
            types.authorize_range_source(sources, source).unwrap();
            types
                .authorize_range_extension_source(sources, source)
                .unwrap();
        },
    )
    .err()
    .expect("returning a borrowed String must not move the element from its List");
    assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
    assert!(
        rejected
            .report
            .diagnostics
            .iter()
            .all(|(stage, _)| *stage == "ownership"),
        "the source must pass typing before ownership denies the return: {rejected:?}"
    );
    assert!(
        rejected.report.diagnostics.iter().any(|(_, diagnostic)| {
            let span = diagnostic.primary_span();
            matches!(
                (
                    diagnostic.code().to_string().as_str(),
                    source.get(span.start()..span.end())
                ),
                ("L0164", Some("id(xs)")) | ("L0133", Some("item"))
            )
        }),
        "expected denied Range transport or borrowed item move: {rejected:?}"
    );
}

#[test]
fn direct_inline_range_iteration_valued_return_rejects_unproved_neighbors() {
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};
    let provider = include_str!("../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    for (body, tail) in [
        ("observe(item); if (stop) { return 3 + 4 }", "return 9"),
        ("observe(item); if (stop) { return -1 }", "return 9"),
        ("observe(item); if (stop) { return n }", "return 9"),
        ("observe(item); if (stop) { return item + 1 }", "return 9"),
        (
            "observe(item); if (stop) { observe(item) } else { return 7 }",
            "return 9",
        ),
        (
            "observe(item); if (stop) {} else { return 3 + 4 }",
            "return 9",
        ),
        (
            "observe(item); if (stop) {} else { if (stop) { return 7 } }",
            "return 9",
        ),
        ("if (stop) { return 7 }; observe(item)", "return 9"),
        ("observe(item); if (stop) { return 7 }", "return 4 + 5"),
        ("observe(item); if (!stop) { return 7 }", "return 9"),
        ("observe(item); if (((!stop))) { return 7 }", "return 9"),
    ] {
        let source = format!(
            "{provider}
            fun id(xs: List<Int>): borrow List<Int> from xs = xs
            fun observe(item: Int): Unit {{}}
            fun run(stop: Boolean): Int {{
                val xs = listOf(7, 9)
                val n: Int = 2
                for (item in take(id(xs), n)) {{ {body} }}
                {tail}
            }}"
        );
        let rejected = UnitSource::analyze_with_type_environment(
            "direct-inline-range-valued-jump.ko",
            &source,
            |sources, source, types| {
                types.authorize_range_source(sources, source).unwrap();
                types
                    .authorize_range_extension_source(sources, source)
                    .unwrap();
            },
        )
        .err()
        .expect("outside exact literal return authority");
        assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
        let [(stage, diagnostic)] = rejected.report.diagnostics.as_slice() else {
            panic!("one ownership diagnostic: {rejected:?}");
        };
        assert_eq!(*stage, "ownership");
        assert_eq!(diagnostic.code().to_string(), "L0164");
        let span = diagnostic.primary_span();
        assert_eq!(&source[span.start()..span.end()], "id(xs)");
    }
}

fn assert_direct_iteration(jump: Option<&str>, app_first: bool) {
    assert_direct_iteration_arm(jump, app_first, false);
}

fn assert_direct_iteration_arm(jump: Option<&str>, app_first: bool, else_arm: bool) {
    assert_direct_iteration_shape(jump, app_first, else_arm, false, "stop");
}

fn assert_direct_iteration_shape(
    jump: Option<&str>,
    app_first: bool,
    else_arm: bool,
    prefix_jump: bool,
    guard: &str,
) {
    let source = "package app
        import koven.algorithms.take
        fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun observe(item: Int): Unit { if (item == 7) { println(\"7\") } else if (item == 9) { println(\"9\") } else { println(\"wrong\") } }
        fun run(count: Int): Unit {
            val xs = listOf(7, 9)
            val n: Int = count
            for (item in take(id(xs), n)) { observe(item) }
        }
        fun main(): Unit { run(0); run(2) }";
    let source = if prefix_jump {
        let jump = jump.expect("one prefix transfer");
        source
            .replace("run(count: Int)", "run(count: Int, stop: Boolean)")
            .replace("{ observe(item) }", &format!("{{ if (stop) {{ {jump} }}; observe(item) }}"))
            .replace("run(0); run(2)", "run(0, true); println(\"zero\"); run(2, false); println(\"full\"); run(2, true); println(\"jump\")")
    } else if let Some(jump) = jump {
        source
            .replace("run(count: Int)", "run(count: Int, stop: Boolean)")
            .replace("{ observe(item) }", &format!("{{ observe(item); if (stop) {{ {jump} }} }}"))
            .replace("run(0); run(2)", "run(0, true); println(\"zero\"); run(2, false); println(\"full\"); run(2, true); println(\"jump\")")
    } else {
        source.to_owned()
    };
    let source = if jump == Some("return") {
        let tail = if prefix_jump {
            "observe(item) }"
        } else {
            "if (stop) { return } }"
        };
        source.replace(tail, &format!("{tail}; println(\"after loop\")"))
    } else {
        source
    };
    let source = if else_arm {
        let jump = jump.expect("one actual false-edge transfer");
        source
            .replace(
                &format!("if (stop) {{ {jump} }}"),
                &format!("if (stop) {{}} else {{ {jump} }}"),
            )
            .replace(
                "run(2, false); println(\"full\"); run(2, true)",
                "run(2, true); println(\"full\"); run(2, false)",
            )
    } else {
        source
    };
    let valued_return = match jump {
        Some("return 7") => Some(7),
        Some("return 0") => Some(0),
        _ => None,
    };
    let source = if let Some(value) = valued_return {
        let jump = if else_arm {
            format!("if (stop) {{}} else {{ return {value} }} }}")
        } else {
            format!("if (stop) {{ return {value} }} }}")
        };
        source
            .replace(
                "run(count: Int, stop: Boolean): Unit",
                "run(count: Int, stop: Boolean): Int",
            )
            .replace(&jump, &format!("{jump}; return 9"))
            .replace(
                r#"else { println("wrong") }"#,
                r#"else if (item == 0) { println("0") } else { println("wrong") }"#,
            )
            .replace("run(0, true);", "observe(run(0, true));")
            .replace("run(2, false);", "observe(run(2, false));")
            .replace("run(2, true);", "observe(run(2, true));")
    } else {
        source
    };
    let element_return = jump == Some("return item");
    let source = if element_return {
        let actual_arm = if else_arm {
            "if (stop) {} else { return item } }"
        } else {
            "if (stop) { return item } }"
        };
        source
            .replace(
                "run(count: Int, stop: Boolean): Unit",
                "run(count: Int, stop: Boolean): Int",
            )
            .replace(actual_arm, &format!("{actual_arm}; return 9"))
            .replace("listOf(7, 9)", "listOf(17, 9)")
            .replace(
                r#"else { println("wrong") }"#,
                r#"else if (item == 17) { println("17") } else { println("wrong") }"#,
            )
            .replace("run(0, true);", "observe(run(0, true));")
            .replace("run(2, false);", "observe(run(2, false));")
            .replace("run(2, true);", "observe(run(2, true));")
    } else {
        source
    };
    let dynamic_return = jump == Some("return code");
    let source = if dynamic_return {
        let (arm, full, early) = if else_arm {
            ("if (stop) {} else { return code } }", "true", "false")
        } else {
            ("if (stop) { return code } }", "false", "true")
        };
        source.replace("run(count: Int, stop: Boolean): Unit", "run(count: Int, stop: Boolean, code: Int): Int")
            .replace(arm, &format!("{arm}; return 9"))
            .replace(r#"else { println("wrong") }"#, r#"else if (item == 17) { println("17") } else if (item == 23) { println("23") } else { println("wrong") }"#)
            .replace("run(0, true);", "observe(run(0, true, 17));")
            .replace(&format!("run(2, {full});"), &format!("observe(run(2, {full}, 23));"))
            .replace(&format!("run(2, {early});"), &format!("observe(run(2, {early}, 17)); observe(run(2, {early}, 23));"))
    } else {
        source
    };
    let source = source.replace("if (stop)", &format!("if ({guard})"));
    let (program, entry) = unit_with_provider_order(&source, "", app_first);
    let module = program.module(entry.module()).unwrap();
    let body = module
        .functions
        .iter()
        .find(|function| function.name.contains("run"))
        .unwrap();
    let [owner] = body
        .instructions
        .iter()
        .find_map(|inst| {
            matches!(inst.operation, Operation::ContainerConstruct { .. })
                .then_some(inst.results.as_slice())
        })
        .unwrap()
    else {
        panic!("one backing List");
    };
    let (list_source, list_result) = body
        .instructions
        .iter()
        .find_map(|inst| {
            if let (Operation::BorrowCall { source, .. }, [EntityId::Loan(result)]) =
                (&inst.operation, inst.results.as_slice())
            {
                Some((*source, *result))
            } else {
                None
            }
        })
        .unwrap();
    let (call, range, protection, count) = body
        .instructions
        .iter()
        .find_map(|inst| {
            if let (
                Operation::RangeCall {
                    callee,
                    source,
                    arguments,
                },
                [EntityId::Value(range), EntityId::Loan(protection)],
            ) = (&inst.operation, inst.results.as_slice())
            {
                assert!(module.function(*callee).unwrap().name.contains("take"));
                assert_eq!(*source, list_result);
                let [EntityId::Loan(actual_source), EntityId::Loan(count)] = arguments.as_slice()
                else {
                    panic!("std take borrows both operands");
                };
                assert_eq!(*actual_source, list_result);
                Some((inst.id, *range, *protection, *count))
            } else {
                None
            }
        })
        .unwrap();
    let count_place = body
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::BorrowBegin { place, .. }, [EntityId::Loan(loan)]) if *loan == count => {
                Some(*place)
            }
            _ => None,
        })
        .unwrap();
    let count_value = body
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::RootPlace { owner }, [EntityId::Place(place)]) if *place == count_place => {
                Some(*owner)
            }
            _ => None,
        })
        .unwrap();
    assert!(body.blocks[0].parameters.iter().any(|parameter| {
        body.instructions.iter().any(|inst| {
            matches!(inst.operation, Operation::Read { source: PlaceAccess::Loan(loan) } if *parameter == EntityId::Loan(loan))
            && inst.results.as_slice() == [EntityId::Value(count_value)]
        })
    }), "the scalar comes from the actual invocation argument");
    let after_call = ops(body, &body.blocks[0]);
    let call_pos = body.blocks[0]
        .instructions
        .iter()
        .position(|id| *id == call)
        .unwrap();
    assert_eq!(
        *after_call[call_pos + 1],
        Operation::BorrowEnd { loan: count }
    );
    let same_root = |loan, owner| {
        body.instructions.iter().any(|inst| {
            let Operation::BorrowBegin { place, .. } = inst.operation else { return false; };
            inst.results.as_slice() == [EntityId::Loan(loan)]
                && body.instructions.iter().any(|root| {
                    root.results.as_slice() == [EntityId::Place(place)]
                        && matches!(root.operation, Operation::RootPlace { owner: value } if EntityId::Value(value) == owner)
                })
        })
    };
    assert!(same_root(list_source, *owner));
    let (element_place, provider_loan) = body
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::RangeElementPlace { view, .. }, [EntityId::Place(place)]) => {
                Some((*place, *view))
            }
            _ => None,
        })
        .unwrap();
    let provider_entry = body
        .instructions
        .iter()
        .find_map(|inst| match inst.operation {
            Operation::RangeLength {
                view: EntityId::Loan(loan),
            } if same_root(loan, EntityId::Value(range)) => Some(loan),
            _ => None,
        })
        .expect("the provider metadata borrows the actual RangeCall result");
    let borne_by = |active, initial| transported_from(body, active, initial);
    let loan_from = |active, initial| borne_by(EntityId::Loan(active), EntityId::Loan(initial));
    assert!(
        loan_from(provider_loan, provider_entry),
        "the body uses the caller's real metadata loan through the loop"
    );
    let element = body
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::BorrowBegin { place, .. }, [EntityId::Loan(loan)])
                if *place == element_place =>
            {
                Some(*loan)
            }
            _ => None,
        })
        .unwrap();
    let (header, when_true, when_false) = body
        .blocks
        .iter()
        .find_map(|block| {
            let TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &block.terminator.as_ref()?.kind
            else {
                return None;
            };
            Some((block.id, when_true.target, when_false.target))
        })
        .unwrap();
    let entered = ops(body, &body.blocks[when_true.index()]);
    let ends_element =
        |op: &Operation| matches!(*op, Operation::BorrowEnd { loan } if loan_from(loan, element));
    let exhausted = ops(body, &body.blocks[when_false.index()]);
    let EntityId::Value(owner) = *owner else {
        panic!("backing owner is a Value");
    };
    let retirement = |op: &Operation| match *op {
        Operation::BorrowEnd { loan } if loan_from(loan, provider_entry) => Some(0),
        Operation::RangeEnd { view, source }
            if borne_by(EntityId::Value(view), EntityId::Value(range))
                && loan_from(source, protection) =>
        {
            Some(1)
        }
        Operation::BorrowEnd { loan } if loan_from(loan, list_result) => Some(2),
        Operation::BorrowEnd { loan } if loan_from(loan, list_source) => Some(3),
        Operation::Drop { owner: actual }
            if borne_by(EntityId::Value(actual), EntityId::Value(owner)) =>
        {
            Some(4)
        }
        _ => None,
    };
    assert!(entered.iter().all(|op| retirement(op).is_none()));
    let positions = exhausted
        .iter()
        .filter_map(|op| retirement(op))
        .collect::<Vec<_>>();
    assert_eq!(positions, [0, 1, 2, 3, 4], "{exhausted:?}");
    if let Some(jump) = jump {
        let term = |block: crate::ssa::model::BlockId| {
            &body.blocks[block.index()].terminator.as_ref().unwrap().kind
        };
        let TerminatorKind::Conditional {
            condition,
            when_true: leave,
            when_false: next,
        } = term(when_true)
        else {
            panic!("the entered loop tests the real stop argument");
        };
        let [_, stop, ..] = body.blocks[0].parameters.as_slice() else {
            panic!("count and stop are distinct products");
        };
        let read = |value| {
            body.instructions.iter().any(|inst| {
                inst.results.as_slice() == [EntityId::Value(value)]
                    && matches!(inst.operation, Operation::Read { source: PlaceAccess::Loan(flag) }
                    if borne_by(EntityId::Loan(flag), *stop))
            })
        };
        super::assert_iteration_guard(body, *condition, guard == "stop == true", read);
        let linear = |from| {
            let mut blocks = Vec::new();
            let mut current = from;
            while !blocks.contains(&current) {
                blocks.push(current);
                let TerminatorKind::Branch(edge) = term(current) else {
                    break;
                };
                current = edge.target;
            }
            blocks
        };
        let path_ops = |blocks: &[BlockId]| {
            blocks
                .iter()
                .flat_map(|id| ops(body, &body.blocks[id.index()]))
                .collect::<Vec<_>>()
        };
        let (leave, next) = if else_arm {
            (next, leave)
        } else {
            (leave, next)
        };
        let leaving_path = linear(leave.target);
        let continued_path = linear(next.target);
        assert_eq!(
            continued_path.last(),
            Some(&header),
            "the non-stopping edge returns to HasNext"
        );
        let continued = path_ops(&continued_path[..continued_path.len() - 1]);
        if jump == "break" {
            let exhausted_path = linear(when_false);
            let join = *leaving_path
                .iter()
                .find(|block| exhausted_path.contains(block))
                .expect("both exit edges join");
            let leaving = path_ops(
                &leaving_path[..leaving_path
                    .iter()
                    .position(|&block| block == join)
                    .unwrap()],
            );
            assert_eq!(
                leaving
                    .iter()
                    .filter_map(|op| retirement(op))
                    .collect::<Vec<_>>(),
                [0, 1, 2, 3, 4]
            );
            let elem_end = leaving
                .iter()
                .position(|op| ends_element(op))
                .expect("break retires its real element");
            assert!(
                elem_end
                    < leaving
                        .iter()
                        .position(|op| retirement(op) == Some(0))
                        .unwrap()
            );
            assert!(
                path_ops(&linear(join))
                    .iter()
                    .all(|op| retirement(op).is_none())
            );
        } else if jump == "return" || valued_return.is_some() || dynamic_return || element_return {
            let terminal = *leaving_path.last().expect("actual early path");
            assert!(matches!(term(terminal), TerminatorKind::Return { .. }));
            assert!(
                !linear(when_false).contains(&terminal),
                "the raw return bypasses the normal tail"
            );
            if let Some(value) = valued_return {
                let normal = *linear(when_false).last().unwrap();
                let assert_value = |block, expected| {
                    let TerminatorKind::Return { values } = term(block) else {
                        panic!("actual integer return")
                    };
                    let [value] = values.as_slice() else {
                        panic!("one scalar return operand")
                    };
                    assert!(body.instructions.iter().any(|op| op.results
                        == [EntityId::Value(*value)]
                        && op.operation
                            == Operation::Constant(crate::ssa::model::ScalarConstant::Integer(
                                expected
                            ))));
                };
                assert_value(terminal, value);
                assert_value(normal, 9);
            }
            if dynamic_return {
                let [_, _, code] = body.blocks[0].parameters.as_slice() else {
                    panic!("one distinct code argument")
                };
                let TerminatorKind::Return { values } = term(terminal) else {
                    panic!("actual early return")
                };
                let [value] = values.as_slice() else {
                    panic!("one returned entry scalar")
                };
                assert!(body.instructions.iter().any(|inst| {
                    inst.results.as_slice() == [EntityId::Value(*value)]
                        && matches!(inst.operation, Operation::Read { source: PlaceAccess::Loan(loan) }
                            if borne_by(EntityId::Loan(loan), *code))
                }), "actual returned scalar is read from the original code parameter");
                let normal = *linear(when_false).last().unwrap();
                let TerminatorKind::Return { values } = term(normal) else {
                    panic!("actual normal return")
                };
                let [value] = values.as_slice() else {
                    panic!("one returned normal scalar")
                };
                assert!(
                    body.instructions
                        .iter()
                        .any(|op| op.results == [EntityId::Value(*value)]
                            && op.operation
                                == Operation::Constant(
                                    crate::ssa::model::ScalarConstant::Integer(9)
                                ))
                );
            }
            let leaving = path_ops(&leaving_path);
            if element_return {
                let TerminatorKind::Return { values } = term(terminal) else {
                    panic!("actual early Return");
                };
                let [value] = values.as_slice() else {
                    panic!("one copied element");
                };
                let early_instructions = leaving_path
                    .iter()
                    .flat_map(|block| {
                        body.blocks[block.index()]
                            .instructions
                            .iter()
                            .map(|id| body.instruction(*id).unwrap())
                    })
                    .collect::<Vec<_>>();
                let read = early_instructions
                    .iter()
                    .position(|inst| {
                        inst.results.as_slice() == [EntityId::Value(*value)]
                            && matches!(inst.operation,
                            Operation::Read { source: PlaceAccess::Loan(loan) }
                            if loan_from(loan, element))
                    })
                    .expect("early result is an actual read from this iteration element loan");
                let end = leaving.iter().position(|op| ends_element(op)).unwrap();
                assert!(read < end, "the returned copy must precede the element End");
                let normal = *linear(when_false).last().unwrap();
                let TerminatorKind::Return { values } = term(normal) else {
                    panic!("actual normal Return");
                };
                let [normal_value] = values.as_slice() else {
                    panic!("normal result is a single value");
                };
                assert!(body.instructions.iter().any(|inst| inst.results.as_slice()
                    == [EntityId::Value(*normal_value)]
                    && inst.operation
                        == Operation::Constant(crate::ssa::model::ScalarConstant::Integer(9))));
            }
            assert_eq!(leaving.iter().filter(|op| ends_element(op)).count(), 1);
            let ends = leaving
                .iter()
                .filter_map(|op| {
                    if ends_element(op) {
                        Some(5)
                    } else {
                        retirement(op)
                    }
                })
                .collect::<Vec<_>>();
            assert_eq!(ends, [5, 0, 1, 2, 3, 4], "{leaving:?}");
        } else {
            assert_eq!(
                leaving_path.last(),
                Some(&header),
                "a taken continue is a backedge"
            );
            let leaving = path_ops(&leaving_path[..leaving_path.len() - 1]);
            assert_eq!(leaving.iter().filter(|op| ends_element(op)).count(), 1);
            assert!(
                leaving.iter().all(|op| retirement(op).is_none()),
                "the picked continue must not end its Range, provider or backing List"
            );
        }
        if prefix_jump {
            let observes = |op: &Operation| {
                matches!(op, Operation::DirectCall { callee, .. }
                if module.function(*callee).is_some_and(|f| f.name.contains("observe")))
            };
            assert!(
                !entered
                    .iter()
                    .chain(&path_ops(&leaving_path))
                    .any(|op| observes(op))
            );
            let end = continued.iter().position(|op| ends_element(op)).unwrap();
            assert_eq!(continued.iter().filter(|op| observes(op)).count(), 1);
            assert!(continued[..end].iter().any(|op| observes(op)));
        }
        assert!(continued.iter().all(|op| retirement(op).is_none()));
        assert_eq!(continued.iter().filter(|op| ends_element(op)).count(), 1);
        assert_eq!(
            body.instructions
                .iter()
                .filter(|inst| retirement(&inst.operation) == Some(4))
                .count(),
            if matches!(jump, "break" | "return")
                || valued_return.is_some()
                || dynamic_return
                || element_return
            {
                2
            } else {
                1
            }
        );
    } else {
        assert!(entered.iter().any(|op| ends_element(op)));
    }
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    if !app_first {
        return;
    }
    if let Some(jump) = jump {
        let releases: &[usize] = if dynamic_return {
            &[0, 1, 2, 3]
        } else {
            &[0, 1, 2]
        };
        let output = run_counted_allocations_in_order(&llvm, releases);
        let expected: &[u8] = if prefix_jump && jump == "return" {
            b"after loop\nzero\n7\n9\nafter loop\nfull\njump\n"
        } else if prefix_jump {
            b"zero\n7\n9\nfull\njump\n"
        } else if jump == "break" {
            b"zero\n7\n9\nfull\n7\njump\n"
        } else if dynamic_return {
            b"9\nzero\n7\n9\n9\nfull\n7\n17\n7\n23\njump\n"
        } else if element_return {
            b"9\nzero\n17\n9\n9\nfull\n17\n17\njump\n"
        } else if jump == "return 0" {
            b"9\nzero\n7\n9\n9\nfull\n7\n0\njump\n"
        } else if jump == "return 7" {
            b"9\nzero\n7\n9\n9\nfull\n7\n7\njump\n"
        } else if jump == "return" {
            b"after loop\nzero\n7\n9\nafter loop\nfull\n7\njump\n"
        } else {
            b"zero\n7\n9\nfull\n7\n9\njump\n"
        };
        assert_success(&output, expected);
    } else {
        let output = run_counted_allocations_in_order(&llvm, &[0, 1]);
        assert_success(&output, b"7\n9\n");
    }
}

fn ops<'a>(
    body: &'a crate::ssa::model::Function,
    block: &crate::ssa::model::Block,
) -> Vec<&'a Operation> {
    block
        .instructions
        .iter()
        .map(|id| &body.instruction(*id).unwrap().operation)
        .collect()
}

// Loop parameters are fresh SSA entities, including on the false edge.
// Every incoming path must trace to the same acquired provider/root, not just
// the first predecessor; a pure cycle without the acquisition does not prove it.
pub(super) fn transported_from(
    body: &crate::ssa::model::Function,
    active: EntityId,
    initial: EntityId,
) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    let mut pending = vec![active];
    let mut found = false;
    while let Some(node) = pending.pop() {
        if node == initial {
            found = true;
            continue;
        }
        if !seen.insert(node) {
            continue;
        }
        let Some((target, index)) = body.blocks.iter().find_map(|block| {
            block
                .parameters
                .iter()
                .position(|&arg| arg == node)
                .map(|i| (block.id, i))
        }) else {
            return false;
        };
        let mut predecessors = 0;
        for block in &body.blocks {
            let edges: Vec<_> = match block.terminator.as_ref().map(|term| &term.kind) {
                Some(TerminatorKind::Branch(edge)) => vec![edge],
                Some(TerminatorKind::Conditional {
                    when_true,
                    when_false,
                    ..
                }) => vec![when_true, when_false],
                _ => Vec::new(),
            };
            for edge in edges.into_iter().filter(|edge| edge.target == target) {
                let Some(&input) = edge.arguments.get(index) else {
                    return false;
                };
                pending.push(input);
                predecessors += 1;
            }
        }
        if predecessors == 0 {
            return false;
        }
    }
    found
}

#[test]
fn direct_inline_range_iteration_rejects_unproved_control_transfers() {
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};
    let provider = include_str!("../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    for jump in [
        "break",
        "continue",
        "return",
        "observe(item); if (!stop) { continue }",
        "if (stop) { break }; observe(item)",
        "if (!stop) { continue }; observe(item)",
        "if (effectGuard(stop)) { return }; observe(item)",
        "if (stop) { continue } else {}; observe(item)",
        "observe(item); if (!stop) { return }",
        "observe(item); if (!stop) {} else { return }",
        "observe(item); if (stop) { observe(item) } else { return }",
        "observe(item); if (stop) { observe(item) } else { break }",
        "observe(item); if (!stop) {} else { continue }",
        "observe(item); if (stop) {} else { observe(item); continue }",
        "if (stop) { return } else {}; observe(item)",
        "observe(item); if (stop) { observe(item); return }",
        "observe(item); if (!stop) { break }",
    ] {
        let source = format!(
            "{provider}
            fun id(xs: List<Int>): borrow List<Int> from xs = xs
            fun observe(item: Int): Unit {{}}
            fun effectGuard(flag: Boolean): Boolean {{ println(\"guard\"); return flag }}
            fun run(stop: Boolean): Unit {{
                val xs = listOf(7, 9)
                val n: Int = 2
                for (item in take(id(xs), n)) {{ {jump} }}
            }}"
        );
        let rejected = UnitSource::analyze_with_type_environment(
            "direct-inline-range-jump.ko",
            &source,
            |sources, source, types| {
                types.authorize_range_source(sources, source).unwrap();
                types
                    .authorize_range_extension_source(sources, source)
                    .unwrap();
            },
        )
        .err()
        .expect("the direct inline iteration proof does not authorize jumps");
        assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
        let [(stage, diagnostic)] = rejected.report.diagnostics.as_slice() else {
            panic!("one ownership diagnostic for {jump}: {rejected:?}");
        };
        assert_eq!(*stage, "ownership");
        assert_eq!(diagnostic.code().to_string(), "L0164");
        let span = diagnostic.primary_span();
        assert_eq!(&source[span.start()..span.end()], "id(xs)");
    }
}

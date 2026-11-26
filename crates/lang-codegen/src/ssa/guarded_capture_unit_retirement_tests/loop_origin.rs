//! Observable equivalents for the old callable-origin fixed-point suite.
use super::{Operation, SymbolKind, UnitSource};
use crate::native_tests::boxed_enum_tests::{
    assert_success, lower_to_llvm, run_counted_allocations,
};

fn exact_original(source: &str, forbidden_closure: Option<&str>) {
    let unit = UnitSource::analyze("loop-origin.ko", source).unwrap();
    unit.assert_frontend_clean();
    let (program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    if let Some(forbidden) = forbidden_closure {
        let run = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        assert!(
            !run.instructions.iter().any(|inst| {
                matches!(
                    inst.operation,
                    Operation::FunctionAddress { .. } | Operation::ClosureConstruct { .. }
                ) && unit
                    .sources()
                    .slice(inst.origin.span())
                    .unwrap()
                    .contains(forbidden)
            }),
            "unreachable lambda must not enter the callable flow"
        );
    }
}

fn observe(source: &str, calls: &str, allocations: usize, expected: &[u8]) {
    let text = format!("{source}\nfun entry(): Unit {{ {calls} }}");
    let ir = lower_to_llvm("loop-origin.ko", &text);
    assert_success(&run_counted_allocations(&ir, allocations), expected);
}

#[test]
fn prior_callables_propagate_across_multiple_backedges() {
    let source = r#"fun run(flags: List<Boolean>) {
            var f: () -> Unit = {}
            var g: () -> Unit = {}
            var h: () -> Unit = {}
            for (_ in flags) {
                block { h = g }
                block { g = f }
                block { f = ({ val marker = 7 }) }
            }
            val first = h()
            val second = g()
            val third = f()
        }"#;
    exact_original(source, None);
    let visible = source
        .replace(
            "var f: () -> Unit = {}",
            "var f: () -> Unit = { println(\"F\") }",
        )
        .replace(
            "var g: () -> Unit = {}",
            "var g: () -> Unit = { println(\"G\") }",
        )
        .replace(
            "var h: () -> Unit = {}",
            "var h: () -> Unit = { println(\"H\") }",
        )
        .replace("val marker = 7", "println(\"N\")");
    observe(
        &visible,
        "run(listOf<Boolean>()); run(listOf(true)); run(listOf(true, false)); run(listOf(true, false, true))",
        3,
        b"H\nG\nF\nG\nF\nN\nF\nN\nN\nN\nN\nN\n",
    );
}

#[test]
fn callable_flow_distinguishes_jumps_and_discards_the_dead_tail() {
    for (transfer, result) in [
        ("continue", "initial\nround\nround\nselected\n"),
        ("break", "initial\nround\nselected\n"),
        ("return", "initial\nround\n"),
        ("error(\"stop\")", "initial\n"),
    ] {
        let source = format!(
            r#"fun run(flags: List<Boolean>) {{
                var f: () -> Unit = {{}}
                for (_ in flags) {{
                    block {{ f = ({{ val selected = 1 }}) }}
                    {transfer}
                    block {{ f = ({{ val unreachable = 2 }}) }}
                }}
                val used = f()
            }}"#
        );
        exact_original(&source, Some("val unreachable"));
        let visible = source
            .replace(
                "var f: () -> Unit = {}",
                "var f: () -> Unit = { println(\"initial\") }",
            )
            .replace(
                "block { f = ({ val selected = 1 }) }",
                "println(\"round\"); block { f = ({ println(\"selected\") }) }",
            )
            .replace("val unreachable = 2", "println(\"dead\")");
        if transfer.starts_with("error") {
            observe(&visible, "run(listOf<Boolean>())", 0, result.as_bytes());
            let program = format!(
                "{visible}\nfun entry(): Unit {{ run(listOf(true)); println(\"unexpected\") }}"
            );
            let ir = lower_to_llvm("loop-origin.ko", &program);
            let stopped = run_counted_allocations(&ir, 1);
            use std::os::unix::process::ExitStatusExt;
            assert_eq!(stopped.status.signal(), Some(6), "{stopped:?}");
            assert_eq!(stopped.stdout, b"round\n");
            assert!(stopped.stderr.starts_with(b"abort: stop\n"), "{stopped:?}");
        } else {
            observe(
                &visible,
                "run(listOf<Boolean>()); run(listOf(true, false))",
                1,
                result.as_bytes(),
            );
        }
    }
}

#[test]
fn outer_backedge_value_reaches_inner_and_subsequent_loops() {
    let source = r#"fun run(outer: List<Boolean>, inner: List<Boolean>, after: List<Boolean>) {
            var f: () -> Unit = {}
            for (_ in outer) {
                for (_ in inner) {
                    val g = f
                    block { f = g }
                }
                block { f = ({ val later = 1 }) }
            }
            for (_ in after) { val used = f() }
            val used = f()
        }"#;
    exact_original(source, None);
    // Observe the value seen on entry to the inner loop as well as subsequent calls.
    let visible = source
        .replace(
            "var f: () -> Unit = {}",
            "var f: () -> Unit = { println(\"initial\") }",
        )
        .replace("val g = f", "val g = f\nval observed = g()")
        .replace("val later = 1", "println(\"later\")");
    observe(
        &visible,
        "run(listOf<Boolean>(), listOf(true), listOf(true)); run(listOf(true, false), listOf(true), listOf(true))",
        5,
        b"initial\ninitial\ninitial\nlater\nlater\nlater\n",
    );
}

#[test]
fn inner_break_does_not_export_alias_or_terminate_outer_body() {
    let source = r#"fun run(flags: List<Boolean>) {
            var f: () -> Unit = {}
            for (_ in flags) {
                val alias = f
                block { f = alias }
                loop { break }
                block { f = ({ val reached = 1 }) }
            }
            val used = f()
        }"#;
    exact_original(source, None);
    let visible = source
        .replace(
            "var f: () -> Unit = {}",
            "var f: () -> Unit = { println(\"initial\") }",
        )
        .replace(
            "block { f = alias }",
            "block { f = alias }\nval observed = f()",
        )
        .replace("val reached = 1", "println(\"reached\")");
    observe(
        &visible,
        "run(listOf<Boolean>()); run(listOf(true, false))",
        1,
        b"initial\ninitial\nreached\nreached\n",
    );
}

#[test]
fn jump_inside_callable_does_not_exit_the_creating_loop() {
    let source = r#"fun run(flags: List<Boolean>) {
            var f: () -> Unit = {}
            for (_ in flags) {
                val action: () -> Unit = { for (_ in flags) { break } }
                val invoked = action()
                block { f = ({ val continued = 1 }) }
            }
            val used = f()
        }"#;
    exact_original(source, None);
    let visible = source
        .replace(
            "var f: () -> Unit = {}",
            "var f: () -> Unit = { println(\"initial\") }",
        )
        .replace(
            "for (_ in flags) { break }",
            "for (_ in flags) { println(\"inner\"); break }",
        )
        .replace("val continued = 1", "println(\"continued\")");
    observe(
        &visible,
        "run(listOf<Boolean>()); run(listOf(true, false))",
        1,
        b"initial\ninner\ninner\ncontinued\n",
    );
}

#[test]
fn unused_bottom_nullable_literal_has_no_runtime_slot() {
    for literal in ["null", "(null)"] {
        let source = format!(
            "fun run(flags: List<Boolean>) {{
                var f: () -> Unit = {{}}
                val none: Nothing? = {literal}
                for (_ in flags) {{ block {{ f = ({{ val marker = 7 }}) }} }}
                val used = f()
            }}"
        );
        exact_original(&source, None);
        let visible = source
            .replace(
                "var f: () -> Unit = {}",
                "var f: () -> Unit = { println(\"initial\") }",
            )
            .replace("val marker = 7", "println(\"updated\")");
        observe(
            &visible,
            "run(listOf<Boolean>()); run(listOf(true))",
            1,
            b"initial\nupdated\n",
        );
    }
}

#[test]
fn bottom_nullable_elvis_returns_before_replacing_loop_callable() {
    let source = "fun run(flags: List<Boolean>, maybe: Int?) {
        var f: () -> Unit = {}
        val none: Nothing? = null
        for (_ in flags) {
            val observed = none ?: return
            block { f = ({ val selected = 1 }) }
        }
        val used = f()
    }";
    exact_original(source, Some("selected"));
    let visible = source
        .replace(
            "var f: () -> Unit = {}",
            "var f: () -> Unit = { println(\"initial\") }",
        )
        .replace(
            "val observed = none ?: return",
            "println(\"before\")\nval observed = none ?: return",
        )
        .replace("val selected = 1", "println(\"selected\")");
    observe(
        &visible,
        "run(listOf<Boolean>(), null); run(listOf(true, false), 7)",
        1,
        b"initial\nbefore\n",
    );
}

#[test]
fn bottom_nullable_elvis_delivers_the_selected_loop_callable() {
    let source = "fun run(flags: List<Boolean>) {
        var f: () -> Unit = {}
        val none: Nothing? = null
        for (_ in flags) { block { f = (none ?: ({ val selected = 1 })) }\nbreak }
        val used = f()
    }";
    exact_original(source, None);
    let visible = source
        .replace(
            "var f: () -> Unit = {}",
            "var f: () -> Unit = { println(\"initial\") }",
        )
        .replace("val selected = 1", "println(\"selected\")");
    observe(
        &visible,
        "run(listOf<Boolean>()); run(listOf(true, false))",
        1,
        b"initial\nselected\n",
    );
}

#[test]
fn nullable_parameter_elvis_continues_only_on_its_non_null_edge() {
    let source = "fun run(flags: List<Boolean>, maybe: Int?) {
        var f: () -> Unit = {}
        val none: Nothing? = null
        for (_ in flags) {
            val observed = maybe ?: return
            block { f = ({ val selected = 1 }) }
        }
        val used = f()
    }";
    exact_original(source, None);
    let visible = source
        .replace("var f: () -> Unit = {}", "var f: () -> Unit = { println(\"initial\") }")
        .replace("val observed = maybe ?: return",
            "println(\"before\")\nval observed = maybe ?: return\nif (observed != 7) { error(\"wrong payload\") }\nprintln(\"present\")")
        .replace("val selected = 1", "println(\"selected\")");
    observe(
        &visible,
        "run(listOf<Boolean>(), null); run(listOf(true, false), null); run(listOf(true), 7); run(listOf(true, false), 7)",
        3,
        b"initial\nbefore\nbefore\npresent\nselected\nbefore\npresent\nbefore\npresent\nselected\n",
    );
}

#[test]
fn while_condition_replacement_reaches_the_following_loop() {
    let source = "fun run(flags: List<Boolean>, flag: Boolean) {
        var f: () -> Unit = {}
        while (if (flag) { block { f = ({ val selected = 1 }) }\nfalse } else false) { return }
        for (_ in flags) { val invoked = f() }
        val used = f()
    }";
    exact_original(source, None);
    let visible = source
        .replace(
            "var f: () -> Unit = {}",
            "var f: () -> Unit = { println(\"initial\") }",
        )
        .replace("val selected = 1", "println(\"selected\")");
    observe(
        &visible,
        "run(listOf<Boolean>(), false); run(listOf<Boolean>(), true); run(listOf(true), false); run(listOf(true, false), true)",
        2,
        b"initial\nselected\ninitial\ninitial\nselected\nselected\nselected\n",
    );
    // When the condition instead selects true, the same assignment happens
    // once but no callable invocation reaches the following iteration.
    let returning = visible.replace("false } else false", "true } else false");
    observe(
        &returning,
        "run(listOf(true), true); run(listOf(true), false)",
        2,
        b"initial\ninitial\n",
    );
}

#[test]
fn concrete_capture_is_retained_across_sequential_provider_exhaustion() {
    const SOURCE: &str = "fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, flags: List<Boolean>) {
    val f: () -> Unit = { read(xs) }
    for (_ in flags) { val invoked = f() }
    val used = f()
}";
    let mut accepted = true;
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("invariant-capture.ko", SOURCE)
        } else {
            UnitSource::analyze("invariant-capture.ko", SOURCE)
        }
        .unwrap();
        unit.assert_frontend_clean();
        let (program, entry) = match unit.lower_entry(unit.declaration("run", SymbolKind::Function))
        {
            Ok(result) => result,
            Err(error) => {
                accepted = false;
                eprintln!(
                    "rooted={rooted}: {error:?}, source={:?}",
                    error.span.and_then(|span| unit.sources().slice(span).ok())
                );
                continue;
            }
        };
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let function = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let mut formed = function
            .instructions
            .iter()
            .filter(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }));
        let formation = formed.next().expect("one original physical closure");
        assert!(formed.next().is_none(), "loop must not reform the closure");
        let invokes: Vec<_> = function
            .instructions
            .iter()
            .filter(|inst| matches!(inst.operation, Operation::CallableInvoke { .. }))
            .collect();
        assert_eq!(invokes.len(), 2);
        assert_ne!(invokes[0].block, invokes[1].block);
        assert!(formation.id.index() < invokes[0].id.index());
        use crate::ssa::model::{EntityId, TerminatorKind};
        use std::collections::BTreeSet;
        let forwards = |start: EntityId| {
            let mut reached = BTreeSet::from([start]);
            loop {
                let count = reached.len();
                for block in &function.blocks {
                    let term = &block.terminator.as_ref().unwrap().kind;
                    let edges = match term {
                        TerminatorKind::Branch(edge) => [Some(edge), None],
                        TerminatorKind::Conditional {
                            when_true,
                            when_false,
                            ..
                        } => [Some(when_true), Some(when_false)],
                        _ => [None, None],
                    };
                    for edge in edges.into_iter().flatten() {
                        let target = function.block(edge.target).unwrap();
                        for (&incoming, &parameter) in edge.arguments.iter().zip(&target.parameters)
                        {
                            if reached.contains(&incoming) {
                                reached.insert(parameter);
                            }
                        }
                    }
                }
                if reached.len() == count {
                    return reached;
                }
            }
        };
        let [initial_env @ EntityId::Value(_)] = formation.results.as_slice() else {
            panic!("the sole construction yields a physical owner");
        };
        let environment = forwards(*initial_env);
        assert!(
            invokes.iter().all(|inst| matches!(
                inst.operation, Operation::CallableInvoke { callable, .. }
                    if environment.contains(&EntityId::Value(callable))
            )),
            "both calls must use the original environment through actual SSA edges"
        );
        let provider = function
            .instructions
            .iter()
            .find_map(|inst| match inst.operation {
                Operation::ContainerLength {
                    owner: owner @ EntityId::Loan(_),
                } => Some(owner),
                _ => None,
            })
            .expect("the provider reads the borrowed flags container");
        let provider = forwards(provider);
        let ends: Vec<_> = function.instructions.iter().filter(|inst| {
            matches!(inst.operation, Operation::BorrowEnd { loan } if provider.contains(&EntityId::Loan(loan)))
        }).collect();
        let [end] = ends.as_slice() else {
            panic!("one termination of the provider loan");
        };
        let [iteration, post] = invokes.as_slice() else {
            unreachable!()
        };
        assert!(iteration.id.index() < end.id.index() && end.id.index() < post.id.index());
        let final_drops: Vec<_> = function.instructions.iter().filter(|inst| {
            matches!(inst.operation, Operation::Drop { owner } if environment.contains(&EntityId::Value(owner)))
        }).collect();
        let [drop] = final_drops.as_slice() else {
            panic!("one physical environment release");
        };
        assert_eq!(drop.block, post.block);
        assert!(post.id.index() < drop.id.index());
        let initial = function.block(function.entry_block().unwrap()).unwrap();
        let backing = forwards(initial.parameters[0]);
        let backing_drops: Vec<_> = function.instructions.iter().filter(|inst| {
            matches!(inst.operation, Operation::Drop { owner } if backing.contains(&EntityId::Value(owner)))
        }).collect();
        let [backing_drop] = backing_drops.as_slice() else {
            panic!("one release of the original List backing");
        };
        assert_eq!(backing_drop.block, post.block);
        assert!(drop.id.index() < backing_drop.id.index());
    }
    assert!(
        accepted,
        "ordinary SSA must lower the concrete invariant without an ABI extension"
    );

    let visible = SOURCE.replace("fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"seven\") } else { if (xs[0] == 9) { println(\"nine\") } else { println(\"eleven\") } } }");
    let executable = format!(
        "{visible}\nfun entry(): Unit {{ run(listOf(7), listOf<Boolean>()); run(listOf(9), listOf(true)); run(listOf(11), listOf(false, true, false)) }}"
    );
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("invariant-capture-native.ko", &executable)
        } else {
            UnitSource::analyze("invariant-capture-native.ko", &executable)
        }
        .unwrap();
        let llvm = unit.lower_to_llvm();
        use crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order;
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[0, 1, 2, 3, 4]),
            b"seven\nnine\nnine\neleven\neleven\neleven\neleven\n",
        );
    }
}

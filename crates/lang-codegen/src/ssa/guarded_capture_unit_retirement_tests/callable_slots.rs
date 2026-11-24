//! Unit witnesses for concrete callable environment identity and capture order.
use super::{ClosureCaptureOperand, EntityId, Operation, SymbolKind, UnitSource};
use crate::native_tests::boxed_enum_tests::{
    assert_success, lower_to_llvm, run_counted_allocations,
};

fn verified(unit: &UnitSource) -> (crate::ssa::model::Program, crate::ssa::model::FunctionId) {
    unit.assert_frontend_clean();
    let (program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    (program, entry)
}

#[test]
fn mutable_callee_uses_its_concrete_owner_not_an_extra_environment_argument() {
    const SOURCE: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>) {\nvar f: (Int) -> Unit = { n -> read(xs) }\nval used = f(1) }";
    let unit = UnitSource::analyze("mutable-callee.ko", SOURCE).unwrap();
    let (program, entry) = verified(&unit);
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let formation = function.instructions.iter().find(|inst| {
        matches!(&inst.operation, Operation::ClosureConstruct { captures, .. } if matches!(captures.as_slice(), [ClosureCaptureOperand::Shared(_)]))
    }).unwrap();
    let [EntityId::Value(owner)] = formation.results.as_slice() else {
        panic!("one concrete owner")
    };
    let uses = function.instructions.iter().filter(|inst| {
        matches!(&inst.operation, Operation::CallableInvoke { callable, arguments } if callable == owner && arguments.len() == 1)
    }).collect::<Vec<_>>();
    assert_eq!(
        uses.len(),
        1,
        "one invocation of the actual local owner with one source argument:\n{}",
        crate::ssa::render::render_program(&program)
    );
    assert_eq!(unit.sources().slice(uses[0].origin.span()), Ok("f(1)"));
    let drop = function
        .instructions
        .iter()
        .find(|inst| inst.operation == Operation::Drop { owner: *owner })
        .unwrap();
    assert_eq!(drop.block, uses[0].block);
    assert!(drop.id.index() > uses[0].id.index());

    let visible = SOURCE
        .replace(
            "fun read(xs: List<Int>) {}",
            "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"captured\") } }",
        )
        .replace(
            "{ n -> read(xs) }",
            "{ n -> if (n == 1) { read(xs) } else { println(\"wrong argument\") } }",
        );
    let program = format!("{visible}\nfun entry(): Unit {{ run(listOf(7)) }}");
    let ir = lower_to_llvm("mutable-callee.ko", &program);
    assert_success(&run_counted_allocations(&ir, 1), b"captured\n");
}

#[test]
fn loop_carried_environment_keeps_the_full_checked_capture_order() {
    const SOURCE: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, label: Int, flags: List<Boolean>) {
            var f: () -> Unit = { val seen = label\nval first = read(ys)\nval second = read(xs) }
            for (_ in flags) { val invoked = f() }
            val after = f()
        }";
    let unit = UnitSource::analyze("full-capture-order.ko", SOURCE).unwrap();
    let (program, entry) = verified(&unit);
    let module = program.module(entry.module()).unwrap();
    let run = module.function(entry).unwrap();
    let params = &run.blocks[0].parameters;
    let [
        xs @ EntityId::Value(_),
        ys @ EntityId::Value(_),
        label,
        EntityId::Loan(_),
    ] = params.as_slice()
    else {
        panic!("ordered source parameters: {params:?}");
    };
    let original = |mut loan| loop {
        if params.contains(&EntityId::Loan(loan)) {
            break EntityId::Loan(loan);
        }
        let borrow = run
            .instructions
            .iter()
            .find(|inst| inst.results == [EntityId::Loan(loan)])
            .unwrap();
        match borrow.operation {
            Operation::SharedReborrow { source } => loan = source,
            Operation::BorrowBegin { place, .. } => {
                let root = run
                    .instructions
                    .iter()
                    .find(|inst| inst.results == [EntityId::Place(place)])
                    .unwrap();
                let Operation::RootPlace { owner } = root.operation else {
                    panic!("actual root parameter");
                };
                break EntityId::Value(owner);
            }
            ref op => panic!("unexpected capture loan: {op:?}"),
        }
    };
    let (formation, thunk, roots) = run
        .instructions
        .iter()
        .find_map(|inst| {
            let Operation::ClosureConstruct {
                thunk, captures, ..
            } = &inst.operation
            else {
                return None;
            };
            Some((
                inst,
                *thunk,
                captures
                    .iter()
                    .map(|capture| match capture {
                        ClosureCaptureOperand::Shared(loan) => original(*loan),
                        _ => panic!("all captures must be shared"),
                    })
                    .collect::<Vec<_>>(),
            ))
        })
        .unwrap();
    assert_eq!(roots, [*label, *ys, *xs]);
    let outer = run.block(formation.block).unwrap();
    let crate::ssa::model::TerminatorKind::Branch(edge) = &outer.terminator.as_ref().unwrap().kind
    else {
        panic!("formed environment passed to loop");
    };
    assert!(edge.arguments.contains(&formation.results[0]));
    let thunk = module.function(thunk).unwrap();
    let projections = thunk
        .instructions
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::SharedFieldLoan { field, .. } => Some(field),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(projections, [0, 1, 2]);

    let visible = SOURCE.replace("fun read(xs: List<Int>) {}", "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"xs\") } else { println(\"ys\") } }")
        .replace("val seen = label", "val seen = label\nif (seen == 3) { println(\"label\") }");
    let program = format!(
        "{visible}\nfun entry(): Unit {{ run(listOf(7), listOf(9), 3, listOf<Boolean>()); run(listOf(7), listOf(9), 3, listOf(true, false)) }}"
    );
    let ir = lower_to_llvm("full-capture-order.ko", &program);
    assert_success(
        &run_counted_allocations(&ir, 5),
        b"label\nys\nxs\nlabel\nys\nxs\nlabel\nys\nxs\nlabel\nys\nxs\n",
    );
}

#[test]
fn original_borrowed_opaque_callable_invokes_the_incoming_view_without_owning_it() {
    const SOURCE: &str = "fun run(cb: move () -> Unit) { val used = cb() }";
    let unit = UnitSource::analyze("opaque-callee.ko", SOURCE).unwrap();
    let (program, entry) = verified(&unit);
    let run = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let [EntityId::Loan(parameter)] = run.blocks[0].parameters.as_slice() else {
        panic!("one incoming callable-view loan");
    };
    let [call] = run.instructions.as_slice() else {
        panic!("invocation without synthetic closure, ownership transfer or retirement");
    };
    assert!(
        matches!(&call.operation, Operation::CallableInvokeView { view, arguments }
        if view == parameter && arguments.is_empty())
    );
    assert_eq!(unit.sources().slice(call.origin.span()), Ok("cb()"));
    assert!(unit.ownership().captures().is_empty());
    assert!(unit.ownership().drops().is_empty());
    let executable = format!(
        "{SOURCE}\nfun entry(): Unit {{ val text = \"still alive\"; val cb: move () -> Unit = move {{ println(text) }}; run(cb); val after = cb() }}"
    );
    let output = crate::native_tests::emit_link_and_run("opaque-callee.ko", &executable, "entry");
    assert_success(&output, b"still alive\nstill alive\n");
}

#[test]
fn original_owned_opaque_callable_has_no_executable_entry_abi() {
    use crate::ssa::LoweringErrorKind;
    const SOURCE: &str = "fun run(own cb: move () -> Unit) { val used = cb() }";
    let unit = UnitSource::analyze("opaque-owner.ko", SOURCE).unwrap();
    unit.assert_frontend_clean();
    assert!(
        unit.ownership().captures().is_empty(),
        "do not guess a lambda"
    );
    let Err(error) = unit.lower_entry(unit.declaration("run", SymbolKind::Function)) else {
        panic!("opaque owned callable remains outside the current view-only parameter ABI");
    };
    assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode);
    assert_eq!(
        unit.sources()
            .slice(error.span.expect("actual parameter span")),
        Ok("own cb: move () -> Unit")
    );
}

#[test]
fn pending_named_callable_source_checks_distinguish_argument_transport() {
    // The owning cases reproduce the two Single sources. The Borrow neighbors
    // leave the currently bound owner intact through the inner call.
    for (mode, conditional) in [("own ", false), ("own ", true), ("", false), ("", true)] {
        let (parameter, prelude, body) = if conditional {
            (
                "flag: Boolean, ",
                "fun noop(): Unit {}\n",
                "if (flag) (consume(f)) else (noop())",
            )
        } else {
            ("", "", "consume(f)")
        };
        let source = format!(
            "fun read(xs: List<Int>) {{}}\nfun consume({mode}g: move (Unit) -> Unit) {{}}\n{prelude}fun run({parameter}own xs: List<Int>) {{\nval f: move (Unit) -> Unit = move {{ arg -> read(xs) }}\nval used = f({body}) }}"
        );
        let unit = UnitSource::analyze("pending-callee.ko", &source).unwrap();
        unit.assert_frontend_clean();
        let Err(error) = unit.lower_entry(unit.declaration("run", SymbolKind::Function)) else {
            panic!("unsupported callable input unexpectedly lowered: {mode:?} {body}");
        };
        assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
        assert_eq!(
            unit.sources()
                .slice(error.span.expect("exact rejected operand")),
            Ok(if mode.is_empty() { "arg" } else { "f" }),
            "{mode:?} {body}"
        );
    }
}

#[test]
fn pending_named_callable_scalar_borrow_retains_the_original_owner() {
    for argument in ["observe(f)", "if (flag) (observe(f)) else (noop())"] {
        let source = format!(
            "fun read(xs: List<Int>) {{ if (xs[0] == 7) {{ println(\"invoked\") }} }}
             fun observe(g: move (Int) -> Unit): Int = 3
             fun noop(): Int = 3
             fun run(flag: Boolean, own xs: List<Int>) {{
                 val f: move (Int) -> Unit = move {{ n -> if (n == 3) {{ read(xs) }} else {{ println(\"wrong argument\") }} }}
                 val used = f({argument})
             }}
             fun entry(): Unit {{ run(true, listOf(7)); run(false, listOf(7)) }}"
        );
        let unit = UnitSource::analyze("pending-callee-control.ko", &source).unwrap();
        let (program, entry) = verified(&unit);
        let run = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let formation = run
            .instructions
            .iter()
            .find(|inst| {
                matches!(&inst.operation, Operation::ClosureConstruct { captures, .. }
                if matches!(captures.as_slice(), [ClosureCaptureOperand::Owned(_)]))
            })
            .unwrap();
        let [EntityId::Value(owner)] = formation.results.as_slice() else {
            panic!("one actual callable owner");
        };
        let invocations = run
            .instructions
            .iter()
            .filter_map(|inst| match &inst.operation {
                Operation::CallableInvoke {
                    callable,
                    arguments,
                } if arguments.len() == 1 => Some((inst, *callable)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let &[(invoke, invoked_owner)] = invocations.as_slice() else {
            panic!("one source call with one argument");
        };
        if argument == "observe(f)" {
            assert_eq!(invoked_owner, *owner);
        } else {
            use crate::ssa::model::TerminatorKind;
            let join = run.block(invoke.block).unwrap();
            let join_slot = join
                .parameters
                .iter()
                .position(|arg| *arg == EntityId::Value(invoked_owner))
                .expect("invoke the owner reaching the join, not a stale entry value");
            let initial = run.block(formation.block).unwrap();
            let TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &initial.terminator.as_ref().unwrap().kind
            else {
                panic!("argument selects an edge after the callable has formed");
            };
            assert_ne!(when_true.target, when_false.target);
            for selected in [when_true, when_false] {
                let arm = run.block(selected.target).unwrap();
                let slot = selected
                    .arguments
                    .iter()
                    .position(|arg| *arg == EntityId::Value(*owner))
                    .expect("both input edges carry the actual formed owner");
                let TerminatorKind::Branch(to_join) = &arm.terminator.as_ref().unwrap().kind else {
                    panic!("both arms lead to the common invocation");
                };
                assert_eq!(to_join.target, join.id);
                assert_eq!(to_join.arguments[join_slot], arm.parameters[slot]);
            }
        }
        let drops = run
            .instructions
            .iter()
            .filter(|inst| {
                inst.operation
                    == (Operation::Drop {
                        owner: invoked_owner,
                    })
            })
            .collect::<Vec<_>>();
        let [drop] = drops.as_slice() else {
            panic!("retire the invoked owner exactly once");
        };
        assert_eq!(drop.block, invoke.block);
        assert!(drop.id.index() > invoke.id.index());
        assert_eq!(
            unit.sources().slice(invoke.origin.span()).unwrap(),
            format!("f({argument})")
        );
        let output =
            crate::native_tests::emit_link_and_run("pending-callee-control.ko", &source, "entry");
        assert_success(&output, b"invoked\ninvoked\n");
    }
}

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
    let effects = run
        .instructions
        .iter()
        .filter(|inst| !super::is_unit_literal(inst))
        .collect::<Vec<_>>();
    let [call] = effects.as_slice() else {
        panic!(
            "invocation without synthetic closure, ownership transfer or retirement: {effects:?}"
        );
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
fn pending_named_callable_unit_borrow_retains_the_invoked_owner() {
    // The Borrow cases leave the evaluated owner intact. Ownership-consuming
    // variants now fail in the frontend before any lowering input is available.
    for conditional in [false, true] {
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
            "fun read(xs: List<Int>) {{}}\nfun consume(g: move (Unit) -> Unit) {{}}\n{prelude}fun run({parameter}own xs: List<Int>) {{\nval f: move (Unit) -> Unit = move {{ arg -> read(xs) }}\nval used = f({body}) }}"
        );
        let unit = UnitSource::analyze("pending-callee.ko", &source).unwrap();
        let (program, entry) = verified(&unit);
        let run = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let mut calls = run
            .instructions
            .iter()
            .filter_map(|inst| match &inst.operation {
                Operation::CallableInvoke {
                    callable,
                    arguments,
                } if matches!(arguments.as_slice(), [EntityId::Loan(_)]) => Some(*callable),
                _ => None,
            });
        let owner = calls
            .next()
            .expect("invoke the closure with one borrowed Unit");
        assert!(calls.next().is_none());
        assert_eq!(
            run.instructions
                .iter()
                .filter(|inst| inst.operation == Operation::Drop { owner })
                .count(),
            1,
            "retire the invoked closure after the argument loan, including across the join"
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

const SCOPED_OWNED_SOURCE: &str = r#"fun run(own cb: move () -> Unit) { val used = cb() }
fun choose(flag: Boolean): Unit {
    if (flag) {
        val first = "left".clone()
        val left: move () -> Unit = move { println(first) }
        run(left)
    } else {
        val second = "right".clone()
        val third = "extra".clone()
        val right: move () -> Unit = move { println(second); println(third) }
        run(right)
    }
}
fun main(): Unit { choose(true); choose(false) }"#;

#[test]
fn ordinary_owning_callable_passes_and_retires_the_original_owner() {
    use crate::ssa::model::{Ownership, SsaTypeKind};
    let unit = UnitSource::analyze("scoped-owned-source.ko", SCOPED_OWNED_SOURCE).unwrap();
    unit.assert_frontend_clean();
    use lang_frontend::{
        ownership_checking::{UnitCallableOrigin, UnitDropPoint, UnitDropTarget},
        parser::{Expression, Item, NameMarker},
        type_checking::{UnitCallTarget, UnitCallableTarget, UnitExpressionId},
    };
    let index = unit.names().names().index();
    let [source] = index.source_units() else {
        panic!("one compilation-unit source");
    };
    let run = unit.declaration("run", SymbolKind::Function);
    let signature = crate::ssa::unit_plan::unit_callable_signature(
        unit.types(),
        UnitCallableTarget::Declaration(run),
    )
    .unwrap();
    let [parameter] = signature.parameters() else {
        panic!("one original owning formal");
    };
    let parameter = parameter.symbol().unwrap();
    let root = index
        .declarations()
        .iter()
        .find(|row| row.id() == run)
        .unwrap()
        .root();
    let Item::Function { parameters, .. } =
        unit.parsed().ast().items().get(root).unwrap().payload()
    else {
        panic!("original run declaration");
    };
    let [original_formal] = parameters.as_slice() else {
        panic!("one source formal");
    };
    let NameMarker::Present(expected_origin) = original_formal.name else {
        panic!("the original formal is named");
    };
    assert_eq!(unit.sources().slice(expected_origin), Ok("cb"));
    let (call, callee) = unit
        .parsed()
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| match node.payload() {
            Expression::Call { callee, .. } if unit.sources().slice(node.span()) == Ok("cb()") => {
                Some((id, *callee))
            }
            _ => None,
        })
        .expect("original opaque cb()");
    let call = UnitExpressionId::new(source.id(), call);
    let callee = UnitExpressionId::new(source.id(), callee);
    let owned = unit.ownership();
    assert!(owned.deferred().is_empty());
    assert_eq!(
        unit.types().call(call).unwrap().target(),
        UnitCallTarget::FunctionValue
    );
    assert_eq!(owned.call_may_dispatch(call), Some(true));
    assert!(
        matches!(
            owned.callable_origin(callee).map(|fact| fact.origin()),
            Some(UnitCallableOrigin::Parameter(actual)) if actual == parameter
        ),
        "the opaque inner invocation has no guessed lambda"
    );
    let drops = owned
        .drops()
        .iter()
        .filter(|fact| fact.target() == UnitDropTarget::Named(parameter))
        .collect::<Vec<_>>();
    let [drop] = drops.as_slice() else {
        panic!("one actual cleanup for the original formal");
    };
    assert_eq!(drop.point(), UnitDropPoint::CallReturn(call));
    assert_eq!(drop.value_origin(), expected_origin);

    let entry = unit.declaration("main", SymbolKind::Function);
    let ((program, entry), routes) = {
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(entry));
        (lowered.expect("ordinary validated source Unit"), routes)
    };
    let module = program.module(entry.module()).unwrap();
    let workers = module
        .functions
        .iter()
        .filter(|f| f.name.contains(".run.d"))
        .collect::<Vec<_>>();
    let [worker] = workers.as_slice() else {
        panic!("one unspecialized worker")
    };
    assert!(routes.contains(&worker.name));
    let [formal @ EntityId::Value(owner)] = worker.blocks[0].parameters.as_slice() else {
        panic!("one MoveOnly owner")
    };
    let ty = worker.entity(*formal).unwrap().ty.semantic_type();
    assert_eq!(
        module.type_kind(ty),
        Some(&SsaTypeKind::ScopedOwningCallable)
    );
    assert_eq!(module.type_ownership(ty), Some(Ownership::MoveOnly));
    let operations = worker
        .instructions
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::CallableInvoke { callable, .. } if callable == *owner => {
                assert_eq!(unit.sources().slice(inst.origin.span()), Ok("cb()"));
                Some("invoke")
            }
            Operation::Drop { owner: dropped } if dropped == *owner => Some("drop"),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(operations, ["invoke", "drop"]);

    let mut layouts = Vec::new();
    for caller in &module.functions {
        for block in &caller.blocks {
            for pair in block.instructions.windows(2) {
                let first = caller.instruction(pair[0]).unwrap();
                let second = caller.instruction(pair[1]).unwrap();
                if let Operation::PackScopedOwningCallable { payload } = first.operation {
                    assert!(routes.contains(&caller.name));
                    let Operation::DirectCall {
                        callee,
                        receiver: None,
                        arguments,
                    } = &second.operation
                    else {
                        panic!("only the direct edge can consume an owning pack")
                    };
                    assert_eq!(*callee, worker.id());
                    assert_eq!(arguments, &first.results);
                    let layout = caller
                        .entity(EntityId::Value(payload))
                        .unwrap()
                        .ty
                        .semantic_type();
                    let Some(SsaTypeKind::ConcreteClosure { captures, .. }) =
                        module.type_kind(layout)
                    else {
                        panic!("actual concrete payload")
                    };
                    layouts.push(captures.len());
                }
            }
        }
    }
    layouts.sort_unstable();
    assert_eq!(layouts, [1, 2]);
    let ir = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    assert_eq!(
        ir.matches(&format!(
            "notail call void @f{}.{}",
            worker.id().index(),
            worker.name
        ))
        .count(),
        2
    );
    assert_eq!(
        ir.lines()
            .filter(|line| line.contains("call ") && line.contains("@malloc("))
            .count(),
        3
    );
    let run = run_counted_allocations(&ir, 3);
    assert_success(&run, b"left\nright\nextra\n");

    // The exact selected thunk has a valid ordinary direct call, but that
    // effect is not certified for this restricted internal transfer.
    let escaped = SCOPED_OWNED_SOURCE.replace(
        "choose(true); choose(false)",
        "val unaccounted = run; choose(true); choose(false)",
    );
    let bad = UnitSource::analyze("scoped-owned-escaped.ko", &escaped).unwrap();
    bad.assert_frontend_clean();
    assert!(
        bad.lower_entry(bad.declaration("main", SymbolKind::Function))
            .is_err()
    );

    let unknown = format!(
        "fun unchecked() {{}}\n{}",
        SCOPED_OWNED_SOURCE.replace(
            "move { println(first) }",
            "move { println(first); unchecked() }"
        )
    );
    let bad = UnitSource::analyze("scoped-owned-unproved.ko", &unknown).unwrap();
    bad.assert_frontend_clean();
    let rejected = bad
        .lower_entry(bad.declaration("main", SymbolKind::Function))
        .err()
        .expect("reject the unproved selected thunk");
    assert_eq!(
        rejected.kind,
        crate::ssa::LoweringErrorKind::UnsupportedNode
    );
}

const DIRECT_SCALAR_SNAPSHOT: &str = r#"fun run(own cb: move () -> Unit) { val used = cb() }
fun runtimeValue(): Int { return 42 }
fun main(): Unit {
    val snapshot = runtimeValue()
    val callback: move () -> Unit = move { val observed = snapshot }
    run(callback)
    println("${snapshot}")
}
"#;

#[test]
fn ordinary_owning_callable_reads_one_immutable_runtime_scalar_snapshot() {
    use crate::ssa::model::PlaceAccess;
    use lang_frontend::ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode};
    let unit = UnitSource::analyze("scoped-copy-int.ko", DIRECT_SCALAR_SNAPSHOT).unwrap();
    unit.assert_frontend_clean();
    let captures = unit.ownership().captures();
    assert!(matches!(captures, [capture]
        if capture.mode() == ClosureCaptureMode::Owned
            && capture.effect() == ClosureCaptureEffect::Copy));
    let (program, entry) = unit
        .lower_entry(unit.declaration("main", SymbolKind::Function))
        .unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let main = module.function(entry).unwrap();
    let [thunk] = main
        .instructions
        .iter()
        .filter_map(|inst| {
            let Operation::ClosureConstruct {
                thunk,
                ref captures,
                ..
            } = inst.operation
            else {
                return None;
            };
            matches!(captures.as_slice(), [ClosureCaptureOperand::Owned(_)]).then_some(thunk)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("expected one concrete closure formation");
    };
    assert!(
        module
            .function(thunk)
            .unwrap()
            .instructions
            .iter()
            .any(|inst| {
                matches!(
                    inst.operation,
                    Operation::Read {
                        source: PlaceAccess::Loan(_)
                    }
                )
            })
    );
    assert_eq!(
        main.instructions
            .iter()
            .filter(|inst| { matches!(inst.operation, Operation::PackScopedOwningCallable { .. }) })
            .count(),
        1
    );
    let output = crate::native_tests::emit_link_and_run(
        "scoped-copy-int.ko",
        DIRECT_SCALAR_SNAPSHOT,
        "main",
    );
    assert_success(&output, b"42\n");
}

#[test]
fn ordinary_owning_callable_keeps_scalar_multi_hop_forwarding_and_other_effects_out() {
    let mutable = DIRECT_SCALAR_SNAPSHOT.replace("val snapshot", "var snapshot");
    let printed = DIRECT_SCALAR_SNAPSHOT.replace(
        "val observed = snapshot",
        r#"println("extra"); val observed = snapshot"#,
    );
    let forwarded = DIRECT_SCALAR_SNAPSHOT.replace(
        "fun run(own cb: move () -> Unit) { val used = cb() }",
        "fun run(own cb: move () -> Unit): Unit { relay(cb) }\n\
         fun relay(own cb: move () -> Unit): Unit { terminal(cb) }\n\
         fun terminal(own cb: move () -> Unit) { val used = cb() }",
    );
    for (label, source) in [
        ("mutable", mutable),
        ("print effect", printed),
        ("two hops", forwarded),
    ] {
        assert_ne!(source, DIRECT_SCALAR_SNAPSHOT, "{label}");
        let unit = UnitSource::analyze("scoped-copy-int-refused.ko", &source)
            .unwrap_or_else(|error| panic!("{label}: {error:?}"));
        unit.assert_frontend_clean();
        assert!(
            unit.lower_entry(unit.declaration("main", SymbolKind::Function))
                .is_err(),
            "{label}: {source}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn ordinary_owning_callable_uses_the_existing_process_fatal_stdout_failure() {
    use crate::native_tests::TestDirectory;
    use std::{
        fs::{self, File},
        os::unix::process::ExitStatusExt,
        process::{Command, Stdio},
    };
    let unit = UnitSource::analyze("scoped-owned-source.ko", SCOPED_OWNED_SOURCE).unwrap();
    unit.assert_frontend_clean();
    let scratch = TestDirectory::create();
    let object = scratch.join("scoped.o");
    let executable = scratch.join("scoped-fatal");
    let read_only_stdout = scratch.join("read-only-stdout");
    unit.emit(unit.declaration("main", SymbolKind::Function), &object)
        .unwrap();
    fs::write(&read_only_stdout, b"").unwrap();
    let link = Command::new(crate::test_support::ir_clang())
        .arg(object)
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(link.status.success(), "{link:?}");

    // Do not use a closed pipe (SIGPIPE). An actual read-only fd 1 makes
    // libc write fail with EBADF; let the compiler's abort path terminate.
    let run = Command::new("/bin/sh")
        .arg("-c")
        .arg("ulimit -c 0 || exit 125; exec \"$1\"")
        .arg("koven-scoped-fatal-test")
        .arg(&executable)
        .current_dir(scratch.join("."))
        .stdin(Stdio::null())
        .stdout(Stdio::from(File::open(&read_only_stdout).unwrap()))
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(run.status.signal(), Some(6), "{run:?}");
    assert!(
        String::from_utf8_lossy(&run.stderr)
            .lines()
            .any(|line| line == "abort: stdout write failed")
    );
    assert_eq!(fs::metadata(read_only_stdout).unwrap().len(), 0);
}

//! One-shot iteration callable transport keeps concrete physical identities.
use super::*;
use lang_frontend::ownership_checking::UnitLoweringFacts;

#[test]
fn mutable_iteration_capture_distinguishes_layout_and_slot_transport() {
    let original = ORIGINAL;
    let immutable_g = original.replace("var g:", "val g:");
    let immutable_f = original
        .replace("var f: move () -> Unit = move {}\n", "")
        .replace(
            "f = (move { g() })",
            "val f: move () -> Unit = (move { g() })",
        );
    let local = immutable_f.replace("var g:", "val g:");
    let branch = "fun read(n: Int) {}\nfun run(xs: List<Int>, flag: Boolean) { for (n in xs) {\nvar g: () -> Unit = {}\nif (flag) { g = ({ read(n) }) } else { g = ({}) }\nval f: move () -> Unit = move { g() }\nval used = f()\nbreak } }";
    for (name, text, rejected_at) in [
        ("immutable-g", immutable_g.as_str(), None),
        ("immutable-f", immutable_f.as_str(), None),
        ("both-local-immutable", local.as_str(), None),
        ("conditional-layout", branch, None),
    ] {
        let unit = UnitSource::analyze("mutable-iteration-capture.ko", text).unwrap();
        unit.assert_frontend_clean();
        let evidenced = unit
            .ownership()
            .closures()
            .iter()
            .filter_map(|closure| {
                unit.ownership()
                    .guarded_capture_layout(closure.expression())
            })
            .collect::<Vec<_>>();
        if name == "conditional-layout" {
            let [layout] = evidenced.as_slice() else {
                panic!("one sealed guarded wrapper")
            };
            let [left, right] = layout.children();
            assert_ne!(left, right);
            let left_captures = unit.ownership().captures_of(left).collect::<Vec<_>>();
            let [left_capture] = left_captures.as_slice() else {
                panic!("one iteration child capture")
            };
            assert_eq!(left_capture.mode(), ClosureCaptureMode::Shared);
            assert_eq!(unit.ownership().captures_of(right).count(), 0);
        } else {
            assert!(evidenced.is_empty(), "{name}");
        }
        let result = unit.lower_entry(unit.declaration("run", SymbolKind::Function));
        if let Some(rejected_at) = rejected_at {
            let error = result
                .err()
                .unwrap_or_else(|| panic!("{name} unexpectedly admitted"));
            assert_eq!(
                error.kind,
                crate::ssa::LoweringErrorKind::UnsupportedNode,
                "{name}"
            );
            assert_eq!(
                error.span.and_then(|span| unit.sources().slice(span).ok()),
                Some(rejected_at),
                "{name}"
            );
        } else {
            let (program, _) =
                result.expect("immutable local nested capture is the positive control");
            crate::ssa::verify::verify_program(&program).unwrap();
            crate::llvm::render_verified_program(&program).unwrap();
        }
        if name == "conditional-layout" {
            let visible = text.replace(
                "fun read(n: Int) {}",
                "fun read(n: Int) { if (n == 7) { println(\"seven\") } else { println(\"wrong\") } }",
            );
            let executable = format!(
                "{visible}\nfun entry(): Unit {{ run(listOf<Int>(), true); println(\"empty\"); run(listOf(9), false); println(\"false\"); run(listOf(7, 9), true); println(\"true\") }}"
            );
            let llvm = crate::native_tests::boxed_enum_tests::lower_to_llvm(
                "guarded-iteration-capture-native.ko",
                &executable,
            );
            let output = crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(
                &llvm,
                &[0, 1],
            );
            crate::native_tests::boxed_enum_tests::assert_success(
                &output,
                b"empty\nfalse\nseven\ntrue\n",
            );
        }
        if name == "immutable-f" {
            let visible = text.replace(
                "fun read(n: Int) {}",
                "fun read(n: Int) { if (n == 7) { println(\"seven\") } }",
            );
            let executable = format!("{visible}\nfun entry(): Unit {{ run(listOf(7, 9)) }}");
            let llvm = crate::native_tests::boxed_enum_tests::lower_to_llvm(
                "mutable-iteration-capture.ko",
                &executable,
            );
            let output = crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(
                &llvm,
                &[0],
            );
            crate::native_tests::boxed_enum_tests::assert_success(&output, b"seven\n");
        }
    }
}

#[test]
fn mutable_callable_slot_distinguishes_pointer_from_environment() {
    let source = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>) { var f: move () -> Unit = move {}\nf = (move { read(xs) })\nval used = f() }";
    let pointer = source.replace("read(xs) })", "read(listOf(7)) })");
    for (label, text) in [("concrete", source), ("pointer", &pointer)] {
        let unit = UnitSource::analyze("mutable-callable-slot.ko", text).unwrap();
        unit.assert_frontend_clean();
        let (result, routes) = crate::ssa::refine::observe_routing(|| {
            unit.lower_entry(unit.declaration("run", SymbolKind::Function))
        });
        if label == "concrete" {
            let error = result
                .err()
                .expect("different callable physical types are not interchangeable");
            assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
            assert_eq!(
                error.span.and_then(|span| unit.sources().slice(span).ok()),
                Some("move { read(xs) }")
            );
        } else {
            let (program, entry) =
                result.expect("two thin pointers should use the same physical type");
            let run = program
                .module(entry.module())
                .unwrap()
                .function(entry)
                .unwrap();
            assert!(routes.contains(&run.name), "{routes:?}");
            crate::ssa::verify::verify_program(&program).unwrap();
            crate::llvm::render_verified_program(&program).unwrap();
        }
    }
}

const ORIGINAL: &str = "fun read(n: Int) {}
fun run(xs: List<Int>) { var f: move () -> Unit = move {}
for (n in xs) { var g: () -> Unit = { read(n) }
f = (move { g() })
val used = f()
break } }";

#[test]
fn dead_thin_placeholder_and_current_iteration_closure_use_distinct_slots() {
    use crate::ssa::model::{LoanKind, TerminatorKind};
    let unit = UnitSource::analyze("separate-iteration-callable-slots.ko", ORIGINAL).unwrap();
    unit.assert_frontend_clean();
    let (result, routes) = crate::ssa::refine::observe_routing(|| {
        unit.lower_entry(unit.declaration("run", SymbolKind::Function))
    });
    let (program, entry) =
        result.unwrap_or_else(|error| panic!("{error:?}; drops: {:?}", unit.ownership().drops()));
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let run = module.function(entry).unwrap();
    assert!(routes.contains(&run.name), "{routes:?}");
    let mut address = run.instructions.iter().filter_map(|inst| {
        match (&inst.operation, inst.results.as_slice()) {
            (Operation::FunctionAddress { .. }, [EntityId::Value(value)]) => Some((inst, *value)),
            _ => None,
        }
    });
    let (thin, thin_owner) = address.next().expect("original no-capture lambda");
    assert!(address.next().is_none());
    let cleanup = |owner| {
        run.instructions
            .iter()
            .filter(|inst| matches!(inst.operation, Operation::Drop { owner: actual } if actual == owner))
            .collect::<Vec<_>>()
    };
    let thin_drops = cleanup(thin_owner);
    let [thin_drop] = thin_drops.as_slice() else {
        panic!("retire placeholder once");
    };
    assert_eq!(thin_drop.block, thin.block);

    let constructions: Vec<_> = run
        .instructions
        .iter()
        .filter(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
        .collect();
    let [inner, outer] = constructions.as_slice() else {
        panic!("exact inner and outer environments");
    };
    let Operation::ClosureConstruct { captures, .. } = &inner.operation else {
        unreachable!()
    };
    let [ClosureCaptureOperand::Shared(child)] = captures.as_slice() else {
        panic!("inner reborrow");
    };
    let element = run
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::SharedReborrow { source }, [EntityId::Loan(result)]) if result == child => {
                Some(*source)
            }
            _ => None,
        })
        .expect("inner borrows actual current element");
    let element_place = run
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (
                Operation::BorrowBegin {
                    place,
                    kind: LoanKind::Shared,
                },
                [EntityId::Loan(result)],
            ) if *result == element => Some(*place),
            _ => None,
        })
        .expect("current element loan");
    assert!(run.instructions.iter().any(|inst| inst.block == inner.block
        && inst.results == [EntityId::Place(element_place)]
        && matches!(inst.operation, Operation::ContainerElementPlace { .. })));
    let Operation::ClosureConstruct {
        captures, thunk, ..
    } = &outer.operation
    else {
        unreachable!()
    };
    let [EntityId::Value(inner_owner)] = inner.results.as_slice() else {
        panic!("inner owner")
    };
    let [EntityId::Value(replacement)] = outer.results.as_slice() else {
        panic!("outer replacement")
    };
    assert_eq!(captures, &[ClosureCaptureOperand::Owned(*inner_owner)]);
    assert!(cleanup(*inner_owner).is_empty(), "owned by the outer drop");
    assert_ne!(*replacement, thin_owner);
    assert_ne!(
        run.entity(EntityId::Value(*replacement)).unwrap().ty,
        run.entity(EntityId::Value(thin_owner)).unwrap().ty
    );
    assert!(
        module
            .function(*thunk)
            .unwrap()
            .instructions
            .iter()
            .any(|inst| matches!(inst.operation, Operation::CallableInvokeView { .. }))
    );
    let invoke = run.instructions.iter().find(|inst| matches!(
        inst.operation, Operation::CallableInvoke { callable, .. } if callable == *replacement
    )).expect("call the newly constructed outer closure");
    let after: Vec<_> = run
        .instructions
        .iter()
        .filter(|inst| inst.block == invoke.block && inst.id.index() > invoke.id.index())
        .map(|inst| &inst.operation)
        .collect();
    assert!(
        matches!(
            after.as_slice(),
            [Operation::Drop { owner }, Operation::BorrowEnd { loan }, Operation::BorrowEnd { .. }]
                if *owner == *replacement && *loan == element
        ),
        "{after:?}"
    );
    assert_eq!(cleanup(*replacement).len(), 1);

    let block_end = |id| &run.block(id).unwrap().terminator.as_ref().unwrap().kind;
    let assert_no_callable_transport = |edge: &crate::ssa::model::Edge| {
        assert!(!edge.arguments.contains(&EntityId::Value(thin_owner)));
        assert!(!edge.arguments.contains(&EntityId::Value(*replacement)));
    };
    let header = match block_end(thin.block) {
        TerminatorKind::Branch(edge) => {
            assert_no_callable_transport(edge);
            edge.target
        }
        // SSA can fuse a header with the sole predecessor of a one-shot loop.
        TerminatorKind::Conditional { .. } => thin.block,
        other => panic!("provider entry or fused header: {other:?}"),
    };
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = block_end(header)
    else {
        panic!("separate iteration and exhaustion paths");
    };
    assert_eq!(when_true.target, outer.block);
    assert_no_callable_transport(when_true);
    assert_no_callable_transport(when_false);
    assert_ne!(
        when_false.target, invoke.block,
        "zero iterations do not invoke"
    );
    assert!(run.instructions.iter().all(|inst| {
        inst.block != when_false.target
            || !matches!(
                inst.operation,
                Operation::ClosureConstruct { .. } | Operation::CallableInvoke { .. }
            )
    }));
    for path in [invoke.block, when_false.target] {
        match block_end(path) {
            TerminatorKind::Branch(edge) => assert_no_callable_transport(edge),
            TerminatorKind::Return { values } => assert!(values.is_empty()),
            other => panic!("normal loop exit: {other:?}"),
        }
    }

    let visible = ORIGINAL.replace(
        "fun read(n: Int) {}",
        "fun read(n: Int) { if (n == 7) { println(\"seven\") } else { println(\"wrong element\") } }",
    );
    let executable = format!(
        "{visible}
fun entry(): Unit {{ run(listOf<Int>()); println(\"empty done\"); run(listOf(7, 9)) }}"
    );
    let llvm = crate::native_tests::boxed_enum_tests::lower_to_llvm(
        "separate-iteration-callable-slots.ko",
        &executable,
    );
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"empty done\nseven\n");
}

#[test]
fn different_callable_layout_stays_unadmitted_across_backedge_or_post_loop_use() {
    for text in [
        ORIGINAL.replace("break", "continue"),
        ORIGINAL.replace("break } }", "break }\nval after = f() }"),
    ] {
        match UnitSource::analyze("live-iteration-callable-slot.ko", &text) {
            Ok(unit) => {
                let error = unit
                    .lower_entry(unit.declaration("run", SymbolKind::Function))
                    .err()
                    .expect("no distinct-slot proof at a carrying edge");
                assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
            }
            Err(rejection) => {
                // Only ownership may decline a borrow that escapes its iteration.
                assert!(
                    rejection
                        .report
                        .stages
                        .iter()
                        .any(|(stage, _)| *stage == "ownership"),
                    "{rejection:?}"
                );
                assert!(
                    rejection
                        .report
                        .diagnostics
                        .iter()
                        .all(|(stage, _)| *stage == "ownership"),
                    "{rejection:?}"
                );
            }
        }
    }
}

const DIRECT_BORROWED_REBINDING: &str = "fun read(xs: List<Int>) {}
fun run(own xs: List<Int>) { var f: () -> Unit = {}
f = ({ read(xs) })
val used = f() }";

#[test]
fn borrowed_rebinding_drops_new_callable_before_its_original_backing_list() {
    use crate::ssa::model::LoanKind;

    let unit =
        UnitSource::analyze("direct-borrowed-rebinding.ko", DIRECT_BORROWED_REBINDING).unwrap();
    unit.assert_frontend_clean();
    let (lowered, routes) = crate::ssa::refine::observe_routing(|| {
        unit.lower_entry(unit.declaration("run", SymbolKind::Function))
    });
    let (program, entry) = lowered.unwrap_or_else(|error| {
        panic!(
            "{error:?}; exact span {:?}; drops {:?}",
            error.span.and_then(|span| unit.sources().slice(span).ok()),
            unit.ownership().drops(),
        )
    });
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let run = module.function(entry).unwrap();
    assert!(routes.contains(&run.name), "{routes:?}");
    let [EntityId::Value(original)] = run.blocks[0].parameters.as_slice() else {
        panic!("actual owning List parameter");
    };
    let [(thin, thin_id)] = run
        .instructions
        .iter()
        .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::FunctionAddress { .. }, [EntityId::Value(id)]) => Some((inst, *id)),
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one capture-free placeholder")
    };
    let [(closure, concrete, loan)] = run
        .instructions
        .iter()
        .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::ClosureConstruct { captures, .. }, [EntityId::Value(id)]) => {
                let [ClosureCaptureOperand::Shared(loan)] = captures.as_slice() else {
                    panic!("new environment borrows rather than copies the List");
                };
                Some((inst, *id, *loan))
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one capturing environment")
    };
    assert_ne!(
        run.entity(EntityId::Value(thin_id)).unwrap().ty,
        run.entity(EntityId::Value(concrete)).unwrap().ty
    );
    let loan_place = run
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (
                Operation::BorrowBegin {
                    place,
                    kind: LoanKind::Shared,
                },
                [EntityId::Loan(actual)],
            ) if *actual == loan => Some(*place),
            _ => None,
        })
        .expect("new closure captures the original borrow");
    assert!(run.instructions.iter().any(|inst| {
        inst.results == [EntityId::Place(loan_place)]
            && inst.operation == Operation::RootPlace { owner: *original }
    }));
    let [(call,)] = run
        .instructions
        .iter()
        .filter_map(|inst| match &inst.operation {
            Operation::CallableInvoke {
                callable,
                arguments,
            } if *callable == concrete && arguments.is_empty() => Some((inst,)),
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("sole invocation of the new concrete owner")
    };
    assert_eq!(unit.sources().slice(call.origin.span()), Ok("f()"));
    let drops = run
        .instructions
        .iter()
        .filter_map(|inst| match &inst.operation {
            Operation::Drop { owner } => Some((inst.block, inst.id.index(), *owner)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [
        (thin_block, thin_drop, thin_owner),
        (closure_block, closure_drop, closure_owner),
        (backing_block, backing_drop, backing_owner),
    ] = drops.as_slice()
    else {
        panic!("one retirement per actual owner: {drops:?}");
    };
    assert_eq!(
        (*thin_owner, *closure_owner, *backing_owner),
        (thin_id, concrete, *original)
    );
    assert_eq!(
        (*thin_block, *closure_block, *backing_block),
        (thin.block, call.block, call.block)
    );
    assert!(thin.id.index() < *thin_drop && *thin_drop < closure.id.index());
    assert!(
        closure.id.index() < call.id.index()
            && call.id.index() < *closure_drop
            && *closure_drop < *backing_drop
    );

    let visible = DIRECT_BORROWED_REBINDING.replace(
        "fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"captured\") } }",
    );
    let executable = format!(
        "{visible}
fun entry(): Unit {{ run(listOf(7)) }}"
    );
    let ir = crate::native_tests::boxed_enum_tests::lower_to_llvm(
        "direct-borrowed-rebinding.ko",
        &executable,
    );
    let output = crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&ir, &[0]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"captured\n");
}

#[test]
fn borrowed_rebinding_does_not_extend_to_early_observations_or_another_replacement() {
    for text in [
        DIRECT_BORROWED_REBINDING.replace("\nf =", "\nval before = f()\nf ="),
        DIRECT_BORROWED_REBINDING.replace("\nval used", "\nf = ({ read(xs) })\nval used"),
    ] {
        let unit = UnitSource::analyze("nonterminal-borrowed-rebinding.ko", &text).unwrap();
        unit.assert_frontend_clean();
        let error = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .err()
            .expect("unproven physical rebindings are not admitted");
        assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
    }
}

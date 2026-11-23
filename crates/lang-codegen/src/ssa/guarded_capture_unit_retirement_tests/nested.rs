//! Strict Unit witness for the immediate lexical environment of a nested capture.
use super::{ClosureCaptureOperand, EntityId, Operation, SymbolKind, UnitSource};

#[test]
fn unit_nested_capture_borrows_the_immediate_thunk_environment_slot() {
    let text = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>) {
            val outer: move () -> Unit = move {
                val inner: () -> Unit = { read(xs) }
                val used = inner()
            }
            val used = outer()
        }";
    let unit = UnitSource::analyze("nested-capture.ko", text).unwrap();
    unit.assert_frontend_clean();
    let (program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .expect("original shared nested capture must lower");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let run = module.function(entry).unwrap();
    let [EntityId::Value(xs)] = run.blocks[0].parameters.as_slice() else {
        panic!("single original owned list");
    };
    let constructor = |function: &crate::ssa::model::Function| {
        let [(thunk, capture)] = function
            .instructions
            .iter()
            .filter_map(|instruction| match &instruction.operation {
                Operation::ClosureConstruct {
                    thunk, captures, ..
                } => {
                    let [capture] = captures.as_slice() else {
                        panic!("one actual environment slot per closure");
                    };
                    Some((*thunk, *capture))
                }
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one real nested formation per function");
        };
        (thunk, capture)
    };
    let (outer, capture) = constructor(run);
    assert_eq!(capture, ClosureCaptureOperand::Owned(*xs));
    let outer = module.function(outer).unwrap();
    let [EntityId::Loan(environment)] = outer.blocks[0].parameters.as_slice() else {
        panic!("outer thunk borrows its own environment");
    };
    let (inner, ClosureCaptureOperand::Shared(captured)) = constructor(outer) else {
        panic!("inner must borrow, not take the outer captured owner");
    };
    assert_ne!(outer.id, inner);
    let [field] = outer
        .instructions
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::SharedFieldLoan { base, field: 0 } if base == *environment => {
                let [EntityId::Loan(field)] = inst.results.as_slice() else {
                    panic!("a loan of the outer environment's captured slot");
                };
                Some(*field)
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("only one projection of the original outer environment slot");
    };
    assert!(outer.instructions.iter().any(|inst| {
        inst.results == [EntityId::Loan(captured)]
            && inst.operation == Operation::SharedReborrow { source: field }
    }));
    let inner_formation = outer
        .instructions
        .iter()
        .find(|inst| matches!(inst.operation, Operation::ClosureConstruct { thunk, .. } if thunk == inner))
        .unwrap();
    let [EntityId::Value(inner_owner)] = inner_formation.results.as_slice() else {
        panic!("inner formation produces its own owner");
    };
    // Dropping that exact closure ends its held capture loans in SSA.
    let release = outer
        .instructions
        .iter()
        .find(|inst| {
            inst.operation
                == Operation::Drop {
                    owner: *inner_owner,
                }
        })
        .unwrap_or_else(|| panic!("{}", crate::ssa::render::render_program(&program)));
    let field_end = outer
        .instructions
        .iter()
        .find(|inst| inst.operation == Operation::BorrowEnd { loan: field })
        .unwrap();
    assert_eq!(release.block, field_end.block);
    assert!(release.id.index() < field_end.id.index());

    let inner = module.function(inner).unwrap();
    let [EntityId::Loan(inner_environment)] = inner.blocks[0].parameters.as_slice() else {
        panic!("inner thunk receives its own environment");
    };
    let slot = inner
        .instructions
        .iter()
        .find_map(
            |inst| match (inst.operation.clone(), inst.results.as_slice()) {
                (Operation::SharedFieldLoan { base, field: 0 }, [EntityId::Loan(slot)])
                    if base == *inner_environment =>
                {
                    Some(*slot)
                }
                _ => None,
            },
        )
        .expect("inner environment has its distinct field zero");
    let followed = inner
        .instructions
        .iter()
        .find_map(
            |inst| match (inst.operation.clone(), inst.results.as_slice()) {
                (Operation::SharedReferenceFollow { source }, [EntityId::Loan(loan)])
                    if source == slot =>
                {
                    Some(*loan)
                }
                _ => None,
            },
        )
        .expect("inner thunk reads through the original shared capture");
    assert!(inner.instructions.iter().any(|inst| {
        matches!(&inst.operation, Operation::DirectCall { arguments, .. }
            if arguments == &[EntityId::Loan(followed)])
    }));

    let visible = text.replace(
        "fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs.size == 2) { println(\"captured\") } }",
    );
    let executable = format!("{visible}\nfun entry(): Unit {{ run(listOf(1, 2)) }}");
    let llvm =
        crate::native_tests::boxed_enum_tests::lower_to_llvm("nested-capture.ko", &executable);
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"captured\n");
}

const RECURSIVE_OWNED_CAPTURE: &str = r#"fun read(xs: List<Int>) {}
fun run(own xs: List<Int>) {
    val base: move () -> Unit = move { read(xs) }
    val outer: move () -> Unit = move { base() }
    val used = outer()
}"#;

#[test]
fn unit_recursively_drops_the_actual_owned_closure_capture() {
    let unit =
        UnitSource::analyze("recursive-capture-cleanup.ko", RECURSIVE_OWNED_CAPTURE).unwrap();
    unit.assert_frontend_clean();
    let (program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .expect("ordinary Unit recursive cleanup of a captured closure");
    crate::ssa::verify::verify_program(&program).unwrap();

    let module = program.module(entry.module()).unwrap();
    let run = module.function(entry).unwrap();
    let [EntityId::Value(xs)] = run.blocks[0].parameters.as_slice() else {
        panic!("the original List owner");
    };
    let formations = run
        .instructions
        .iter()
        .filter(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
        .collect::<Vec<_>>();
    let [inner, outer] = formations.as_slice() else {
        panic!("two actual concrete environments");
    };
    let Operation::ClosureConstruct {
        closure: inner_type,
        captures,
        ..
    } = &inner.operation
    else {
        unreachable!()
    };
    assert_eq!(captures, &[ClosureCaptureOperand::Owned(*xs)]);
    let [EntityId::Value(inner_owner)] = inner.results.as_slice() else {
        panic!("inner owner")
    };
    let Operation::ClosureConstruct {
        thunk, captures, ..
    } = &outer.operation
    else {
        unreachable!()
    };
    assert_eq!(captures, &[ClosureCaptureOperand::Owned(*inner_owner)]);
    let [EntityId::Value(outer_owner)] = outer.results.as_slice() else {
        panic!("outer owner")
    };
    assert_eq!(
        run.instructions
            .iter()
            .filter(
                |inst| matches!(inst.operation, Operation::Drop { owner } if owner == *outer_owner)
            )
            .count(),
        1
    );
    assert!(!run.instructions.iter().any(|inst|
        matches!(inst.operation, Operation::Drop { owner } if owner == *inner_owner || owner == *xs)));

    let thunk = module.function(*thunk).unwrap();
    let [EntityId::Loan(environment)] = thunk.blocks[0].parameters.as_slice() else {
        panic!("outer environment")
    };
    let field = thunk.instructions.iter().find(|inst|
        matches!(inst.operation, Operation::SharedFieldLoan { base, field: 0 } if base == *environment)).unwrap();
    let [EntityId::Loan(field)] = field.results.as_slice() else {
        panic!("actual child slot")
    };
    assert!(matches!(
        thunk.entity(EntityId::Loan(*field)).unwrap().ty,
        crate::ssa::model::EntityType::Loan { target, .. } if target == *inner_type
    ));
    let opened = thunk.instructions.iter().find(|inst|
        matches!(inst.operation, Operation::CallableViewOf { source } if source == *field)).unwrap();
    let [EntityId::Loan(view)] = opened.results.as_slice() else {
        panic!("borrowed view")
    };
    let invoke = thunk
        .instructions
        .iter()
        .find(|inst| {
            matches!(&inst.operation, Operation::CallableInvokeView { view: used, arguments }
            if used == view && arguments.is_empty())
        })
        .unwrap();
    let end = thunk
        .instructions
        .iter()
        .find(|inst| matches!(inst.operation, Operation::BorrowEnd { loan } if loan == *view))
        .unwrap();
    assert_eq!(invoke.block, end.block);
    assert!(opened.id.index() < invoke.id.index() && invoke.id.index() < end.id.index());

    let visible = RECURSIVE_OWNED_CAPTURE.replace(
        "fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs.size == 2) { println(\"child\") } }",
    );
    let executable = format!("{visible}\nfun entry(): Unit {{ run(listOf(1, 2)) }}");
    let llvm = crate::native_tests::boxed_enum_tests::lower_to_llvm(
        "recursive-capture-cleanup.ko",
        &executable,
    );
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"child\n");
}

#[test]
fn concrete_capture_needs_an_immutable_proven_initializer() {
    let text = RECURSIVE_OWNED_CAPTURE.replace("val base:", "var base:");
    let unit = UnitSource::analyze("recursive-capture-boundary.ko", &text).unwrap();
    unit.assert_frontend_clean();
    let error = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .err()
        .expect("this route must not infer an environment from a mutable callable");
    assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
    assert_eq!(
        error.span.and_then(|span| unit.sources().slice(span).ok()),
        Some("base")
    );
}

#[test]
fn branch_local_capture_may_be_called_before_but_not_after_scope_exit() {
    // Unit rejects the old cross-scope shape, but preserves cleanup order when
    // the shared closure stays inside the branch that owns its source.
    use crate::native_tests::boxed_enum_tests::unit_source::SourceRejectionKind;
    use lang_frontend::diagnostic::{DiagnosticDetail, Severity};
    let text = "fun read(xs: List<Int>) {}\nfun run(flag: Boolean) {\nval f: move () -> Unit = if (flag) {\nval xs = listOf(1)\nval g: () -> Unit = { read(xs) }\nmove { g() }\n} else move {}\nval used = f() }";
    let Err(rejected) = UnitSource::analyze("branch-local-capture.ko", text) else {
        panic!("a closure holding the branch-local loan must not leave its branch");
    };
    assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
    assert_eq!(
        rejected.report.stages,
        [("parse", 0), ("names", 0), ("types", 0), ("ownership", 1)]
    );
    let [(stage, diagnostic)] = rejected.report.diagnostics.as_slice() else {
        panic!("only the actual ownership error")
    };
    assert_eq!(*stage, "ownership");
    assert_eq!(diagnostic.severity(), Severity::Error);
    assert_eq!(diagnostic.code().to_string(), "L0135");
    let [DiagnosticDetail::Label(binding)] = diagnostic.details() else {
        panic!("actual branch-local binding")
    };
    let reference = diagnostic.primary_span();
    assert_eq!((reference.start(), reference.end()), (135, 137));
    assert_eq!((binding.span().start(), binding.span().end()), (93, 95));
    assert_eq!(rejected.sources.slice(reference), Ok("xs"));
    assert_eq!(rejected.sources.slice(binding.span()), Ok("xs"));

    let accepted = "fun read(xs: List<Int>) { if (xs.size == 1) { println(\"inside\") } }
fun run(flag: Boolean) { if (flag) { val xs = listOf(1)
val g: () -> Unit = { read(xs) }
val used = g() } }";
    let unit = UnitSource::analyze("branch-local-capture.ko", accepted).unwrap();
    unit.assert_frontend_clean();
    let (program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let formation = function
        .instructions
        .iter()
        .find(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
        .unwrap();
    let Operation::ClosureConstruct { captures, .. } = &formation.operation else {
        unreachable!()
    };
    let [ClosureCaptureOperand::Shared(loan)] = captures.as_slice() else {
        panic!("the actual shared capture")
    };
    let [EntityId::Value(closure)] = formation.results.as_slice() else {
        panic!("one concrete owner")
    };
    let begin = function
        .instructions
        .iter()
        .find(|inst| inst.results == [EntityId::Loan(*loan)])
        .unwrap();
    let Operation::BorrowBegin { place, .. } = begin.operation else {
        panic!("shared loan of the branch owner")
    };
    let root = function
        .instructions
        .iter()
        .find(|inst| inst.results == [EntityId::Place(place)])
        .unwrap();
    let Operation::RootPlace { owner } = root.operation else {
        panic!("original owned List")
    };
    let dropped_at = |value| {
        let drop = function
            .instructions
            .iter()
            .find(|inst| inst.operation == Operation::Drop { owner: value })
            .unwrap_or_else(|| panic!("{}", crate::ssa::render::render_program(&program)));
        (drop.block, drop.id.index())
    };
    let (closure_block, closure_drop) = dropped_at(*closure);
    let (owner_block, owner_drop) = dropped_at(owner);
    let invoke = function.instructions.iter().find(|inst| matches!(inst.operation, Operation::CallableInvoke { callable, .. } if callable == *closure)).unwrap();
    assert_eq!(invoke.block, closure_block);
    assert_eq!(closure_block, owner_block);
    assert!(invoke.id.index() < closure_drop && closure_drop < owner_drop);

    let executable = format!("{accepted}\nfun entry(): Unit {{ run(false); run(true) }}");
    let llvm = crate::native_tests::boxed_enum_tests::lower_to_llvm(
        "branch-local-capture.ko",
        &executable,
    );
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"inside\n");
}

const SIBLING_SHARED: &str = "fun read(xs: List<Int>) {}\nfun run() { val xs = listOf(1)\nval g: () -> Unit = { read(xs) }\nval h: () -> Unit = { read(xs) }\nval f: move () -> Unit = move { val first = g()\nval second = h() }\nval used = f() }";

#[test]
fn sibling_captures_release_both_loans_before_the_original_owner() {
    use crate::ssa::model::{EntityType, TerminatorKind};
    use crate::ssa::verify::{VerifyErrorKind, VerifyLocation};
    let unit = UnitSource::analyze("sibling-shared-capture.ko", SIBLING_SHARED).unwrap();
    unit.assert_frontend_clean();
    let (mut program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .expect("two scope-local shared closures held by one concrete owner");
    crate::ssa::verify::verify_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let run = module.function(entry).unwrap();
    let formations = run
        .instructions
        .iter()
        .filter(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
        .collect::<Vec<_>>();
    let [g, h, outer] = formations.as_slice() else {
        panic!("two separately formed borrowed closures and the owning outer");
    };
    let shared = |inst: &crate::ssa::model::Instruction| {
        let Operation::ClosureConstruct { captures, .. } = &inst.operation else {
            unreachable!()
        };
        let [ClosureCaptureOperand::Shared(loan)] = captures.as_slice() else {
            panic!("shared operand")
        };
        let [EntityId::Value(closure)] = inst.results.as_slice() else {
            panic!("closure owner")
        };
        let begin = run
            .instructions
            .iter()
            .find(|i| i.results == [EntityId::Loan(*loan)])
            .unwrap();
        let Operation::BorrowBegin { place, .. } = begin.operation else {
            panic!("actual loan")
        };
        let root = run
            .instructions
            .iter()
            .find(|i| i.results == [EntityId::Place(place)])
            .unwrap();
        let Operation::RootPlace { owner } = root.operation else {
            panic!("actual List owner")
        };
        (*loan, *closure, owner)
    };
    let (g_loan, g, backing) = shared(g);
    let (h_loan, h, same_backing) = shared(h);
    assert_ne!(g_loan, h_loan);
    assert_eq!(backing, same_backing);
    let Operation::ClosureConstruct {
        thunk, captures, ..
    } = &outer.operation
    else {
        unreachable!()
    };
    assert_eq!(
        captures,
        &[
            ClosureCaptureOperand::Owned(g),
            ClosureCaptureOperand::Owned(h)
        ]
    );
    let [EntityId::Value(wrapped)] = outer.results.as_slice() else {
        panic!("outer owner")
    };
    let drop_position = |owner| {
        let hits = run
            .instructions
            .iter()
            .filter(|i| i.operation == Operation::Drop { owner })
            .collect::<Vec<_>>();
        let [drop] = hits.as_slice() else {
            panic!("one exact drop for {owner:?}")
        };
        (drop.block, drop.id.index())
    };
    let owned_drop = drop_position(*wrapped);
    let source_drop = drop_position(backing);
    assert_eq!(owned_drop.0, source_drop.0);
    assert!(owned_drop.1 < source_drop.1);
    // The verified Drop of the outer transfers/releases both child loan sets.
    assert!(!run.instructions.iter().any(|i| matches!(i.operation,
        Operation::Drop { owner } if owner == g || owner == h)));

    let thunk_id = *thunk;
    let thunk = module.function(thunk_id).unwrap();
    let views = thunk
        .instructions
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::CallableInvokeView { view, .. } => Some((inst.id, view)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [(first, a), (second, b)] = views.as_slice() else {
        panic!("two actual view calls")
    };
    assert_ne!(a, b);
    assert!(first.index() < second.index());
    let entry_types = thunk.blocks[0]
        .parameters
        .iter()
        .map(|entity| thunk.entity(*entity).unwrap().ty)
        .collect();

    let visible = SIBLING_SHARED.replace(
        "fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs.size == 1) { println(\"read\") } }",
    );
    let executable = format!("{visible}\nfun entry(): Unit {{ run() }}");
    let llvm = crate::native_tests::boxed_enum_tests::lower_to_llvm(
        "sibling-shared-capture.ko",
        &executable,
    );
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"read\nread\n");

    // On the same concrete field types, a second reachable way to call the
    // thunk loses the authenticated closure formation proof.
    let module = &mut program.modules[entry.module().index()];
    let origin = crate::ssa::model::Origin::Source(
        unit.parsed()
            .ast()
            .expressions()
            .iter()
            .next()
            .unwrap()
            .1
            .span(),
    );
    let alternate = module
        .add_function("alternate_sibling_entry", vec![], origin.clone())
        .unwrap();
    let function = module.function_mut(alternate).unwrap();
    let block = function.add_block(entry_types, origin.clone()).unwrap();
    let arguments = function.block(block).unwrap().parameters.clone();
    function
        .append_instruction(
            block,
            Operation::DirectCall {
                callee: thunk_id,
                receiver: None,
                arguments,
            },
            Vec::<EntityType>::new(),
            origin.clone(),
        )
        .unwrap();
    function
        .set_terminator(block, TerminatorKind::Return { values: vec![] }, origin)
        .unwrap();
    let errors = crate::ssa::verify::verify_program(&program)
        .expect_err("bare direct call cannot use the closure caller's proof");
    for use_at in [*first, *second] {
        assert!(
            errors.errors.iter().any(
                |error| error.location == VerifyLocation::Instruction(use_at)
                    && error.kind
                        == VerifyErrorKind::OperationContract {
                            reason: "callable view requires proved current capture contents"
                        }
            ),
            "{errors:?}"
        );
    }
}

#[test]
fn selected_owned_callable_environment_survives_only_its_live_continuation() {
    use lang_frontend::ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, UnitDropPoint, UnitDropTarget,
    };
    for body in [
        "val f: move () -> Unit = move { read(xs) }\nif (flag) { return }\nval used = f()",
        "if (flag) { val f: move () -> Unit = move { read(xs) }\nval used = f() }",
    ] {
        let text = format!(
            "fun read(xs: List<Int>) {{}}\nfun run(flag: Boolean, own xs: List<Int>) {{ {body} }}"
        );
        let unit = UnitSource::analyze("continuation-capture.ko", &text).unwrap();
        unit.assert_frontend_clean();
        let [capture] = unit.ownership().captures() else {
            panic!("one actual environment: {body}");
        };
        assert_eq!(capture.mode(), ClosureCaptureMode::Owned);
        assert_eq!(capture.effect(), ClosureCaptureEffect::Move);
        let target = UnitDropTarget::Captured {
            closure: capture.lambda(),
            source: capture.source(),
        };
        assert_eq!(unit.sources().slice(capture.reference_span()), Ok("xs"));
        let drops = unit
            .ownership()
            .drops()
            .iter()
            .filter(|drop| drop.target() == target)
            .collect::<Vec<_>>();
        assert!(
            drops.iter().any(|drop| {
                let UnitDropPoint::CallReturn(call) = drop.point() else {
                    return false;
                };
                let node = unit
                    .parsed()
                    .ast()
                    .expressions()
                    .get(call.expression())
                    .unwrap();
                unit.sources().slice(node.span()) == Ok("f()")
            }),
            "the exact captured owner stays alive through the live call: {drops:?}"
        );
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap_or_else(|e| panic!("{body}: {e:?}"));
        let function = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|inst| {
                    matches!(&inst.operation, Operation::ClosureConstruct { captures, .. }
                if matches!(captures.as_slice(), [ClosureCaptureOperand::Owned(_)]))
                })
                .count(),
            1
        );
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|inst| {
                    matches!(
                        &inst.operation,
                        Operation::CallableInvoke { .. } | Operation::CallableInvokeView { .. }
                    )
                })
                .count(),
            1
        );
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();

        let visible = text.replace(
            "fun read(xs: List<Int>) {}",
            "fun read(xs: List<Int>) { if (xs.size == 1) { println(\"live\") } }",
        );
        let executable = format!(
            "{visible}\nfun entry(): Unit {{ run(true, listOf(1)); run(false, listOf(1)) }}"
        );
        let llvm = crate::native_tests::boxed_enum_tests::lower_to_llvm(
            "continuation-capture.ko",
            &executable,
        );
        let output =
            crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0, 1]);
        crate::native_tests::boxed_enum_tests::assert_success(&output, b"live\n");
    }
}

#[test]
fn nested_shared_capture_survives_an_intervening_loop_in_its_enclosing_thunk() {
    const SOURCE: &str = "fun read(xs: List<Int>) {}\nfun run() { val xs = listOf(1)\nval outer: move () -> Unit = move { val f: () -> Unit = { read(xs) }\nfor (_ in listOf(1)) {}\nval used = f() }\nval used = outer() }";
    let unit = UnitSource::analyze("capture-through-loop.ko", SOURCE).unwrap();
    unit.assert_frontend_clean();
    assert_eq!(unit.ownership().iterations().len(), 1);
    let (program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .expect("original nested capture survives the loop");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let run = module.function(entry).unwrap();
    let outer = run
        .instructions
        .iter()
        .find_map(|inst| match &inst.operation {
            Operation::ClosureConstruct {
                thunk, captures, ..
            } if matches!(captures.as_slice(), [ClosureCaptureOperand::Owned(_)]) => {
                module.function(*thunk)
            }
            _ => None,
        })
        .unwrap();
    let [EntityId::Loan(environment)] = outer.blocks[0].parameters.as_slice() else {
        panic!("enclosing thunk borrows its environment");
    };
    let field = outer
        .instructions
        .iter()
        .find_map(
            |inst| match (inst.operation.clone(), inst.results.as_slice()) {
                (Operation::SharedFieldLoan { base, field: 0 }, [EntityId::Loan(field)])
                    if base == *environment =>
                {
                    Some(*field)
                }
                _ => None,
            },
        )
        .unwrap();
    let formation = outer
        .instructions
        .iter()
        .find(|inst| {
            let Operation::ClosureConstruct { captures, .. } = &inst.operation else {
                return false;
            };
            let [ClosureCaptureOperand::Shared(captured)] = captures.as_slice() else {
                return false;
            };
            outer.instructions.iter().any(|loan| {
                loan.results == [EntityId::Loan(*captured)]
                    && loan.operation == Operation::SharedReborrow { source: field }
            })
        })
        .expect("inner closure uses the actual outer owner's loan");
    let invoke = outer
        .instructions
        .iter()
        .find(|inst| {
            matches!(
                inst.operation,
                Operation::CallableInvoke { .. } | Operation::CallableInvokeView { .. }
            )
        })
        .unwrap();
    assert_ne!(
        invoke.block, formation.block,
        "the original loop separates formation and invocation"
    );

    let text = SOURCE
        .replace(
            "fun read(xs: List<Int>) {}",
            "fun read(xs: List<Int>) { if (xs.size == 2) { println(\"outer\") } }",
        )
        .replacen("listOf(1)", "listOf(1, 2)", 1);
    let executable = format!("{text}\nfun entry(): Unit {{ run() }}");
    let llvm = crate::native_tests::boxed_enum_tests::lower_to_llvm(
        "capture-through-loop.ko",
        &executable,
    );
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[1, 0]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"outer\n");
}

#[test]
fn nested_iteration_element_capture_survives_inner_loop() {
    use crate::ssa::model::LoanKind;
    use crate::ssa::model::TerminatorKind;

    const SOURCE: &str = "fun read(n: Int) {}\nfun run(xs: List<Int>, flags: List<Int>) { for (n in xs) {\nval g: () -> Unit = { read(n) }\nval f: move () -> Unit = move { g() }\nfor (_ in flags) {}\nval used = f()\nbreak } }";
    let unit = UnitSource::analyze("nested-iteration-element.ko", SOURCE).unwrap();
    unit.assert_frontend_clean();
    assert_eq!(unit.ownership().iterations().len(), 2);
    let (program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .expect("the exact source must carry the nested element borrow through the inner loop");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let run = module.function(entry).unwrap();
    let constructions = run
        .instructions
        .iter()
        .filter(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
        .collect::<Vec<_>>();
    let [inner, outer] = constructions.as_slice() else {
        panic!("expected the two source closures");
    };
    let Operation::ClosureConstruct { captures, .. } = &inner.operation else {
        unreachable!();
    };
    let [ClosureCaptureOperand::Shared(capture)] = captures.as_slice() else {
        panic!("inner closure must borrow the actual iteration element");
    };
    let element_loan = run
        .instructions
        .iter()
        .find_map(
            |inst| match (inst.operation.clone(), inst.results.as_slice()) {
                (Operation::SharedReborrow { source }, [EntityId::Loan(loan)])
                    if loan == capture =>
                {
                    Some(source)
                }
                _ => None,
            },
        )
        .unwrap();
    let place = run
        .instructions
        .iter()
        .find_map(
            |inst| match (inst.operation.clone(), inst.results.as_slice()) {
                (
                    Operation::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    },
                    [EntityId::Loan(loan)],
                ) if *loan == element_loan => Some(place),
                _ => None,
            },
        )
        .unwrap();
    assert!(run.instructions.iter().any(|inst| {
        inst.block == inner.block
            && inst.results == [EntityId::Place(place)]
            && matches!(inst.operation, Operation::ContainerElementPlace { .. })
    }));
    let Operation::ClosureConstruct {
        captures, thunk, ..
    } = &outer.operation
    else {
        unreachable!();
    };
    let [EntityId::Value(inner_owner)] = inner.results.as_slice() else {
        panic!("expected a concrete inner owner");
    };
    assert_eq!(captures, &[ClosureCaptureOperand::Owned(*inner_owner)]);
    let thunk = module.function(*thunk).unwrap();
    assert!(
        thunk
            .instructions
            .iter()
            .any(|inst| { matches!(inst.operation, Operation::CallableInvokeView { .. }) })
    );
    let (invoke, carried_owner) = run
        .instructions
        .iter()
        .find_map(|inst| match inst.operation {
            Operation::CallableInvoke { callable, .. } => Some((inst, callable)),
            _ => None,
        })
        .unwrap();
    assert_ne!(invoke.block, outer.block);
    let [EntityId::Value(outer_owner)] = outer.results.as_slice() else {
        panic!("expected a concrete outer owner");
    };
    let terminator = |id| &run.block(id).unwrap().terminator.as_ref().unwrap().kind;
    let TerminatorKind::Branch(entry_edge) = terminator(outer.block) else {
        panic!("formation must lead into the inner loop header");
    };
    let position = |entity| {
        entry_edge
            .arguments
            .iter()
            .position(|arg| *arg == entity)
            .unwrap()
    };
    let element_slot = position(EntityId::Loan(element_loan));
    let owner_slot = position(EntityId::Value(*outer_owner));
    let header = run.block(entry_edge.target).unwrap();
    let TerminatorKind::Conditional {
        when_true: body_edge,
        when_false: exhaustion,
        ..
    } = terminator(header.id)
    else {
        panic!("the header must choose another iteration or exhaustion");
    };
    // Each edge must carry the original element loan and the enclosing owner
    // together, not just two unrelated same-typed values.
    let pair = |values: &[EntityId]| [values[element_slot], values[owner_slot]];
    assert_eq!(pair(&body_edge.arguments), pair(&header.parameters));
    assert_eq!(pair(&exhaustion.arguments), pair(&header.parameters));
    assert_eq!(exhaustion.target, invoke.block);
    let body = run.block(body_edge.target).unwrap();
    let TerminatorKind::Branch(back_edge) = terminator(body.id) else {
        panic!("the inner loop body must lead back to the header");
    };
    assert_eq!(back_edge.target, header.id);
    assert_eq!(pair(&back_edge.arguments), pair(&body.parameters));
    let [
        EntityId::Loan(carried_element),
        EntityId::Value(exhausted_owner),
    ] = pair(&run.block(exhaustion.target).unwrap().parameters)
    else {
        panic!("exhaustion must deliver the element and its enclosing owner");
    };
    assert_eq!(exhausted_owner, carried_owner);
    let after_call = run
        .instructions
        .iter()
        .filter(|inst| inst.block == invoke.block && inst.id.index() > invoke.id.index())
        .map(|inst| &inst.operation)
        .collect::<Vec<_>>();
    assert!(
        matches!(
            after_call.as_slice(),
            [Operation::Drop { owner }, Operation::BorrowEnd { loan }, Operation::BorrowEnd { .. }]
                if *owner == carried_owner && *loan == carried_element
        ),
        "the exact captured environment must drop before the current element"
    );

    let visible = SOURCE.replace(
        "fun read(n: Int) {}",
        "fun read(n: Int) { if (n == 7) { println(\"seven\") } else { println(\"other\") } }",
    );
    let executable = format!(
        "{visible}\nfun entry(): Unit {{ run(listOf(7, 9), listOf(1, 2)); run(listOf(9, 7), listOf<Int>()) }}"
    );
    let llvm = crate::native_tests::boxed_enum_tests::lower_to_llvm(
        "nested-iteration-element.ko",
        &executable,
    );
    let output = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 3);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"seven\nother\n");
}

#[test]
fn mutable_iteration_capture_distinguishes_layout_and_slot_transport() {
    let original = "fun read(n: Int) {}\nfun run(xs: List<Int>) { var f: move () -> Unit = move {}\nfor (n in xs) { var g: () -> Unit = { read(n) }\nf = (move { g() })\nval used = f()\nbreak } }";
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
        ("original", original, Some("n")),
        ("immutable-g", &immutable_g, Some("n")),
        ("immutable-f", &immutable_f, None),
        ("both-local-immutable", &local, None),
        ("conditional-layout", branch, Some("g")),
    ] {
        let unit = UnitSource::analyze("mutable-iteration-capture.ko", text).unwrap();
        unit.assert_frontend_clean();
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

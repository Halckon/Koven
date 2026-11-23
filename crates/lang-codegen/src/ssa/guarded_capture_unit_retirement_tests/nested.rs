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

//! Concrete Unit witnesses for leaf values carried across sequential loop edges.
use super::{ClosureCaptureOperand, EntityId, Operation, SymbolKind, UnitSource};
use crate::ssa::model::TerminatorKind;

#[test]
fn scalar_capture_remains_inside_the_carried_environment() {
    const SOURCE: &str = "fun read(n: Int) {}\nfun run(flags: List<Int>) { val n = 1\nvar f: () -> Unit = { read(n) }\nfor (_ in flags) {}\nval used = f() }";
    let unit = UnitSource::analyze("scalar-capture-phi.ko", SOURCE).unwrap();
    unit.assert_frontend_clean();
    let (program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .expect("original scalar capture must survive the loop");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let run = module.function(entry).unwrap();
    let (formed, thunk, loan) = run
        .instructions
        .iter()
        .find_map(|inst| {
            if let Operation::ClosureConstruct {
                thunk, captures, ..
            } = &inst.operation
                && let [ClosureCaptureOperand::Shared(loan)] = captures.as_slice()
            {
                Some((inst, *thunk, *loan))
            } else {
                None
            }
        })
        .unwrap();
    let [owner @ EntityId::Value(_)] = formed.results.as_slice() else {
        panic!("one concrete environment");
    };
    let scalar = run
        .instructions
        .iter()
        .find_map(|inst| {
            (unit.sources().slice(inst.origin.span()) == Ok("1")
                && matches!(inst.operation, Operation::Constant { .. }))
            .then(|| inst.results[0])
        })
        .unwrap();
    let loan_place = run
        .instructions
        .iter()
        .find_map(|inst| {
            if inst.results == [EntityId::Loan(loan)]
                && let Operation::BorrowBegin { place, .. } = inst.operation
            {
                Some(place)
            } else {
                None
            }
        })
        .unwrap();
    assert!(run.instructions.iter().any(|inst| {
        inst.results == [EntityId::Place(loan_place)]
            && matches!(inst.operation, Operation::RootPlace { owner } if EntityId::Value(owner) == scalar)
    }));

    let term = |block| &run.block(block).unwrap().terminator.as_ref().unwrap().kind;
    let TerminatorKind::Branch(entry_edge) = term(formed.block) else {
        panic!("loop entry")
    };
    let slot = entry_edge
        .arguments
        .iter()
        .position(|arg| arg == owner)
        .unwrap();
    assert!(!entry_edge.arguments.contains(&scalar));
    assert!(!entry_edge.arguments.contains(&EntityId::Loan(loan)));
    let header = run.block(entry_edge.target).unwrap();
    let TerminatorKind::Conditional {
        when_true: body_edge,
        when_false: exit_edge,
        ..
    } = term(header.id)
    else {
        panic!("loop header")
    };
    assert_eq!(body_edge.arguments[slot], header.parameters[slot]);
    assert_eq!(exit_edge.arguments[slot], header.parameters[slot]);
    let body = run.block(body_edge.target).unwrap();
    let TerminatorKind::Branch(backedge) = term(body.id) else {
        panic!("loop backedge")
    };
    assert_eq!(backedge.target, header.id);
    assert_eq!(backedge.arguments[slot], body.parameters[slot]);
    let exit = run.block(exit_edge.target).unwrap();
    let carried = exit.parameters[slot];
    let exit_instructions = run
        .instructions
        .iter()
        .filter(|inst| inst.block == exit.id)
        .map(|inst| &inst.operation)
        .collect::<Vec<_>>();
    assert!(matches!(
        exit_instructions.as_slice(),
        [Operation::BorrowEnd { .. }, Operation::CallableInvoke { callable, .. }, Operation::Drop { owner }]
            if EntityId::Value(*callable) == carried && EntityId::Value(*owner) == carried
    ));
    assert!(
        module
            .function(thunk)
            .unwrap()
            .instructions
            .iter()
            .any(|inst| { matches!(inst.operation, Operation::SharedReferenceFollow { .. }) })
    );

    let visible = SOURCE.replace(
        "fun read(n: Int) {}",
        "fun read(n: Int) { if (n == 1) { println(\"captured\") } }",
    );
    let executable =
        format!("{visible}\nfun entry(): Unit {{ run(listOf<Int>()); run(listOf(7, 9)) }}");
    let llvm =
        crate::native_tests::boxed_enum_tests::lower_to_llvm("scalar-capture-phi.ko", &executable);
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"captured\ncaptured\n");
}

#[test]
fn loop_exhaustion_drops_the_carried_owner_without_forwarding_it() {
    const SOURCE: &str = "fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, flags: List<Boolean>) {
            for (_ in flags) { val used = read(xs) }
        }";
    let unit = UnitSource::analyze("loop-owner-exhaustion.ko", SOURCE).unwrap();
    unit.assert_frontend_clean();
    let (program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();

    let module = program.module(entry.module()).unwrap();
    let run = module.function(entry).unwrap();
    let entry = &run.blocks[0];
    let [owner @ EntityId::Value(_), EntityId::Loan(_)] = entry.parameters.as_slice() else {
        panic!("the actual owned xs and borrowed flags");
    };
    let term = |id| &run.block(id).unwrap().terminator.as_ref().unwrap().kind;
    let TerminatorKind::Branch(entry_edge) = term(entry.id) else {
        panic!("loop entry")
    };
    let slot = entry_edge
        .arguments
        .iter()
        .position(|arg| arg == owner)
        .unwrap();
    let header = run.block(entry_edge.target).unwrap();
    let TerminatorKind::Conditional {
        when_true: body_edge,
        when_false: exhausted,
        ..
    } = term(header.id)
    else {
        panic!("loop header")
    };
    assert_eq!(body_edge.arguments[slot], header.parameters[slot]);
    assert_eq!(exhausted.arguments[slot], header.parameters[slot]);
    let body = run.block(body_edge.target).unwrap();
    let TerminatorKind::Branch(backedge) = term(body.id) else {
        panic!("loop backedge")
    };
    assert_eq!(backedge.target, header.id);
    assert_eq!(backedge.arguments[slot], body.parameters[slot]);

    let exit = run.block(exhausted.target).unwrap();
    let [drop] = run
        .instructions
        .iter()
        .filter(|inst| matches!(inst.operation, Operation::Drop { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual owner cleanup")
    };
    assert_eq!(drop.block, exit.id);
    assert!(
        matches!(drop.operation, Operation::Drop { owner } if EntityId::Value(owner) == exit.parameters[slot])
    );
    assert!(matches!(term(exit.id), TerminatorKind::Return { values } if values.is_empty()));

    let visible = SOURCE.replace(
        "fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs.size == 2) { println(\"retained\") } }",
    );
    let executable = format!(
        "{visible}\nfun entry(): Unit {{ run(listOf(1), listOf<Boolean>()); run(listOf(7, 9), listOf(true, false)) }}"
    );
    let llvm = crate::native_tests::boxed_enum_tests::lower_to_llvm(
        "loop-owner-exhaustion.ko",
        &executable,
    );
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0, 1, 2]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"retained\nretained\n");
}

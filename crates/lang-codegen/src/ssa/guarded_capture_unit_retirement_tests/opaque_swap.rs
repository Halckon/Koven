//! The old two-owner loop, proven using actual affine SSA edge columns.
use super::{SymbolKind, UnitSource};
use crate::ssa::model::{
    EntityId, EntityType, FunctionId, Operation, Program, SsaTypeKind, TerminatorKind,
};

const WORKER: &str =
    "fun run(own first: move () -> Unit, own second: move () -> Unit, flags: List<Boolean>) {
            var f = first
            var g = second
            for (_ in flags) {
                val saved = f
                block { f = g }
                block { g = saved }
            }
            val a = f()
            val b = g()
        }";
const CALLERS: &str = r#"
fun exercise(own left: String, own right: String, own extra: String, flags: List<Boolean>): Unit {
    val first: move () -> Unit = move { println(left) }
    val second: move () -> Unit = move { println(right); println(extra) }
    run(first, second, flags)
}
fun main() {
    exercise("A-first".clone(), "A-second".clone(), "A-extra".clone(), listOf<Boolean>())
    exercise("B-first".clone(), "B-second".clone(), "B-extra".clone(), listOf(true))
    exercise("C-first".clone(), "C-second".clone(), "C-extra".clone(), listOf(true, false))
}"#;

fn lower() -> (UnitSource, Program, FunctionId, FunctionId) {
    let source = format!("{WORKER}{CALLERS}");
    let unit = UnitSource::analyze("opaque-swap.ko", &source).unwrap();
    let run = unit.declaration("run", SymbolKind::Function);
    assert_eq!(unit.sources().slice(unit.declaration_span(run)), Ok(WORKER));
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(main));
    let (program, main) = lowered.expect("ordinary validated Unit");
    let module = program.module(main.module()).unwrap();
    let [worker] = module
        .functions
        .iter()
        .filter(|f| f.name.contains(".run.d"))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one unspecialized source worker");
    };
    assert!(routes.contains(&worker.name), "{routes:?}");
    let worker = worker.id;
    (unit, program, main, worker)
}

#[test]
fn ordinary_opaque_swap_carries_both_original_owners_on_every_edge() {
    let (unit, program, main, worker_id) = lower();
    crate::ssa::verify::verify_program(&program).unwrap();
    let module = program.module(main.module()).unwrap();
    let worker = module.function(worker_id).unwrap();
    let [entry, header, body, done] = worker.blocks.as_slice() else {
        panic!("actual provider entry, header, body and exhaustion");
    };
    let is_carrier = |id| {
        matches!(
            module.type_kind(worker.entity(id).unwrap().ty.semantic_type()),
            Some(SsaTypeKind::ScopedOwningCallable)
        )
    };
    let columns = |parameters: &[EntityId]| {
        parameters
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(index, id)| is_carrier(id).then_some(index))
            .collect::<Vec<_>>()
    };
    let at = |arguments: &[EntityId], indices: &[usize]| {
        indices.iter().map(|&i| arguments[i]).collect::<Vec<_>>()
    };
    let [first, second, flags @ EntityId::Loan(_)] = entry.parameters.as_slice() else {
        panic!("two opaque owned formals and borrowed flags");
    };
    assert!(is_carrier(*first) && is_carrier(*second));
    assert_ne!(first, second);
    let header_columns = columns(&header.parameters);
    let body_columns = columns(&body.parameters);
    let exit_columns = columns(&done.parameters);
    for indices in [&header_columns, &body_columns, &exit_columns] {
        assert_eq!(indices.len(), 2);
    }
    let TerminatorKind::Branch(initial) = &entry.terminator.as_ref().unwrap().kind else {
        panic!("initial edge");
    };
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &header.terminator.as_ref().unwrap().kind
    else {
        panic!("actual iteration");
    };
    let TerminatorKind::Branch(backedge) = &body.terminator.as_ref().unwrap().kind else {
        panic!("real backedge");
    };
    assert_eq!(
        (
            initial.target,
            when_true.target,
            when_false.target,
            backedge.target
        ),
        (header.id, body.id, done.id, header.id)
    );
    let header_pair = at(&header.parameters, &header_columns);
    let body_pair = at(&body.parameters, &body_columns);
    let exit_pair = at(&done.parameters, &exit_columns);
    assert_eq!(at(&initial.arguments, &header_columns), [*first, *second]);
    assert_eq!(at(&when_true.arguments, &body_columns), header_pair);
    assert_eq!(at(&when_false.arguments, &exit_columns), header_pair);
    assert_eq!(
        at(&backedge.arguments, &header_columns),
        [body_pair[1], body_pair[0]],
        "the actual recurrence swaps, not just carries, both columns"
    );

    let [provider] = worker
        .instructions
        .iter()
        .filter_map(|i| match i.operation {
            Operation::SharedReborrow { source } if EntityId::Loan(source) == *flags => {
                i.results.first().copied()
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("dedicated actual flags provider loan");
    };
    assert!(
        worker.instructions.iter().any(
            |i| matches!(i.operation, Operation::ContainerLength { owner } if owner == provider)
        )
    );
    let transported = |edge_arguments: &[EntityId], parameters: &[EntityId], incoming| {
        let [index] = edge_arguments
            .iter()
            .enumerate()
            .filter_map(|(i, value)| (*value == incoming).then_some(i))
            .collect::<Vec<_>>()[..]
        else {
            panic!("the same provider is delivered exactly once");
        };
        parameters[index]
    };
    let header_provider = transported(&initial.arguments, &header.parameters, provider);
    let exit_provider = transported(&when_false.arguments, &done.parameters, header_provider);
    // Lexical evaluation orders the carried provider End, then each consume.
    let mut events = Vec::new();
    for i in &worker.instructions {
        match i.operation {
            Operation::BorrowEnd { loan } if EntityId::Loan(loan) == exit_provider => {
                assert_eq!(i.block, done.id);
                events.push(("provider end", exit_provider));
            }
            Operation::CallableInvoke { callable, .. } => {
                assert_eq!(i.block, done.id);
                let spelling = unit.sources().slice(i.origin.span()).unwrap();
                events.push((spelling, EntityId::Value(callable)));
            }
            Operation::Drop { owner } => {
                assert_eq!(i.block, done.id, "no owner dropped on any loop edge");
                events.push(("Drop", EntityId::Value(owner)));
            }
            _ => {}
        }
    }
    assert_eq!(
        events,
        [
            ("provider end", exit_provider),
            ("f()", exit_pair[0]),
            ("Drop", exit_pair[0]),
            ("g()", exit_pair[1]),
            ("Drop", exit_pair[1])
        ]
    );

    let [caller_call] = module
        .functions
        .iter()
        .flat_map(|f| &f.instructions)
        .filter(
            |i| matches!(i.operation, Operation::DirectCall { callee, .. } if callee == worker_id),
        )
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual static call site to the same worker");
    };
    let Operation::DirectCall { arguments, .. } = &caller_call.operation else {
        unreachable!()
    };
    assert!(
        matches!(arguments.as_slice(), [EntityId::Value(a), EntityId::Value(b), EntityId::Loan(_)] if a != b)
    );

    let llvm = crate::llvm::render_verified_program_with_entry(&program, main).unwrap();
    #[cfg(target_os = "macos")]
    {
        use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations};
        let output = run_counted_allocations(&llvm, 11); // nine captured String buffers plus two nonempty flags buffers.
        assert_success(
            &output,
            b"A-first\nA-second\nA-extra\nB-second\nB-extra\nB-first\nC-first\nC-second\nC-extra\n",
        );
    }
    #[cfg(not(target_os = "macos"))]
    assert!(!llvm.is_empty());
}

#[test]
fn ordinary_opaque_swap_rejects_two_copies_of_the_same_backedge_owner() {
    use crate::ssa::verify::{
        VerifyErrorKind, VerifyLocation, scoped_owning_callable::verify_scopes, verify_dominance,
        verify_function_structure,
    };
    let (_, mut program, main, worker_id) = lower();
    let module = program.module_mut(main.module()).unwrap();
    let owner_type = module.scoped_owning_callable_type().unwrap();
    let mut prior = Vec::new();
    verify_scopes(module, &mut prior);
    assert!(prior.is_empty(), "{prior:?}");
    let worker = module.function(worker_id).unwrap();
    let [_, header, body, _] = worker.blocks.as_slice() else {
        panic!("ordinary loop");
    };
    let [first, second] = header
        .parameters
        .iter()
        .enumerate()
        .filter_map(|(index, id)| {
            (worker.entity(*id).unwrap().ty == EntityType::Value(owner_type)).then_some(index)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("two real affine columns");
    };
    let body = body.id;
    let header = header.id;
    let worker = module.function_mut(worker_id).unwrap();
    let term = &mut worker.blocks[body.index()]
        .terminator
        .as_mut()
        .unwrap()
        .kind;
    let TerminatorKind::Branch(backedge) = term else {
        panic!("real backedge");
    };
    assert_eq!(backedge.target, header);
    assert_ne!(backedge.arguments[first], backedge.arguments[second]);
    backedge.arguments[second] = backedge.arguments[first];

    let worker = module.function(worker_id).unwrap();
    let mut structural = Vec::new();
    verify_function_structure(module, worker, &mut structural);
    verify_dominance(worker, &mut structural);
    assert!(
        structural.is_empty(),
        "the duplicate still has the right type and dominates: {structural:?}"
    );
    let mut scoped = Vec::new();
    verify_scopes(module, &mut scoped);
    let [error] = scoped.as_slice() else {
        panic!("one actual scoped verifier failure: {scoped:?}");
    };
    assert_eq!(error.location, VerifyLocation::Function(worker_id));
    assert_eq!(
        error.kind,
        VerifyErrorKind::OperationContract {
            reason: "scoped owning callable cannot escape its sealed pack or direct worker",
        }
    );
}

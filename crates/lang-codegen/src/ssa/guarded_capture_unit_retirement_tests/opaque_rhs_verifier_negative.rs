//! Reject same-typed substitution after ordinary RHS lowering.
use super::{EntityId, Operation, SymbolKind, UnitSource};
use crate::ssa::{
    model::TerminatorKind,
    verify::{
        VerifyErrorKind, VerifyLocation, scoped_owning_callable::verify_scopes, verify_dominance,
        verify_function_structure,
    },
};

#[test]
fn ordinary_opaque_rhs_rejects_returning_the_disposed_incoming_carrier_to_the_join() {
    const WORKER: &str = "fun run(own xs: List<Int>, own cb: move () -> Unit, flag: Boolean) { val f: move () -> Unit = if (flag) (move { read(xs) }) else cb
val used = f() }";
    let source = format!(
        "fun read(xs: List<Int>) {{}}\n{WORKER}\n{}",
        r#"fun main(): Unit {
    val xs = listOf(9)
    val text = "incoming".clone()
    val callback: move () -> Unit = move { println(text) }
    run(xs, callback, true)
}"#
    );
    let unit = UnitSource::analyze("opaque-rhs-wrong-edge.ko", &source).unwrap();
    unit.assert_frontend_clean();
    let run = unit.declaration("run", SymbolKind::Function);
    assert_eq!(unit.sources().slice(unit.declaration_span(run)), Ok(WORKER));
    let main = unit.declaration("main", SymbolKind::Function);
    let (mut program, entry) = unit.lower_entry(main).expect("ordinary original RHS");
    crate::ssa::verify::verify_program(&program).unwrap();
    let module = program.module_mut(entry.module()).unwrap();
    let workers = module
        .functions
        .iter()
        .filter(|f| f.name.contains(".run.d"))
        .collect::<Vec<_>>();
    let [worker] = workers.as_slice() else {
        panic!("one real worker");
    };
    let worker_id = worker.id;
    let preheader = &worker.blocks[0];
    let incoming = preheader.parameters[1];
    let TerminatorKind::Conditional { when_true, .. } =
        &preheader.terminator.as_ref().unwrap().kind
    else {
        panic!("the real runtime If");
    };
    let arm = worker.block(when_true.target).unwrap();
    let arm_id = arm.id;
    let incoming_slot = when_true
        .arguments
        .iter()
        .position(|arg| *arg == incoming)
        .unwrap();
    let actual_incoming = arm.parameters[incoming_slot];
    assert!(arm.instructions.iter().any(|id| matches!(
        worker.instruction(*id).unwrap().operation,
        Operation::Drop { owner } if EntityId::Value(owner) == actual_incoming
    )));
    let local_packs = arm
        .instructions
        .iter()
        .filter_map(|id| {
            let inst = worker.instruction(*id).unwrap();
            matches!(inst.operation, Operation::PackScopedOwningCallable { .. }).then_some(inst)
        })
        .collect::<Vec<_>>();
    let [pack] = local_packs.as_slice() else {
        panic!("one actual true-arm pack");
    };
    let [actual_local] = pack.results.as_slice() else {
        panic!("one sealed carrier");
    };
    assert_ne!(*actual_local, actual_incoming);
    assert_eq!(
        worker.entity(*actual_local).unwrap().ty,
        worker.entity(actual_incoming).unwrap().ty
    );
    let TerminatorKind::Branch(join_edge) = &arm.terminator.as_ref().unwrap().kind else {
        panic!("the real true predecessor");
    };
    let slot = join_edge
        .arguments
        .iter()
        .position(|arg| arg == actual_local)
        .unwrap();
    let target = join_edge.target;
    let worker = module.function_mut(worker_id).unwrap();
    let term = &mut worker.blocks[arm_id.index()]
        .terminator
        .as_mut()
        .unwrap()
        .kind;
    let TerminatorKind::Branch(edge) = term else {
        unreachable!();
    };
    assert_eq!(edge.target, target);
    edge.arguments[slot] = actual_incoming;

    let worker = module.function(worker_id).unwrap();
    let mut structural = Vec::new();
    verify_function_structure(module, worker, &mut structural);
    verify_dominance(worker, &mut structural);
    assert!(
        structural.is_empty(),
        "unchanged valid CFG/type/dominance: {structural:?}"
    );
    let mut scoped = Vec::new();
    verify_scopes(module, &mut scoped);
    let [error] = scoped.as_slice() else {
        panic!("one actual scoped failure: {scoped:?}");
    };
    assert_eq!(error.location, VerifyLocation::Function(worker_id));
    assert_eq!(
        error.kind,
        VerifyErrorKind::OperationContract {
            reason: "scoped owning callable cannot escape its sealed pack or direct worker",
        }
    );
}

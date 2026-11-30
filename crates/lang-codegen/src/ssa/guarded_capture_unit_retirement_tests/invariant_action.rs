//! Original opaque invariant loop, verified through its ordinary executable caller.
use super::{SymbolKind, UnitSource};
use crate::ssa::model::{
    BlockId, Edge, EntityId, EntityType, Function, LoanKind, Operation, SsaTypeKind, TerminatorKind,
};
use std::collections::BTreeSet;

// Keep these 150 bytes identical to the legacy phi-layout witness.
const WORKER: &str = "fun run(own action: move () -> Unit, flags: List<Boolean>) {
            for (_ in flags) { val marker = 1 }
            val used = action()
        }";
const CALLERS: &str = r#"
fun choose(flag: Boolean, flags: List<Boolean>): Unit {
    if (flag) {
        val first = "left".clone()
        val left: move () -> Unit = move { println(first) }
        run(left, flags)
    } else {
        val second = "right".clone()
        val third = "extra".clone()
        val right: move () -> Unit = move { println(second); println(third) }
        run(right, flags)
    }
}
fun main() {
    val empty = listOf<Boolean>()
    val many = listOf(true, false)
    choose(true, empty)
    choose(false, many)
}"#;

fn edges(function: &Function) -> impl Iterator<Item = (BlockId, &Edge)> {
    function.blocks.iter().flat_map(|block| {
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
        edges
            .into_iter()
            .flatten()
            .map(move |edge| (block.id, edge))
    })
}

fn reaches(function: &Function, start: BlockId, target: BlockId) -> bool {
    let mut pending = vec![start];
    let mut visited = BTreeSet::new();
    while let Some(block) = pending.pop() {
        if block == target {
            return true;
        }
        if visited.insert(block) {
            pending.extend(
                function
                    .block(block)
                    .unwrap()
                    .terminator
                    .as_ref()
                    .unwrap()
                    .kind
                    .targets(),
            );
        }
    }
    false
}

/// Follow actual phi operands, including the self edge, until the unique real
/// definition is reached. Shared reborrows are followed only for provider identity.
fn from_entry(function: &Function, incoming: EntityId, entry: EntityId, reborrow: bool) -> bool {
    let mut pending = vec![incoming];
    let mut visited = BTreeSet::new();
    let mut roots = BTreeSet::new();
    while let Some(value) = pending.pop() {
        if !visited.insert(value) {
            continue;
        }
        if let Some((block, index)) = function.blocks.iter().find_map(|block| {
            block
                .parameters
                .iter()
                .position(|parameter| *parameter == value)
                .map(|index| (block.id, index))
        }) && Some(block) != function.entry_block()
        {
            pending.extend(
                edges(function)
                    .filter(|(_, edge)| edge.target == block)
                    .map(|(_, edge)| edge.arguments[index]),
            );
        } else if reborrow
            && let Some(source) =
                function
                    .instructions
                    .iter()
                    .find_map(|inst| match inst.operation {
                        Operation::SharedReborrow { source }
                            if inst.results.as_slice() == [value] =>
                        {
                            Some(EntityId::Loan(source))
                        }
                        _ => None,
                    })
        {
            pending.push(source);
        } else {
            roots.insert(value);
        }
    }
    roots == BTreeSet::from([entry])
}

#[test]
fn ordinary_invariant_opaque_action_carries_one_original_owner_across_the_real_header() {
    let source = format!("{WORKER}{CALLERS}");
    let unit = UnitSource::analyze("invariant-action.ko", &source).unwrap();
    let declaration = unit.declaration("main", SymbolKind::Function);
    let (result, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(declaration));
    let (program, entry) = result.expect("the original source through ordinary Unit");
    crate::ssa::verify::verify_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let [worker] = module
        .functions
        .iter()
        .filter(|f| f.name.contains(".run.d"))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual unspecialized worker");
    };
    assert!(routes.contains(&worker.name), "{routes:?}");
    let worker_entry = worker.entry_block().unwrap();
    let [action @ EntityId::Value(_), flags @ EntityId::Loan(_)] =
        worker.block(worker_entry).unwrap().parameters.as_slice()
    else {
        panic!("affine action and caller-owned borrowed flags");
    };
    assert!(matches!(
        module.type_kind(worker.entity(*action).unwrap().ty.semantic_type()),
        Some(SsaTypeKind::ScopedOwningCallable)
    ));
    assert!(matches!(
        worker.entity(*flags).unwrap().ty,
        EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        }
    ));

    let [header] = worker
        .blocks
        .iter()
        .filter(|b| {
            matches!(&b.terminator.as_ref().unwrap().kind,
            TerminatorKind::Conditional { when_true, when_false, .. }
            if reaches(worker, when_true.target, b.id) && !reaches(worker, when_false.target, b.id))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual finite loop header");
    };
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &header.terminator.as_ref().unwrap().kind
    else {
        unreachable!()
    };
    let carrier = |id| {
        matches!(
            module.type_kind(worker.entity(id).unwrap().ty.semantic_type()),
            Some(SsaTypeKind::ScopedOwningCallable)
        )
    };
    let [(column, header_owner)] = header
        .parameters
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, id)| carrier(*id))
        .collect::<Vec<_>>()[..]
    else {
        panic!("exactly one real affine header parameter");
    };
    assert_ne!(header_owner, *action);
    let incoming = edges(worker)
        .filter(|(_, edge)| edge.target == header.id)
        .collect::<Vec<_>>();
    assert_eq!(incoming.len(), 2);
    assert_eq!(
        incoming
            .iter()
            .filter(|(pred, _)| reaches(worker, when_true.target, *pred))
            .count(),
        1,
        "one actual body backedge and one predecessor outside the loop"
    );
    for (_, edge) in incoming {
        let value = edge.arguments[column];
        assert!(
            from_entry(worker, value, *action, false),
            "foreign value in the actual header column"
        );
    }

    let [invocation] = worker
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::CallableInvoke { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("the original action is invoked exactly once");
    };
    let Operation::CallableInvoke { callable, .. } = invocation.operation else {
        unreachable!()
    };
    let [drop] = worker
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::Drop { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one worker Drop, never a Drop of borrowed flags");
    };
    assert!(matches!(drop.operation, Operation::Drop { owner } if owner == callable));
    assert_eq!(
        unit.sources().slice(invocation.origin.span()),
        Ok("action()")
    );
    assert!(from_entry(
        worker,
        EntityId::Value(callable),
        *action,
        false
    ));
    assert!(reaches(worker, when_false.target, invocation.block));
    assert!(!reaches(worker, invocation.block, header.id));
    assert_eq!(drop.block, invocation.block);
    assert!(invocation.id < drop.id);

    let [provider] = worker
        .instructions
        .iter()
        .filter_map(|i| match i.operation {
            Operation::ContainerLength { owner } if from_entry(worker, owner, *flags, true) => {
                Some(owner)
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one provider backed by the real shared flags");
    };
    // The dedicated provider loan must end; the caller's entry loan is not owned by the worker.
    assert_ne!(provider, *flags);
    let [end] = worker
        .instructions
        .iter()
        .filter(|i| {
            matches!(i.operation,
        Operation::BorrowEnd { loan } if EntityId::Loan(loan) != *flags
        && from_entry(worker, EntityId::Loan(loan), provider, false))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one End of the actual flags provider");
    };
    assert!(reaches(worker, when_false.target, end.block));
    assert!(if end.block == invocation.block {
        end.id < invocation.id
    } else {
        crate::ssa::verify::compute_dominators(worker)[invocation.block.index()]
            .contains(&end.block.index())
    });

    let mut layouts = module
        .functions
        .iter()
        .flat_map(|f| {
            f.instructions
                .iter()
                .filter_map(move |inst| match inst.operation {
                    Operation::PackScopedOwningCallable { payload } => {
                        let ty = f.entity(EntityId::Value(payload))?.ty.semantic_type();
                        match module.type_kind(ty)? {
                            SsaTypeKind::ConcreteClosure { captures, .. } => Some(captures.len()),
                            _ => None,
                        }
                    }
                    _ => None,
                })
        })
        .collect::<Vec<_>>();
    layouts.sort_unstable();
    assert_eq!(
        layouts,
        [1, 2],
        "two concrete callers share the same worker"
    );

    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    #[cfg(target_os = "macos")]
    {
        use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations};
        // Zero then two rounds: one nonempty flags buffer and three actually
        // selected String clone identities; each must be freed exactly once.
        let run = run_counted_allocations(&llvm, 4);
        assert_success(&run, b"left\nright\nextra\n");
    }
    #[cfg(not(target_os = "macos"))]
    assert!(!llvm.is_empty());
}

#[test]
fn ordinary_invariant_action_rejects_replay_of_the_header_owner_on_the_backedge() {
    use crate::ssa::verify::{
        VerifyErrorKind, VerifyLocation, scoped_owning_callable::verify_scopes, verify_dominance,
        verify_function_structure,
    };

    let source = format!("{WORKER}{CALLERS}");
    let unit = UnitSource::analyze("invariant-action.ko", &source).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let (mut program, main) = unit
        .lower_entry(main)
        .expect("actual ordinary Unit program");
    let module = program.module_mut(main.module()).unwrap();
    let mut pristine = Vec::new();
    verify_scopes(module, &mut pristine);
    assert!(
        pristine.is_empty(),
        "untouched production worker: {pristine:?}"
    );

    let worker_id = module
        .functions
        .iter()
        .find(|function| function.name.contains(".run.d"))
        .unwrap()
        .id;
    let worker = module.function(worker_id).unwrap();
    let entry = worker.block(worker.entry_block().unwrap()).unwrap();
    let TerminatorKind::Branch(edge) = &entry.terminator.as_ref().unwrap().kind else {
        panic!("the actual entry goes to the provider header");
    };
    let header = worker.block(edge.target).unwrap();
    let TerminatorKind::Conditional { when_true, .. } = &header.terminator.as_ref().unwrap().kind
    else {
        panic!("the real conditional provider header");
    };
    let carrier = module.scoped_owning_callable_type().unwrap();
    let [(position, header_owner)] = header
        .parameters
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, parameter)| {
            worker.entity(*parameter).unwrap().ty == EntityType::Value(carrier)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one existing affine header column");
    };
    let (header_id, body_id) = (header.id, when_true.target);
    let worker = module.function_mut(worker_id).unwrap();
    let body = &mut worker.blocks[body_id.index()];
    let TerminatorKind::Branch(backedge) = &mut body.terminator.as_mut().unwrap().kind else {
        panic!("the real body returns to its header");
    };
    assert_eq!(backedge.target, header_id);
    assert_ne!(backedge.arguments[position], header_owner);
    assert!(body.parameters.contains(&backedge.arguments[position]));
    // Replay the dominating header value after it was already delivered to
    // the body, rather than transferring the actual new block parameter.
    backedge.arguments[position] = header_owner;

    let worker = module.function(worker_id).unwrap();
    let mut shape = Vec::new();
    verify_function_structure(module, worker, &mut shape);
    assert!(
        shape.is_empty(),
        "the mutation preserves CFG and edge types: {shape:?}"
    );
    verify_dominance(worker, &mut shape);
    assert!(
        shape.is_empty(),
        "the wrong value still dominates the edge: {shape:?}"
    );
    let mut scoped = Vec::new();
    verify_scopes(module, &mut scoped);
    let [error] = scoped.as_slice() else {
        panic!("expected the specific scoped worker refusal: {scoped:?}");
    };
    assert_eq!(error.location, VerifyLocation::Function(worker_id));
    assert_eq!(
        error.kind,
        VerifyErrorKind::OperationContract {
            reason: "scoped owning callable cannot escape its sealed pack or direct worker",
        }
    );
}

//! Native testing uses the actual Unit builder on a source-derived entry harness.
use crate::{
    native_tests::{TestDirectory, boxed_enum_tests::unit_source::UnitSource},
    ssa::model::{
        BlockId, ClosureCaptureOperand, Edge, EntityId, EntityType, Function, LoanKind, Operation,
        TerminatorKind,
    },
};
use lang_frontend::name_resolution::SymbolKind;

const ORIGINAL: &str =
    "fun read(xs: List<Int>) {}\nfun run(xs: List<List<Int>>, flags: List<Boolean>) {
            for (n in xs) {
                var f: () -> Unit = {}
                for (_ in flags) { f = ({ read(n) }) }
                val used = f()
            }
        }";
const ENTRY: &str = r#"
fun entry(): Unit {
    val rows = listOf(listOf(7), listOf(9))
    println("zero")
    run(rows, listOf<Boolean>())
    println("one")
    run(rows, listOf(true))
    println("three")
    run(rows, listOf(true, false, true))
    println("done")
}
"#;

#[test]
fn source_native_rebind_tracks_physical_steady_generations_and_distinct_donors() {
    let native_source = ORIGINAL.replace(
        "fun read(xs: List<Int>) {}",
        r#"fun read(xs: List<Int>) { if (xs[0] == 7) { println("seven") } else { println("nine") } }"#,
    ) + ENTRY;
    for rooted in [false, true] {
        let analyze = |text: &str| {
            if rooted {
                UnitSource::analyze_rooted("borrowed-nested-native.ko", text)
            } else {
                UnitSource::analyze("borrowed-nested-native.ko", text)
            }
            .unwrap()
        };
        let original = analyze(ORIGINAL);
        original.assert_frontend_clean();
        let (verified, run) = original
            .lower_entry(original.declaration("run", SymbolKind::Function))
            .unwrap_or_else(|e| panic!("rooted={rooted} original: {e:?}"));
        trace_steady_pair(
            verified
                .module(run.module())
                .unwrap()
                .function(run)
                .unwrap(),
        );
        crate::llvm::render_verified_program(&verified).unwrap();

        let unit = analyze(&native_source);
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("entry", SymbolKind::Function))
            .unwrap_or_else(|e| panic!("rooted={rooted} native: {e:?}"));
        let module = program.module(entry.module()).unwrap();
        let caller = module.function(entry).unwrap();
        let targets = caller
            .instructions
            .iter()
            .filter_map(|i| match &i.operation {
                Operation::DirectCall {
                    callee, arguments, ..
                } if arguments.len() == 2 => Some(*callee),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [zero, one, many] = targets.as_slice() else {
            panic!("actual three entry calls: {targets:?}");
        };
        assert_eq!(zero, one);
        assert_eq!(one, many);
        trace_steady_pair(module.function(*zero).unwrap());

        let directory = TestDirectory::create();
        let object = directory.join("borrowed.o");
        let executable = directory.join("borrowed");
        crate::llvm::emit_verified_object(&program, unit.sources(), entry, &object).unwrap();
        let linked = std::process::Command::new(crate::test_support::clang())
            .arg(object)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(linked.status.success(), "rooted={rooted} {linked:?}");
        let native = std::process::Command::new(executable).output().unwrap();
        assert!(native.status.success(), "rooted={rooted} {native:?}");
        assert_eq!(
            native.stdout, b"zero\none\nseven\nnine\nthree\nseven\nnine\ndone\n",
            "rooted={rooted}"
        );
        assert!(native.stderr.is_empty());

        // This production route must not silently consume a second terminal.
        let twice = analyze(&ORIGINAL.replace("val used = f()", "val used = f(); val again = f()"));
        twice.assert_frontend_clean();
        assert!(
            twice
                .lower_entry(twice.declaration("run", SymbolKind::Function))
                .is_err()
        );
    }
}

fn trace_steady_pair(run: &Function) -> (BlockId, EntityId, EntityId) {
    let ops = |block: BlockId| {
        run.block(block)
            .unwrap()
            .instructions
            .iter()
            .map(|id| run.instruction(*id).unwrap())
            .collect::<Vec<_>>()
    };
    let term = |block| &run.block(block).unwrap().terminator.as_ref().unwrap().kind;
    let forward = |edge: &Edge, sent: EntityId| {
        let matches = edge
            .arguments
            .iter()
            .enumerate()
            .filter_map(|(index, arg)| (*arg == sent).then_some(index))
            .collect::<Vec<_>>();
        let [index] = matches.as_slice() else {
            panic!("linear entity must be handed across exactly once: {sent:?} {edge:?}");
        };
        run.block(edge.target).unwrap().parameters[*index]
    };
    let back = |block| {
        let TerminatorKind::Branch(edge) = term(block) else {
            panic!("actual provider backedge {block:?}");
        };
        edge
    };
    let as_val = |entity| match entity {
        EntityId::Value(id) => id,
        _ => panic!("actual owner"),
    };
    let as_loan = |entity| match entity {
        EntityId::Loan(id) => id,
        _ => panic!("actual loan"),
    };
    let formations = run
        .blocks
        .iter()
        .flat_map(|block| {
            ops(block.id)
                .into_iter()
                .enumerate()
                .filter_map(move |(index, inst)| match &inst.operation {
                    Operation::ClosureConstruct {
                        closure,
                        thunk,
                        captures,
                    } => Some((block.id, index, inst.results[0], *closure, *thunk, captures)),
                    _ => None,
                })
        })
        .collect::<Vec<_>>();
    let [left, right] = formations.as_slice() else {
        panic!("exact two source formation sites: {formations:?}");
    };
    assert_eq!((left.3, left.4), (right.3, right.4)); // same concrete type and original thunk
    let header = back(left.0).target;
    assert_eq!(back(right.0).target, header);
    let TerminatorKind::Conditional {
        when_true: body,
        when_false: exit,
        ..
    } = term(header)
    else {
        panic!("actual steady condition");
    };
    let (first, steady) = if body.target == left.0 {
        (right, left)
    } else {
        assert_eq!(body.target, right.0);
        (left, right)
    };
    let trace = |(block, index, environment, _, _, captures): &(
        BlockId,
        usize,
        EntityId,
        _,
        _,
        &Vec<ClosureCaptureOperand>,
    )| {
        let [ClosureCaptureOperand::Shared(child)] = captures.as_slice() else {
            panic!("actual borrowed n, not a copied or owned slot");
        };
        let body_ops = ops(*block);
        let donor = body_ops[..*index]
            .iter()
            .find_map(|inst| match inst.operation {
                Operation::SharedReborrow { source }
                    if inst.results == [EntityId::Loan(*child)] =>
                {
                    Some(source)
                }
                _ => None,
            })
            .expect("actual reborrow preparing this formation");
        let edge = back(*block);
        (
            forward(edge, *environment),
            forward(edge, EntityId::Loan(*child)),
            forward(edge, EntityId::Loan(donor)),
            donor,
        )
    };
    let first_pair = trace(first);
    let steady_pair = trace(steady);
    assert_eq!(
        (first_pair.0, first_pair.1, first_pair.2),
        (steady_pair.0, steady_pair.1, steady_pair.2)
    );
    assert_ne!(
        steady_pair.1, steady_pair.2,
        "child and stable parent are different slots"
    );
    let previous = as_val(forward(body, steady_pair.0));
    let previous_loan = as_loan(forward(body, steady_pair.1));
    assert_ne!(as_val(steady.2), previous);
    assert!(
        !steady
            .5
            .contains(&ClosureCaptureOperand::Shared(previous_loan))
    );
    assert_eq!(as_loan(forward(body, steady_pair.2)), steady_pair.3);
    let steady_ops = ops(steady.0);
    assert!(
        steady_ops[steady.1 + 1..]
            .iter()
            .any(|inst| inst.operation == Operation::Drop { owner: previous })
    );
    assert!(
        !steady_ops[..steady.1]
            .iter()
            .any(|inst| inst.operation == Operation::Drop { owner: previous })
    );
    assert!(!steady_ops.iter().any(|inst| matches!(inst.operation, Operation::BorrowEnd { loan } if loan == previous_loan || loan == steady_pair.3)));
    let final_owner = as_val(forward(exit, steady_pair.0));
    let final_loan = as_loan(forward(exit, steady_pair.1));
    let donor = as_loan(forward(exit, steady_pair.2));
    let exit_ops = ops(exit.target);
    let called = exit_ops
        .iter()
        .position(|inst| {
            matches!(inst.operation,
                Operation::CallableInvoke { callable, .. } if callable == final_owner
            )
        })
        .expect("same actual selected owner invokes after exhaustion");
    let retired = exit_ops
        .iter()
        .position(|inst| inst.operation == Operation::Drop { owner: final_owner })
        .unwrap();
    assert!(called < retired);
    assert!(
        !exit_ops[..=retired]
            .iter()
            .any(|inst| matches!(inst.operation,
                Operation::BorrowEnd { loan } if loan == donor || loan == final_loan
            ))
    );
    (
        first.0,
        EntityId::Loan(first_pair.3),
        EntityId::Loan(steady_pair.3),
    )
}

/// Check the independent contract of Single's absent owned capture origins:
/// all the real loop-carried environments borrow the actual outer element,
/// not an owned value of its type, on both first and steady routes.
#[test]
fn exact_outer_borrow_is_not_an_owned_inner_transport() {
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("borrowed-nested-original.ko", ORIGINAL)
        } else {
            UnitSource::analyze("borrowed-nested-original.ko", ORIGINAL)
        }
        .unwrap();
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        let run = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let (first_block, first, steady) = trace_steady_pair(run);
        assert_exact_donor_and_zero(run, first_block, first, steady);
    }
}

fn incoming(kind: &TerminatorKind) -> Vec<&Edge> {
    match kind {
        TerminatorKind::Branch(edge) => vec![edge],
        TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } => vec![when_true, when_false],
        TerminatorKind::Return { .. } => vec![],
        other => panic!("not part of the exact sequential CFG: {other:?}"),
    }
}

/// Traverse actual SSA bindings on all incoming edges; close a cycle only
/// after visiting every input, and require an independently defined root.
fn physical_origins(
    function: &Function,
    start: EntityId,
    follow_reborrow: bool,
) -> std::collections::BTreeSet<EntityId> {
    use std::collections::BTreeSet;
    let mut visited = BTreeSet::new();
    let mut roots = BTreeSet::new();
    let mut work = vec![start];
    while let Some(id) = work.pop() {
        if !visited.insert(id) {
            continue;
        }
        if let Some(inst) = function
            .instructions
            .iter()
            .find(|inst| inst.results.contains(&id))
        {
            if follow_reborrow && let Operation::SharedReborrow { source } = inst.operation {
                work.push(EntityId::Loan(source));
            } else {
                roots.insert(id);
            }
            continue;
        }
        let (block, index) = function
            .blocks
            .iter()
            .find_map(|block| {
                block
                    .parameters
                    .iter()
                    .position(|param| *param == id)
                    .map(|pos| (block, pos))
            })
            .expect("actual instruction result or block parameter");
        if block.id == function.blocks[0].id {
            roots.insert(id);
            continue;
        }
        let mut predecessors = 0;
        for edge in function
            .blocks
            .iter()
            .flat_map(|b| incoming(&b.terminator.as_ref().unwrap().kind))
            .filter(|edge| edge.target == block.id)
        {
            let source = edge.arguments[index];
            assert_eq!(
                function.entity(source).unwrap().ty,
                function.entity(id).unwrap().ty
            );
            work.push(source);
            predecessors += 1;
        }
        assert!(predecessors > 0);
    }
    assert!(!roots.is_empty(), "not only a loop-carried cycle");
    roots
}

fn assert_exact_donor_and_zero(
    function: &Function,
    first_block: BlockId,
    first: EntityId,
    steady: EntityId,
) {
    let definition = |id| {
        function
            .instructions
            .iter()
            .find(|inst| inst.results.contains(&id))
    };
    let roots = physical_origins(function, first, false);
    assert_eq!(physical_origins(function, steady, false), roots);
    let actual = roots.into_iter().collect::<Vec<_>>();
    let [donor] = actual.as_slice() else {
        panic!("one actual outer donor: {actual:?}");
    };
    let EntityType::Loan {
        kind: LoanKind::Shared,
        target: element,
    } = function.entity(*donor).unwrap().ty
    else {
        panic!("the outer donor must stay a real shared loan");
    };
    let Operation::BorrowBegin {
        place,
        kind: LoanKind::Shared,
    } = definition(*donor).unwrap().operation
    else {
        panic!("actual donor must originate at the outer element borrow");
    };
    let Operation::ContainerElementPlace { owner, .. } =
        definition(EntityId::Place(place)).unwrap().operation
    else {
        panic!("outer element must come from a provider place");
    };
    let entry = &function.blocks[0];
    let [xs @ EntityId::Loan(_), flags @ EntityId::Loan(_)] = entry.parameters.as_slice() else {
        panic!("original Borrow parameters");
    };
    assert_ne!(xs, flags);
    assert_eq!(
        physical_origins(function, owner, true),
        [*xs].into_iter().collect()
    );
    assert!(
        !function
            .values
            .iter()
            .any(|slot| slot.ty == EntityType::Value(element)),
        "there may not be a standalone SSA owner of the borrowed element (and thus no independent Drop)"
    );
    assert!(!function.instructions.iter().any(|inst| matches!(inst.operation,
        Operation::Drop { owner } if function.entity(EntityId::Value(owner)).unwrap().ty == EntityType::Value(element)
    )));

    let real_drop = function
        .block(first_block)
        .unwrap()
        .instructions
        .iter()
        .filter_map(|id| match function.instruction(*id).unwrap().operation {
            Operation::Drop { owner } => Some(EntityId::Value(owner)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [retired_thin] = real_drop.as_slice() else {
        panic!("first iteration retires one real thin slot");
    };
    let gates = function
        .blocks
        .iter()
        .filter_map(|block| match &block.terminator.as_ref().unwrap().kind {
            TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } if when_true.target == first_block => Some(when_false),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [zero] = gates.as_slice() else {
        panic!("exact first gate");
    };
    let mut thin_invocations = vec![];
    let mut cursor = zero.target;
    let mut visited = std::collections::BTreeSet::new();
    let thin_roots = physical_origins(function, *retired_thin, false);
    let thin_root = thin_roots.iter().copied().collect::<Vec<_>>();
    let [physical] = thin_root.as_slice() else {
        panic!("one true thin initializer");
    };
    assert!(matches!(
        definition(*physical).unwrap().operation,
        Operation::FunctionAddress { .. }
    ));
    loop {
        assert!(visited.insert(cursor), "zero has no inner body backedge");
        let block = function.block(cursor).unwrap();
        for id in &block.instructions {
            let op = &function.instruction(*id).unwrap().operation;
            match op {
                Operation::ClosureConstruct { .. } => panic!("zero cannot form a concrete capture"),
                Operation::CallableInvoke {
                    callable,
                    arguments,
                } => {
                    assert!(arguments.is_empty());
                    let actual = EntityId::Value(*callable);
                    assert_eq!(physical_origins(function, actual, false), thin_roots);
                    thin_invocations.push(actual);
                }
                Operation::Drop { owner } => {
                    let actual = EntityId::Value(*owner);
                    assert_eq!(thin_invocations, [actual]);
                    assert_eq!(physical_origins(function, actual, false), thin_roots);
                    return;
                }
                _ => {}
            }
        }
        let TerminatorKind::Branch(next) = &block.terminator.as_ref().unwrap().kind else {
            panic!("zero must reach its exact terminal before branching");
        };
        cursor = next.target;
    }
}

#[test]
fn same_formation_backedge_rejects_stale_capture_for_fresh_owner() {
    use crate::ssa::verify::{VerifyErrorKind, VerifyLocation};
    for unit in [
        UnitSource::analyze("borrowed-nested-stale.ko", ORIGINAL),
        UnitSource::analyze_rooted("borrowed-nested-stale.ko", ORIGINAL),
    ] {
        let unit = unit.unwrap();
        unit.assert_frontend_clean();
        let (mut program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        let run = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let term = |id| &run.block(id).unwrap().terminator.as_ref().unwrap().kind;
        let (first, _, _) = trace_steady_pair(run);
        let TerminatorKind::Branch(entry_edge) = term(first) else {
            panic!("real first carry");
        };
        let header = run.block(entry_edge.target).unwrap();
        let TerminatorKind::Conditional { when_true, .. } = term(header.id) else {
            panic!("real steady provider guard");
        };
        let steady = when_true.target;
        let form = |block| {
            let forms = run
                .block(block)
                .unwrap()
                .instructions
                .iter()
                .filter_map(|id| {
                    let op = run.instruction(*id).unwrap();
                    let Operation::ClosureConstruct {
                        closure,
                        thunk,
                        captures,
                    } = &op.operation
                    else {
                        return None;
                    };
                    let [ClosureCaptureOperand::Shared(loan)] = captures.as_slice() else {
                        panic!("one actual capture");
                    };
                    let [EntityId::Value(owner)] = op.results.as_slice() else {
                        panic!("one actual owner");
                    };
                    Some((op.origin.span(), *closure, *thunk, *owner, *loan))
                })
                .collect::<Vec<_>>();
            let [form] = forms.as_slice() else {
                panic!("one real formation per physical phase");
            };
            *form
        };
        let (site, ty, thunk, _, first_child) = form(first);
        let (steady_site, steady_ty, steady_thunk, fresh_owner, fresh_child) = form(steady);
        assert_eq!((site, ty, thunk), (steady_site, steady_ty, steady_thunk));
        assert_eq!(unit.sources().slice(site), Ok("{ read(n) }"));
        let column = entry_edge
            .arguments
            .iter()
            .position(|arg| *arg == EntityId::Loan(first_child))
            .unwrap();
        let header_loan = header.parameters[column];
        let body_col = when_true
            .arguments
            .iter()
            .position(|arg| *arg == header_loan)
            .unwrap();
        let previous_child = run.block(steady).unwrap().parameters[body_col];
        assert!(matches!(previous_child, EntityId::Loan(_)));
        assert_ne!(previous_child, EntityId::Loan(fresh_child));
        assert_eq!(
            run.entity(previous_child).unwrap().ty,
            run.entity(EntityId::Loan(fresh_child)).unwrap().ty
        );
        let TerminatorKind::Branch(edge) = term(steady) else {
            panic!("real backedge");
        };
        assert_eq!(edge.target, header.id);
        assert_eq!(edge.arguments[column], EntityId::Loan(fresh_child));
        assert!(edge.arguments.contains(&EntityId::Value(fresh_owner)));

        let run = program
            .module_mut(entry.module())
            .unwrap()
            .function_mut(entry)
            .unwrap();
        let TerminatorKind::Branch(edge) =
            &mut run.blocks[steady.index()].terminator.as_mut().unwrap().kind
        else {
            unreachable!()
        };
        edge.arguments[column] = previous_child;
        assert!(edge.arguments.contains(&EntityId::Value(fresh_owner)));
        let rejected = crate::ssa::verify::verify_program(&program).unwrap_err();
        assert!(
            rejected.errors.iter().any(|error| error.location
                == VerifyLocation::Edge {
                    source: steady,
                    successor: 0
                }
                && error.kind == VerifyErrorKind::OwnerLoanConflict { value: fresh_owner }),
            "must reject the exact fresh owner/capture association, not merely an inactive loan: {rejected:?}"
        );
    }
}

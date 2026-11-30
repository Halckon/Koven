//! Concrete Unit witnesses for leaf values carried across sequential loop edges.
use super::{ClosureCaptureOperand, EntityId, Operation, SymbolKind, UnitSource};
use crate::ssa::model::{BlockId, Edge, Function, TerminatorKind};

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
        .filter(|inst| !super::is_unit_literal(inst))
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

fn branch_from(run: &Function, block: BlockId) -> &Edge {
    let TerminatorKind::Branch(edge) = &run.block(block).unwrap().terminator.as_ref().unwrap().kind
    else {
        panic!("expected an unconditional branch")
    };
    edge
}

fn delivered(run: &Function, edge: &Edge, argument: EntityId) -> EntityId {
    let slot = edge
        .arguments
        .iter()
        .position(|arg| *arg == argument)
        .unwrap();
    run.block(edge.target).unwrap().parameters[slot]
}

fn carried_to_exhaustion(
    run: &Function,
    entry: BlockId,
    args: &[EntityId],
) -> (BlockId, Vec<EntityId>) {
    let entry_edge = branch_from(run, entry);
    let header = run.block(entry_edge.target).unwrap();
    let TerminatorKind::Conditional {
        when_true: body,
        when_false: exhausted,
        ..
    } = &header.terminator.as_ref().unwrap().kind
    else {
        panic!("loop header")
    };
    let backedge = branch_from(run, body.target);
    assert_eq!(backedge.target, header.id);
    let result = args
        .iter()
        .map(|&arg| {
            let param = delivered(run, entry_edge, arg);
            assert_eq!(delivered(run, backedge, delivered(run, body, param)), param);
            delivered(run, exhausted, param)
        })
        .collect();
    (exhausted.target, result)
}

fn then_edge(run: &Function) -> &Edge {
    let TerminatorKind::Conditional { when_true, .. } =
        &run.blocks[0].terminator.as_ref().unwrap().kind
    else {
        panic!("the original if must retain its explicit edges")
    };
    when_true
}

#[test]
fn pending_call_loan_survives_through_loop_exhaustion() {
    const SOURCE: &str = "fun use(xs: List<Int>, n: Int) {}
fun run(own xs: List<Int>, flags: List<Boolean>) {
            use(xs, if (true) { for (_ in flags) {}
0 } else 0)
        }";
    let unit = UnitSource::analyze("pending-owner.ko", SOURCE).unwrap();
    unit.assert_frontend_clean();
    let (program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let run = module.function(entry).unwrap();
    let EntityId::Value(owner) = run.blocks[0].parameters[0] else {
        panic!("initial owner")
    };
    let place = run
        .instructions
        .iter()
        .find_map(|inst| {
            matches!(inst.operation, Operation::RootPlace { owner: value } if value == owner)
                .then(|| inst.results[0])
        })
        .unwrap();
    let loan = run.instructions.iter().find_map(|inst| {
        matches!(inst.operation, Operation::BorrowBegin { place: borrowed, .. } if EntityId::Place(borrowed) == place)
            .then(|| inst.results[0])
    }).unwrap();
    let edge = then_edge(run);
    let (exhausted, args) = carried_to_exhaustion(
        run,
        edge.target,
        &[
            delivered(run, edge, EntityId::Value(owner)),
            delivered(run, edge, loan),
        ],
    );
    let join = branch_from(run, exhausted);
    let EntityId::Value(owner) = delivered(run, join, args[0]) else {
        panic!("same carried owner")
    };
    let EntityId::Loan(loan) = delivered(run, join, args[1]) else {
        panic!("same carried loan")
    };
    let actions = run
        .instructions
        .iter()
        .filter(|inst| inst.block == join.target)
        .map(|inst| &inst.operation)
        .collect::<Vec<_>>();
    let call = actions
        .iter()
        .position(|op| {
            matches!(op, Operation::DirectCall { arguments, .. }
        if arguments.first() == Some(&EntityId::Loan(loan)))
        })
        .unwrap();
    let end = actions
        .iter()
        .position(|op| **op == Operation::BorrowEnd { loan })
        .unwrap();
    let drop = actions
        .iter()
        .position(|op| **op == Operation::Drop { owner })
        .unwrap();
    assert!(call < end && end < drop);

    let visible = SOURCE.replace(
        "fun use(xs: List<Int>, n: Int) {}",
        "fun use(xs: List<Int>, n: Int) { if (xs.size == 2) { if (n == 0) { println(\"observed\") } } }",
    );
    let executable = format!(
        "{visible}\nfun entry(): Unit {{ run(listOf(7, 9), listOf<Boolean>()); run(listOf(3, 4), listOf(true, false)) }}"
    );
    let llvm =
        crate::native_tests::boxed_enum_tests::lower_to_llvm("pending-owner.ko", &executable);
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0, 1, 2]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"observed\nobserved\n");
}

#[test]
fn old_replacement_owner_survives_until_new_rhs_finishes() {
    const SOURCE: &str = "fun read(xs: List<Int>) {}
fun run(flags: List<Boolean>) {
            var target = listOf(1)
            block { target = if (true) { val observed = read(target)
for (_ in flags) {}
listOf(2) } else listOf(3) }
        }";
    let unit = UnitSource::analyze("replacement-owner.ko", SOURCE).unwrap();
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
    let constructed = |block| {
        run.instructions
            .iter()
            .find_map(|inst| {
                (inst.block == block
                    && matches!(inst.operation, Operation::ContainerConstruct { .. }))
                .then(|| inst.results[0])
            })
            .unwrap()
    };
    let edge = then_edge(run);
    let (exhausted, args) = carried_to_exhaustion(
        run,
        edge.target,
        &[delivered(run, edge, constructed(run.blocks[0].id))],
    );
    let replacement = constructed(exhausted);
    let join = branch_from(run, exhausted);
    let old = delivered(run, join, args[0]);
    let new = delivered(run, join, replacement);
    assert_ne!(old, new);
    let drops = run
        .instructions
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::Drop { owner } => {
                assert_eq!(inst.block, join.target, "no early drop on the loop edges");
                Some(EntityId::Value(owner))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(drops, [old, new]);

    let visible = SOURCE.replace(
        "fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs[0] == 1) { println(\"old\") } }",
    );
    let executable = format!("{visible}\nfun entry(): Unit {{ run(listOf(true, false)) }}");
    let llvm =
        crate::native_tests::boxed_enum_tests::lower_to_llvm("replacement-owner.ko", &executable);
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[1, 2, 0]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"old\n");
}

#[test]
fn prior_callable_backedge_uses_header_value() {
    const SOURCE: &str = "fun run(flags: List<Boolean>) {
            var f: () -> Unit = {}
            var g: () -> Unit = {}
            for (_ in flags) {
                val prior = f
                block { g = prior }
                block { f = ({ val marker = 1 }) }
            }
            val first = g()
            val second = f()
        }";
    let unit = UnitSource::analyze("prior-callable-backedge.ko", SOURCE).unwrap();
    unit.assert_frontend_clean();
    let (program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let run = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let address = |block, start| {
        run.instructions
            .iter()
            .find_map(|inst| {
                (inst.block == block
                    && inst.origin.span().start() == start
                    && matches!(inst.operation, Operation::FunctionAddress { .. }))
                .then(|| inst.results[0])
            })
            .unwrap()
    };
    let preheader = run.blocks[0].id;
    let init_f = address(preheader, SOURCE.find("{}").unwrap());
    let init_g = address(preheader, SOURCE.rfind("{}").unwrap());
    let enters = branch_from(run, preheader);
    let f = delivered(run, enters, init_f);
    let g = delivered(run, enters, init_g);
    let header = run.block(enters.target).unwrap();
    let TerminatorKind::Conditional {
        when_true: body,
        when_false: exhausted,
        ..
    } = &header.terminator.as_ref().unwrap().kind
    else {
        panic!("loop header")
    };
    let repeats = branch_from(run, body.target);
    let next_f = address(body.target, SOURCE.find("{ val marker").unwrap());
    assert_eq!(repeats.target, header.id);
    assert_eq!(delivered(run, repeats, next_f), f);
    assert_eq!(delivered(run, repeats, delivered(run, body, f)), g);
    let invokes = run
        .instructions
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::CallableInvoke { callable, .. } if inst.block == exhausted.target => {
                Some(EntityId::Value(callable))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        invokes,
        [delivered(run, exhausted, g), delivered(run, exhausted, f)]
    );

    let visible = SOURCE
        .replacen("{}", "{ println(\"first-f\") }", 1)
        .replacen("{}", "{ println(\"first-g\") }", 1)
        .replace("val marker = 1", "println(\"new-f\")");
    let executable = format!(
        "{visible}\nfun entry(): Unit {{ run(listOf<Boolean>()); run(listOf(true)); run(listOf(true, false)) }}"
    );
    let llvm = crate::native_tests::boxed_enum_tests::lower_to_llvm(
        "prior-callable-backedge.ko",
        &executable,
    );
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0, 1]);
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"first-g\nfirst-f\nfirst-f\nnew-f\nnew-f\nnew-f\n",
    );
}

#[test]
fn owned_lambda_parameter_is_carried_from_entry_to_exhaustion() {
    for body in [
        "{ for (_ in flags) {}\nread(it) }",
        "{ arg -> for (_ in flags) {}\nread(arg) }",
    ] {
        let source = format!(
            "fun read(xs: List<Int>) {{}}\nfun run(own xs: List<Int>, flags: List<Boolean>) {{
                val action: (own List<Int>) -> Unit = {body}
                val invoked = action(xs)
            }}"
        );
        let unit = UnitSource::analyze("owned-lambda-loop.ko", &source).unwrap();
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap_or_else(|err| panic!("{body}: {err:?}"));
        crate::ssa::verify::verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let run = module.function(entry).unwrap();
        let thunk = run
            .instructions
            .iter()
            .find_map(|inst| match inst.operation {
                Operation::ClosureConstruct { thunk, .. } => Some(thunk),
                _ => None,
            })
            .unwrap();
        let thunk = module.function(thunk).unwrap();
        let preheader = &thunk.blocks[0];
        let [owner] = preheader
            .parameters
            .iter()
            .filter(|arg| matches!(arg, EntityId::Value(_)))
            .copied()
            .collect::<Vec<_>>()[..]
        else {
            panic!(
                "only the owned List is a value parameter: {:?}",
                preheader.parameters
            );
        };
        let (exhausted, actual) = carried_to_exhaustion(thunk, preheader.id, &[owner]);
        let EntityId::Value(owner) = actual[0] else {
            panic!("call parameter is still an owner");
        };
        let place = thunk
            .instructions
            .iter()
            .find_map(|inst| {
                (inst.block == exhausted && inst.operation == Operation::RootPlace { owner })
                    .then(|| inst.results[0])
            })
            .unwrap();
        let loan = thunk.instructions.iter().find_map(|inst| {
            (inst.block == exhausted && matches!(inst.operation, Operation::BorrowBegin { place: actual, .. } if EntityId::Place(actual) == place))
                .then(|| inst.results[0])
        }).unwrap();
        let actions = thunk
            .instructions
            .iter()
            .filter(|inst| inst.block == exhausted)
            .map(|inst| &inst.operation)
            .collect::<Vec<_>>();
        let call = actions.iter().position(|op| matches!(op, Operation::DirectCall { arguments, .. } if arguments.as_slice() == [loan])).unwrap();
        let end = actions.iter().position(|op| matches!(op, Operation::BorrowEnd { loan: actual } if EntityId::Loan(*actual) == loan)).unwrap();
        let drop = actions
            .iter()
            .position(|op| **op == Operation::Drop { owner })
            .unwrap();
        assert!(call < end && end < drop);

        let visible = source.replace(
            "fun read(xs: List<Int>) {}",
            "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"actual-owner\") } }",
        );
        let executable = format!(
            "{visible}\nfun entry(): Unit {{ run(listOf(7), listOf<Boolean>()); run(listOf(7, 9), listOf(true, false)) }}"
        );
        let llvm = crate::native_tests::boxed_enum_tests::lower_to_llvm(
            "owned-lambda-loop.ko",
            &executable,
        );
        let output = crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(
            &llvm,
            &[0, 1, 2],
        );
        crate::native_tests::boxed_enum_tests::assert_success(
            &output,
            b"actual-owner\nactual-owner\n",
        );
    }
}

#[test]
fn shared_lambda_loop_does_not_take_ownership_of_outer_list() {
    const SOURCE: &str = "fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, flags: List<Boolean>) {
            val action: () -> Unit = { for (_ in flags) {}\nread(xs) }
            val invoked = action()
        }";
    let unit = UnitSource::analyze("shared-lambda-loop.ko", SOURCE).unwrap();
    unit.assert_frontend_clean();
    let (program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let run = module.function(entry).unwrap();
    let [EntityId::Value(owner), EntityId::Loan(_)] = run.blocks[0].parameters.as_slice() else {
        panic!("only the outer function receives the owned List");
    };
    let formation = run
        .instructions
        .iter()
        .find(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
        .unwrap();
    let Operation::ClosureConstruct {
        thunk, captures, ..
    } = &formation.operation
    else {
        unreachable!();
    };
    assert_eq!(captures.len(), 2);
    assert!(
        captures
            .iter()
            .all(|c| matches!(c, ClosureCaptureOperand::Shared(_)))
    );
    let xs_loan = run.instructions.iter().find_map(|inst| {
        (inst.operation == Operation::RootPlace { owner: *owner }).then(|| inst.results[0])
    }).and_then(|root| run.instructions.iter().find_map(|inst| {
        matches!(inst.operation, Operation::BorrowBegin { place, .. } if EntityId::Place(place) == root)
            .then(|| inst.results[0])
    })).unwrap();
    assert!(captures.iter().any(|capture| matches!(capture, ClosureCaptureOperand::Shared(loan) if EntityId::Loan(*loan) == xs_loan)));
    let [EntityId::Value(action)] = formation.results.as_slice() else {
        panic!("one closure");
    };
    let invoke = run.instructions.iter().position(|inst| matches!(inst.operation, Operation::CallableInvoke { callable, .. } if callable == *action)).unwrap();
    let drop = run
        .instructions
        .iter()
        .position(|inst| inst.operation == Operation::Drop { owner: *owner })
        .unwrap();
    assert!(invoke < drop);
    let thunk = module.function(*thunk).unwrap();
    let head = branch_from(thunk, thunk.blocks[0].id).target;
    let TerminatorKind::Conditional {
        when_false: exit, ..
    } = &thunk.block(head).unwrap().terminator.as_ref().unwrap().kind
    else {
        panic!("loop header");
    };
    assert!(
        thunk.instructions.iter().any(|inst| {
            inst.block == exit.target
                && unit.sources().slice(inst.origin.span()) == Ok("read(xs)")
                && matches!(&inst.operation, Operation::DirectCall { arguments, .. }
                    if matches!(arguments.as_slice(), [EntityId::Loan(_)]))
        }),
        "the reader must receive a loan on exhaustion:\n{}",
        crate::ssa::render::render_program(&program),
    );
    assert!(
        !thunk
            .instructions
            .iter()
            .any(|inst| matches!(inst.operation, Operation::Drop { .. }))
    );

    let visible = SOURCE.replace(
        "fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"borrowed-owner\") } }",
    );
    let executable = format!(
        "{visible}\nfun entry(): Unit {{ run(listOf(7), listOf<Boolean>()); run(listOf(7, 9), listOf(true, false)) }}"
    );
    let llvm =
        crate::native_tests::boxed_enum_tests::lower_to_llvm("shared-lambda-loop.ko", &executable);
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0, 1, 2]);
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"borrowed-owner\nborrowed-owner\n",
    );
}

#[test]
fn moved_list_stays_in_its_callables_loop_carried_environment() {
    const SOURCE: &str = "fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, flags: List<Boolean>) {
            var f: move () -> Unit = move { read(xs) }
            for (_ in flags) { val invoked = f() }
            val after = f()
        }";
    let unit = UnitSource::analyze("owned-capture-loop.ko", SOURCE).unwrap();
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
    let preheader = &run.blocks[0];
    let [EntityId::Value(xs), EntityId::Loan(_)] = preheader.parameters.as_slice() else {
        panic!("the owned List and shared flags");
    };
    let formation = run
        .instructions
        .iter()
        .find(|inst| {
            matches!(&inst.operation, Operation::ClosureConstruct { captures, .. }
            if captures.as_slice() == [ClosureCaptureOperand::Owned(*xs)])
        })
        .expect("the actual xs enters the environment by move");
    let [action @ EntityId::Value(_)] = formation.results.as_slice() else {
        panic!("one concrete environment");
    };
    let enters = branch_from(run, preheader.id);
    assert!(!enters.arguments.contains(&EntityId::Value(*xs)));
    let carried = delivered(run, enters, *action);
    let header = run.block(enters.target).unwrap();
    let TerminatorKind::Conditional {
        when_true: body,
        when_false: exhausted,
        ..
    } = &header.terminator.as_ref().unwrap().kind
    else {
        panic!("loop header");
    };
    let in_body = delivered(run, body, carried);
    let at_exit = delivered(run, exhausted, carried);
    let back = branch_from(run, body.target);
    assert_eq!(back.target, header.id);
    assert_eq!(delivered(run, back, in_body), carried);
    let calls = run
        .instructions
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::CallableInvoke { callable, .. } => {
                Some((inst.block, EntityId::Value(callable)))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(calls, [(body.target, in_body), (exhausted.target, at_exit)]);
    let drops = run
        .instructions
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::Drop { owner } => Some((inst.block, EntityId::Value(owner))),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(drops, [(exhausted.target, at_exit)]);

    let visible = SOURCE.replace(
        "fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"moved-owner\") } }",
    );
    let executable = format!(
        "{visible}\nfun entry(): Unit {{ run(listOf(7), listOf<Boolean>()); run(listOf(7, 9), listOf(true, false)) }}"
    );
    let llvm =
        crate::native_tests::boxed_enum_tests::lower_to_llvm("owned-capture-loop.ko", &executable);
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0, 1, 2]);
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"moved-owner\nmoved-owner\nmoved-owner\nmoved-owner\n",
    );
}

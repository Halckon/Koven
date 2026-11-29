//! Bare Unit return retires the actual factory Array provider.

use super::literal_array_exits::enter_element_end;

#[test]
fn factory_array_unit_return_keeps_argument_loan_and_provider_cleanup_distinct() {
    const SOURCE: &str = r#"fun make(seed: Int): Array<Int> {
    println("make")
    return arrayOf(seed, 8)
}
fun f(stop: Boolean): Unit {
    for (item in make(7)) {
        if (stop) { return }
        println("visit")
    }
}
fun main(): Unit { f(true); println("between"); f(false) }"#;
    assert_factory_array_return(SOURCE, false, 1);
    #[cfg(target_os = "macos")]
    {
        let output =
            crate::native_tests::emit_link_and_run("factory-int-array-return.ko", SOURCE, "main");
        crate::native_tests::boxed_enum_tests::assert_success(
            &output,
            b"make\nbetween\nmake\nvisit\nvisit\n",
        );
    }
}

#[test]
fn factory_array_continue_and_unit_return_preserve_short_argument_and_provider_loans() {
    const SOURCE: &str = r#"fun make(seed: Int): Array<Int> {
    println("make")
    return arrayOf(seed, 8, 9)
}
fun f(stop: Boolean): Unit {
    for (item in make(7)) {
        if (item == 7) { continue }
        if (stop) { return }
        println("visit")
    }
}
fun main(): Unit { f(true); println("between"); f(false) }"#;
    assert_factory_array_return(SOURCE, true, 1);
    #[cfg(target_os = "macos")]
    {
        let output = crate::native_tests::emit_link_and_run(
            "factory-int-array-mixed-return.ko",
            SOURCE,
            "main",
        );
        crate::native_tests::boxed_enum_tests::assert_success(
            &output,
            b"make\nbetween\nmake\nvisit\nvisit\n",
        );
    }
}

#[test]
fn factory_array_mixed_return_closes_each_of_two_distinct_argument_loans() {
    const SOURCE: &str = r#"fun make(seed: Int, next: Int): Array<Int> {
    return arrayOf(seed, next, 9)
}
fun f(stop: Boolean): Unit {
    for (item in make(7, 8)) {
        if (item == 7) { continue }
        if (stop) { return }
        println("visit")
    }
}"#;
    assert_factory_array_return(SOURCE, true, 2);

    let third_argument = SOURCE
        .replace("next: Int)", "next: Int, third: Int)")
        .replace("seed, next, 9", "seed, next, third")
        .replace("make(7, 8)", "make(7, 8, 9)");
    let (lowered, refined) = super::route(&third_argument);
    assert!(!refined, "three borrowed arguments are outside this slice");
    crate::ssa::verify::verify_program(&lowered.expect("legal Compatibility control")).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn factory_array_two_borrowed_arguments_emit_once_and_free_on_each_actual_exit() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::refine::observe_routing,
    };
    use lang_frontend::name_resolution::SymbolKind;

    const SOURCE: &str = r#"fun make(seed: Int, next: Int): Array<Int> {
    println("make")
    return arrayOf(seed, next, 9)
}
fun f(stop: Boolean): Unit {
    for (item in make(7, 8)) {
        if (item == 7) { continue }
        if (stop) { return }
        println("visit")
    }
}
fun main(): Unit { f(true); println("between"); f(false) }"#;

    let unit = UnitSource::analyze("array-two-borrow-arguments-native.ko", SOURCE).unwrap();
    unit.assert_frontend_clean();
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, refined) = observe_routing(|| unit.lower_entry(main));
    assert!(
        refined.iter().any(|name| name.contains(".f.")),
        "native proof must execute the ordinary Refine worker: {refined:?}"
    );
    let (program, entry) = lowered.unwrap();
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let run = run_counted_allocations_in_order(&llvm, &[0, 1]);
    assert_success(&run, b"make\nbetween\nmake\nvisit\nvisit\n");
}

#[cfg(target_os = "macos")]
#[test]
fn factory_array_continue_break_and_return_each_preserve_the_real_owner() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::refine::observe_routing,
    };
    use lang_frontend::name_resolution::SymbolKind;

    const SOURCE: &str = r#"fun make(seed: Int, next: Int): Array<Int> {
    println("make")
    return arrayOf(seed, next, 9)
}
fun f(mode: Int): Unit {
    for (item in make(7, 8)) {
        if (item == 7) { continue }
        if (mode == 1) { return }
        if (mode == 2) { println("break"); break }
        println("visit")
    }
}
fun main(): Unit { f(1); println("one"); f(2); println("two"); f(0) }"#;

    let unit = UnitSource::analyze("array-factory-break-return.ko", SOURCE).unwrap();
    unit.assert_frontend_clean();
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, refined) = observe_routing(|| unit.lower_entry(main));
    assert!(
        refined.iter().any(|name| name.contains(".f.")),
        "the mixed exits must use the ordinary Refine worker: {refined:?}"
    );
    let (program, entry) = lowered.unwrap();
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let run = run_counted_allocations_in_order(&llvm, &[0, 1, 2]);
    assert_success(&run, b"make\none\nmake\nbreak\ntwo\nmake\nvisit\nvisit\n");
}

#[test]
fn no_argument_factory_array_mixed_exit_needs_no_synthetic_argument_loan() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{model::Operation, refine::observe_routing},
    };
    use lang_frontend::name_resolution::SymbolKind;

    const SOURCE: &str = r#"fun make(): Array<Int> {
    println("make")
    return arrayOf(7, 8, 9)
}
fun f(stop: Boolean): Unit {
    for (item in make()) {
        if (item == 7) { continue }
        if (stop) { return }
        println("visit")
    }
}
fun main(): Unit { f(true); println("between"); f(false) }"#;

    let unit = UnitSource::analyze("no-arg-array-mixed-exits.ko", SOURCE).unwrap();
    unit.assert_frontend_clean();
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.unwrap();
    let functions = &program.module(entry.module()).unwrap().functions;
    let find = |stem: &str| functions.iter().find(|f| f.name.contains(stem)).unwrap();
    let worker = find(".f.");
    let factory = find(".make.");
    assert!(routes.contains(&worker.name), "{routes:?}");
    let applications = worker
        .instructions
        .iter()
        .filter_map(|instruction| match &instruction.operation {
            Operation::DirectCall {
                callee,
                arguments,
                receiver: None,
                ..
            } if *callee == factory.id => Some(arguments.as_slice()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(
        matches!(applications.as_slice(), [args] if args.is_empty()),
        "one factory dispatch, no synthetic argument: {applications:?}"
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    #[cfg(target_os = "macos")]
    {
        use crate::native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order,
        };
        let run = run_counted_allocations_in_order(&llvm, &[0, 1]);
        assert_success(&run, b"make\nbetween\nmake\nvisit\nvisit\n");
    }
    #[cfg(not(target_os = "macos"))]
    assert!(!llvm.is_empty());
}

fn assert_factory_array_return(source_text: &str, mixed: bool, argument_count: usize) {
    use super::super::routing::from_same_producer;
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::instructions,
        model::{EntityId, LoanKind, Operation, TerminatorKind},
        refine::observe_routing,
        unit_lower::lower_scalar_unit_with_entry,
        unit_lower_test_support::{analyze, declaration, parsed},
        verify::verify_program,
    };
    use lang_frontend::{
        name_resolution::SourceUnitInput,
        ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            UnitIterationExitKind as Exit, UnitLoanTarget,
        },
        parser::Expression,
        source::SourceMap,
        type_checking::{UnitExpressionId, UnitSequentialIterationBinding, standard_environments},
    };

    let mut sources = SourceMap::new();
    let text = format!("package p\n{source_text}");
    let (source, file) = parsed(&mut sources, "p/main.ko", &text);
    let inputs = [SourceUnitInput::new("root", "p/main.ko", source, &file)];
    let (environment, types) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
    let [plan] = owned.ownership().iterations() else {
        panic!("one standalone iteration");
    };
    let descriptor = plan.descriptor();
    let provider = descriptor.source();
    let loop_id = descriptor.statement();
    assert_eq!(plan.source(), Some(&UnitLoanTarget::Temporary(provider)));
    let call_source = file.ast().expressions().get(provider.expression()).unwrap();
    let Expression::Call { arguments, .. } = call_source.payload() else {
        panic!("actual factory application");
    };
    assert_eq!(arguments.len(), argument_count);
    let end_facts: Vec<_> = owned
        .ownership()
        .direct_call_loan_ends()
        .iter()
        .filter(|end| end.point() == UnitDropPoint::CallReturn(provider))
        .collect();
    assert_eq!(end_facts.len(), argument_count);
    for argument in arguments {
        let id = UnitExpressionId::new(provider.source_unit(), argument.value);
        let [end] = end_facts
            .iter()
            .copied()
            .filter(|end| end.loan().argument() == id)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one real CallReturn end for each argument");
        };
        let loan = end.loan();
        assert_eq!(loan.call(), provider);
        assert_eq!(
            loan.kind(),
            lang_frontend::ownership_checking::LoanKind::Shared
        );
        assert_eq!(loan.target(), &UnitLoanTarget::Temporary(id));
        assert_eq!(end.preceding_drops(), 0);
        assert!(owned.ownership().loans().contains(loan));
    }
    let UnitSequentialIterationBinding::Name(binding) = descriptor.binding() else {
        panic!("actual element binding");
    };
    let (jump, jump_span) = file
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| {
            matches!(node.payload(), Expression::Return { value: None, .. }).then_some((
                UnitExpressionId::new(provider.source_unit(), id),
                node.span(),
            ))
        })
        .expect("original bare return, not the factory's value return");
    let row = plan
        .exits()
        .iter()
        .find(|exit| exit.kind() == Exit::Return(jump))
        .unwrap();
    let [
        Action::FinishProvider(finished),
        Action::EndSource(ended),
        Action::Drop(drop),
    ] = enter_element_end(row.actions(), loop_id, *binding)
    else {
        panic!("one closed provider, followed by its original drop");
    };
    assert_eq!((*finished, *ended), (loop_id, loop_id));
    assert_eq!(row.point(), UnitDropPoint::ControlTransfer(jump));
    assert_eq!(
        (drop.point(), drop.target()),
        (row.point(), UnitDropTarget::Temporary(provider))
    );

    assert!(!drop.is_conditional_temporary());
    assert_eq!(
        owned.ownership().iteration_cleanup_at(row.point()),
        Some(row.actions())
    );
    let mut continuing = plan.exits().iter().filter_map(|exit| match exit.kind() {
        Exit::Continue(id) => Some((id, exit)),
        _ => None,
    });
    let continued = continuing.next().map(|(id, exit)| {
        let node = file.ast().expressions().get(id.expression()).unwrap();
        assert_eq!(id.source_unit(), provider.source_unit());
        assert!(matches!(node.payload(), Expression::Continue { .. }));
        assert_eq!(exit.point(), UnitDropPoint::ControlTransfer(id));
        assert_eq!(
            owned.ownership().iteration_cleanup_at(exit.point()),
            Some(exit.actions())
        );
        assert!(enter_element_end(exit.actions(), loop_id, *binding).is_empty());
        node.span()
    });
    assert_eq!(continued.is_some(), mixed);
    assert!(continuing.next().is_none());

    let (lowered, routed) = observe_routing(|| {
        lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &types,
            &typed,
            &owned,
            declaration(&names, "p", "f"),
        )
    });
    assert!(
        routed.iter().any(|name| name.starts_with("koven.p.f.d")),
        "{routed:?}"
    );
    let (program, entry) = lowered.expect("ordinary Refine");
    verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let f = module.function(entry).unwrap();
    let factory = module
        .functions
        .iter()
        .find(|func| func.name.starts_with("koven.p.make.d"))
        .unwrap();
    let [call] = f
        .instructions
        .iter()
        .filter(|inst| {
            matches!(
                inst.operation, Operation::DirectCall { callee, .. } if callee == factory.id
            )
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one direct factory call");
    };
    let [root_owner @ EntityId::Value(owner)] = call.results.as_slice() else {
        panic!("owned Array result");
    };
    let Operation::DirectCall { arguments, .. } = &call.operation else {
        unreachable!()
    };
    assert_eq!(arguments.len(), argument_count);
    let argument_loans: Vec<_> = arguments
        .iter()
        .map(|argument| match argument {
            EntityId::Loan(loan) => *loan,
            _ => panic!("real short Borrow argument"),
        })
        .collect();
    let distinct: std::collections::BTreeSet<_> = argument_loans.iter().copied().collect();
    assert_eq!(distinct.len(), argument_count);
    let prefix = instructions(f, call.block).unwrap();
    let dispatch = prefix.iter().position(|inst| inst.id == call.id).unwrap();
    let (open, root) = prefix
        .iter()
        .enumerate()
        .find_map(
            |(i, inst)| match (&inst.operation, inst.results.as_slice()) {
                (Operation::RootPlace { owner: actual }, [EntityId::Place(place)])
                    if actual == owner =>
                {
                    Some((i, *place))
                }
                _ => None,
            },
        )
        .unwrap();
    for argument in &argument_loans {
        let [ended] = prefix
            .iter()
            .enumerate()
            .filter_map(|(i, inst)| {
                (inst.operation == Operation::BorrowEnd { loan: *argument }).then_some(i)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("each actual argument ends once in the preheader");
        };
        assert!(dispatch < ended && ended < open);
    }
    let shared_of = |place| {
        f.instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (
                    Operation::BorrowBegin {
                        place: at,
                        kind: LoanKind::Shared,
                    },
                    [loan @ EntityId::Loan(_)],
                ) if *at == place => Some(*loan),
                _ => None,
            })
            .unwrap()
    };
    let source_loan = shared_of(root);
    let element = f
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::ContainerElementPlace { owner, .. }, [EntityId::Place(place)])
                if from_same_producer(f, *owner, source_loan) =>
            {
                Some(*place)
            }
            _ => None,
        })
        .unwrap();
    let element_loan = shared_of(element);
    let early = f
        .blocks
        .iter()
        .find(|block| {
            block.terminator.as_ref().is_some_and(|term| {
                term.origin.span() == jump_span
                    && matches!(&term.kind, TerminatorKind::Return { values } if values.is_empty())
            })
        })
        .expect("actual caller return, not provider exhaustion");
    let sequence = instructions(f, early.id)
        .unwrap()
        .into_iter()
        .filter_map(|i| match i.operation {
            Operation::BorrowEnd { loan }
                if from_same_producer(f, EntityId::Loan(loan), element_loan) =>
            {
                Some("element")
            }
            Operation::BorrowEnd { loan }
                if from_same_producer(f, EntityId::Loan(loan), source_loan) =>
            {
                Some("source")
            }
            Operation::Drop { owner }
                if from_same_producer(f, EntityId::Value(owner), *root_owner) =>
            {
                Some("factory result")
            }
            Operation::BorrowEnd { loan }
                if argument_loans.iter().any(|argument| {
                    from_same_producer(f, EntityId::Loan(loan), EntityId::Loan(*argument))
                }) =>
            {
                Some("duplicate argument end")
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(sequence, ["element", "source", "factory result"]);
    if let Some(span) = continued {
        let backedge = f
            .blocks
            .iter()
            .find_map(|block| {
                let term = block.terminator.as_ref()?;
                match &term.kind {
                    TerminatorKind::Branch(edge) if term.origin.span() == span => {
                        Some((block.id, edge))
                    }
                    _ => None,
                }
            })
            .expect("actual Continue branches back");
        let (back, edge) = backedge;
        let header = f.block(edge.target).unwrap();
        let TerminatorKind::Conditional { when_true, .. } =
            &header.terminator.as_ref().unwrap().kind
        else {
            panic!("continue must branch to the provider header");
        };
        assert!(
            instructions(f, when_true.target)
                .unwrap()
                .iter()
                .any(|inst| { inst.results == [EntityId::Place(element)] })
        );
        for value in [*root_owner, source_loan] {
            assert!(
                edge.arguments
                    .iter()
                    .any(|&arg| from_same_producer(f, arg, value))
            );
        }
        let cleanup: Vec<_> = instructions(f, back)
            .unwrap()
            .iter()
            .filter_map(|inst| match inst.operation {
                Operation::BorrowEnd { loan } => Some(EntityId::Loan(loan)),
                Operation::Drop { owner } => Some(EntityId::Value(owner)),
                _ => None,
            })
            .collect();
        let [actual] = cleanup.as_slice() else {
            panic!("only the element loan ends at Continue: {cleanup:?}");
        };
        assert!(from_same_producer(f, *actual, element_loan));
    }
    for argument in argument_loans {
        assert_eq!(
            f.instructions.iter().filter(|inst| matches!(inst.operation,
                Operation::BorrowEnd { loan } if from_same_producer(f, EntityId::Loan(loan), EntityId::Loan(argument))
            )).count(),
            1, "each short argument loan ends only before opening the provider"
        );
    }

    assert_eq!(f.instructions.iter().filter(|i| matches!(i.operation,
        Operation::Drop { owner } if from_same_producer(f, EntityId::Value(owner), *root_owner)
    )).count(), 2, "one drop on return and one on exhaustion");
}

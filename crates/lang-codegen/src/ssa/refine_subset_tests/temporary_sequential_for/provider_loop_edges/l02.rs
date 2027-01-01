//! Exact MoveOnly mutable provider route observation.
use super::assert_sequential_provider_continue_and_exhaustion;

/// Same authored String Continue body as the ordinary literal Array control,
/// replacing only its provider. This is a route census, not wider admission.
#[test]
#[ignore = "test-only L02 route and custody observation; do not infer support from a partial result"]
fn l02_temporary_mutable_list_string_continue_actual_observation() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{
            borrow_memory_test_support::borrowed_cleanup_carrier::instructions,
            model::{EntityId, LoanKind, Operation, Origin},
            refine::route_gate_trace::observe_partial,
            refine_subset_tests::routing::from_same_producer,
        },
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{
            OwnershipBindingKind, UnitDropPoint, UnitDropTarget,
            UnitIterationCleanupAction as Action, UnitIterationExitKind as Exit,
            UnitIterationSourceAccess, UnitLoanTarget,
        },
        type_checking::{
            BuiltinType, IterationProvider, ParameterMode, SequentialContainerKind,
            UnitSequentialIterationBinding, UnitTypeKind,
        },
    };

    const SOURCE: &str = r#"fun f(own skip: Boolean): Unit {
    for (label in mutableListOf("one", "two")) {
        println(label)
        if (skip) { continue }
        println("tail")
    }
}
fun main(): Unit { f(true); println("between"); f(false) }"#;
    let text = format!("package p\n{SOURCE}");
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("p/l02-mutable-list-string.ko", &text)
        } else {
            UnitSource::analyze("p/l02-mutable-list-string.ko", &text)
        };
        let unit = unit.expect("L02 original-language source");
        unit.assert_frontend_clean();
        assert!(unit.ownership().deferred().is_empty());
        let [plan] = unit.ownership().iterations() else {
            panic!("one actual iterator, not a guessed source");
        };
        let descriptor = plan.descriptor();
        let statement = descriptor.statement();
        let source = descriptor.source();
        assert_eq!(
            unit.types().sequential_iteration(statement),
            Some(descriptor)
        );
        assert_eq!(source.source_unit(), statement.source_unit());
        assert_eq!(
            descriptor.provider(),
            IterationProvider::Sequential(SequentialContainerKind::MutableList)
        );
        assert_eq!(descriptor.delivery(), ParameterMode::Borrow);
        assert_eq!(
            unit.types().types().get(descriptor.element_type()),
            Some(&UnitTypeKind::Builtin(BuiltinType::String))
        );
        assert_eq!(
            unit.types().expression_type(source),
            Some(descriptor.source_type())
        );
        assert_eq!(plan.source_access(), UnitIterationSourceAccess::Temporary);
        assert_eq!(plan.source(), Some(&UnitLoanTarget::Temporary(source)));
        let source_span = unit
            .parsed()
            .ast()
            .expressions()
            .get(source.expression())
            .unwrap()
            .span();
        assert_eq!(
            unit.sources().slice(source_span),
            Ok(r#"mutableListOf("one", "two")"#)
        );
        let UnitSequentialIterationBinding::Name(binding) = descriptor.binding() else {
            panic!("actual named element");
        };
        let [bound] = plan.bindings() else {
            panic!("one Shared element binding");
        };
        assert_eq!(bound.symbol(), *binding);
        assert_eq!(bound.kind(), OwnershipBindingKind::Shared);
        assert_eq!(
            unit.types().symbol_type(*binding),
            Some(descriptor.element_type())
        );
        let mut observed = [false; 3];
        for exit in plan.exits() {
            let tail = match exit.kind() {
                Exit::Fallthrough | Exit::Continue(_) => {
                    let index = usize::from(matches!(exit.kind(), Exit::Continue(_)));
                    assert!(!std::mem::replace(&mut observed[index], true));
                    if let Exit::Continue(jump) = exit.kind() {
                        assert_eq!(exit.point(), UnitDropPoint::ControlTransfer(jump));
                        let span = unit
                            .parsed()
                            .ast()
                            .expressions()
                            .get(jump.expression())
                            .unwrap()
                            .span();
                        assert_eq!(unit.sources().slice(span), Ok("continue"));
                    }
                    assert!(
                        super::super::literal_array_exits::enter_element_end(
                            exit.actions(),
                            statement,
                            *binding
                        )
                        .is_empty()
                    );
                    continue;
                }
                Exit::Exhaustion => {
                    assert!(!std::mem::replace(&mut observed[2], true));
                    assert_eq!(exit.point(), UnitDropPoint::LoopExit(statement));
                    exit.actions()
                }
                other => panic!("unexpected edge: {other:?}"),
            };
            assert!(matches!(tail,
                [Action::FinishProvider(finished), Action::EndSource(ended), Action::Drop(drop)]
                if *finished == statement && *ended == statement && drop.point() == exit.point()
                    && drop.target() == UnitDropTarget::Temporary(source)
                    && !drop.is_conditional_temporary()));
        }
        assert_eq!(observed, [true; 3]);

        let declaration = unit.declaration("f", SymbolKind::Function);
        let span = unit.declaration_span(declaration);
        assert_eq!(span.source_id(), source_span.source_id());
        assert!(span.start() <= source_span.start() && source_span.end() <= span.end());
        let entry = unit.declaration("main", SymbolKind::Function);
        let (((lowered, routes), completed), visited) = observe_partial(&[span], || {
            crate::ssa::unit_lower::compatibility_census::observe(|| {
                crate::ssa::refine::observe_routing(|| unit.lower_entry(entry))
            })
        });
        let (program, entry) = match lowered {
            Ok(value) => value,
            Err(error) => {
                println!(
                    "L02 rooted={rooted} lowering-rejected visited={visited} partial-refine={routes:?} partial-completed={completed:?} error={error:?}"
                );
                continue;
            }
        };
        crate::ssa::verify::verify_program(&program).expect("actual resulting SSA verifies");
        crate::llvm::render_verified_program_with_entry(&program, entry)
            .expect("actual resulting LLVM verifies");
        let module = program.module(entry.module()).unwrap();
        let functions = module
            .functions
            .iter()
            .filter(|f| f.origin == Origin::Source(span))
            .collect::<Vec<_>>();
        let [f] = functions.as_slice() else {
            panic!("one actual original worker");
        };
        let key = (f.name.clone(), span.start(), span.end());
        let paths = completed
            .iter()
            .filter_map(|(&path, rows)| rows.contains(&key).then_some(path))
            .collect::<Vec<_>>();
        let route = match paths.as_slice() {
            [] => "unclassified",
            [path] => *path,
            _ => panic!("ambiguous completed route for {key:?}: {paths:?}"),
        };
        assert_eq!(
            route == "refine",
            routes.contains(&f.name),
            "actual Refine and completed census disagree for {key:?}"
        );
        println!(
            "L02 rooted={rooted} worker={:?} span={span:?} key={key:?} actual-route={route} SSA/LLVM-verified visited={visited}",
            f.id
        );

        let constructs = f
            .instructions
            .iter()
            .filter(|i| {
                matches!(i.operation, Operation::ContainerConstruct { .. })
                    && i.origin.span() == source_span
            })
            .collect::<Vec<_>>();
        let [construct] = constructs.as_slice() else {
            panic!("one real provider at the authored source span");
        };
        let [EntityId::Value(owner)] = construct.results.as_slice() else {
            panic!("one actual temp owner");
        };
        let preheader = instructions(f, construct.block).unwrap();
        let root = preheader
            .iter()
            .find_map(|i| match (&i.operation, i.results.as_slice()) {
                (Operation::RootPlace { owner: actual }, [EntityId::Place(root)])
                    if actual == owner =>
                {
                    Some(*root)
                }
                _ => None,
            })
            .expect("exact temporary root");
        let source_loan = preheader
            .iter()
            .find_map(|i| match (&i.operation, i.results.as_slice()) {
                (
                    Operation::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    },
                    [loan @ EntityId::Loan(_)],
                ) if *place == root => Some(*loan),
                _ => None,
            })
            .expect("actual source Shared access");
        let element = f
            .instructions
            .iter()
            .find_map(|i| match (&i.operation, i.results.as_slice()) {
                (Operation::ContainerElementPlace { owner, .. }, [EntityId::Place(place)])
                    if from_same_producer(f, *owner, source_loan) =>
                {
                    Some(*place)
                }
                _ => None,
            })
            .expect("actual element place derived from the same provider");
        println!(
            "L02 actual-owner={owner:?} root={root:?} source-loan={source_loan:?} element={element:?}"
        );
        // Only the completed Refine route uses the existing exact ordinary
        // Array CFG oracle. Other paths report their actual cleanup tape.
        if route == "refine" {
            assert_sequential_provider_continue_and_exhaustion(f, *owner, root, &preheader, SOURCE);
        } else {
            for block in &f.blocks {
                let rows = instructions(f, block.id).unwrap();
                let physical = rows
                    .iter()
                    .filter(|i| {
                        matches!(
                            i.operation,
                            Operation::BorrowEnd { .. }
                                | Operation::Drop { .. }
                                | Operation::ContainerElementPlace { .. }
                        )
                    })
                    .map(|i| (i.origin.span(), &i.operation))
                    .collect::<Vec<_>>();
                println!(
                    "L02 actual-route={route} block={:?} cleanup-observed={physical:?} terminator={:?}",
                    block.id, block.terminator
                );
            }
        }
    }
}

//! An Int copy is read before disposing the temporary Array provider.

use crate::{
    native_tests::boxed_enum_tests::unit_source::UnitSource,
    ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::instructions,
        model::{EntityId, LoanKind, Operation, PlaceAccess, TerminatorKind},
        refine::observe_routing,
        refine_subset_tests::routing::from_same_producer,
        verify::verify_program,
    },
};
use lang_frontend::name_resolution::SymbolKind;

const WORKER: &str = r#"fun f(mode: Int): Int {
    for (item in arrayOf(7, 8, 9)) {
        if (item == 7) { continue }
        if (mode == 0) { return item }
        if (mode == 1) { break }
    }
    return 0
}"#;

const DRIVER: &str = r#"
fun main(): Unit {
    if (f(0) == 8) { println("value") }
    if (f(1) == 0) { println("break") }
    if (f(2) == 0) { println("exhausted") }
}
"#;

const FACTORY: &str = r#"fun make(seed: Int, next: Int): Array<Int> {
    println("make")
    return arrayOf(seed, next, 9)
}"#;

#[test]
fn literal_int_array_returns_the_live_element_before_closing_its_provider() {
    assert_int_value_return(&format!("{WORKER}\n{DRIVER}"), false, Operand::Element);
}

#[test]
fn factory_int_array_separates_argument_cleanup_from_element_value_return() {
    let worker = WORKER.replace("arrayOf(7, 8, 9)", "make(7, 8)");
    let source = format!("{FACTORY}\n{worker}\n{DRIVER}");
    assert_int_value_return(&source, true, Operand::Element);

    let named = worker.replace("make(7, 8)", "make(7, next = 8)");
    assert_ne!(named, worker);
    // The named operand must keep the same actual producer and early-exit cleanup.
    assert_int_value_return(
        &format!("{FACTORY}\n{named}\n{DRIVER}"),
        true,
        Operand::Element,
    );
}

#[derive(Clone, Copy)]
enum Operand {
    Element,
    Formal,
}

fn assert_int_value_return(source: &str, factory: bool, operand: Operand) {
    let stdout: &[u8] = if factory {
        b"make\nvalue\nmake\nbreak\nmake\nexhausted\n"
    } else {
        b"value\nbreak\nexhausted\n"
    };
    assert_int_value_return_with_stdout(source, factory, operand, stdout);
}

fn assert_int_value_return_with_stdout(
    source: &str,
    factory: bool,
    operand: Operand,
    expected_stdout: &[u8],
) {
    #[cfg(not(target_os = "macos"))]
    let _ = expected_stdout;
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("mixed-array-value-return.ko", source)
        } else {
            UnitSource::analyze("mixed-array-value-return.ko", source)
        }
        .unwrap();
        unit.assert_frontend_clean();
        let entry = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(entry));
        let (program, entry) = lowered.expect("ordinary lowering succeeds");
        verify_program(&program).unwrap();
        let functions = &program.module(entry.module()).unwrap().functions;
        let worker = functions.iter().find(|f| f.name.contains(".f.")).unwrap();
        let factory_id = factory.then(|| {
            functions
                .iter()
                .find(|f| f.name.contains(".make."))
                .unwrap()
                .id
        });
        assert!(
            routes.contains(&worker.name),
            "actual worker used {routes:?}"
        );

        let [(producer, owner)] = worker
            .instructions
            .iter()
            .filter_map(|instruction| {
                match (&instruction.operation, instruction.results.as_slice()) {
                    (Operation::ContainerConstruct { .. }, [owner @ EntityId::Value(_)])
                        if factory_id.is_none() =>
                    {
                        Some((instruction, *owner))
                    }
                    (
                        Operation::DirectCall {
                            callee,
                            receiver: None,
                            ..
                        },
                        [owner @ EntityId::Value(_)],
                    ) if factory_id == Some(*callee) => Some((instruction, *owner)),
                    _ => None,
                }
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one original temporary");
        };
        let (open, root) = worker
            .instructions
            .iter()
            .find_map(|instruction| {
                match (&instruction.operation, instruction.results.as_slice()) {
                    (Operation::RootPlace { owner: actual }, [EntityId::Place(place)])
                        if EntityId::Value(*actual) == owner =>
                    {
                        Some((instruction.id, *place))
                    }
                    _ => None,
                }
            })
            .expect("provider place of the original temporary");
        if let Operation::DirectCall { arguments, .. } = &producer.operation {
            let [EntityId::Loan(first), EntityId::Loan(second)] = arguments.as_slice() else {
                panic!("two real Borrow arguments");
            };
            assert_ne!(first, second);
            let prefix = instructions(worker, producer.block).unwrap();
            let dispatched = prefix
                .iter()
                .position(|inst| inst.id == producer.id)
                .unwrap();
            let opening = prefix.iter().position(|inst| inst.id == open).unwrap();
            for loan in [*first, *second] {
                let [ended] = prefix
                    .iter()
                    .enumerate()
                    .filter_map(|(i, inst)| {
                        (inst.operation == Operation::BorrowEnd { loan }).then_some(i)
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one exact preheader end for each Borrow argument");
                };
                assert!(dispatched < ended && ended < opening);
            }
        }
        let shared = |place| {
            worker
                .instructions
                .iter()
                .find_map(|instruction| {
                    match (&instruction.operation, instruction.results.as_slice()) {
                        (
                            Operation::BorrowBegin {
                                place: actual,
                                kind: LoanKind::Shared,
                            },
                            [loan @ EntityId::Loan(_)],
                        ) if *actual == place => Some(*loan),
                        _ => None,
                    }
                })
                .expect("real shared loan")
        };
        let source_loan = shared(root);
        let element = worker
            .instructions
            .iter()
            .find_map(|instruction| {
                match (&instruction.operation, instruction.results.as_slice()) {
                    (Operation::ContainerElementPlace { owner, .. }, [EntityId::Place(place)])
                        if from_same_producer(worker, *owner, source_loan) =>
                    {
                        Some(*place)
                    }
                    _ => None,
                }
            })
            .expect("element backed by that same provider");
        let element_loan = shared(element);
        let (read_loan, return_text) = match operand {
            Operand::Element => (element_loan, "return item"),
            Operand::Formal => {
                let entry = worker.block(worker.entry_block().unwrap()).unwrap();
                let [formal @ EntityId::Loan(_)] = entry.parameters.as_slice() else {
                    panic!("one imported Shared parameter loan");
                };
                assert_ne!(*formal, element_loan);
                assert_ne!(*formal, source_loan);
                assert!(!worker.instructions.iter().any(|inst| {
                    matches!(&inst.operation, Operation::BorrowEnd { loan }
                        if from_same_producer(worker, EntityId::Loan(*loan), *formal))
                }));
                (*formal, "return mode")
            }
        };
        let at = source.find(return_text).unwrap();
        let early = worker
            .blocks
            .iter()
            .find_map(|block| {
                let term = block.terminator.as_ref()?;
                let TerminatorKind::Return { values } = &term.kind else {
                    return None;
                };
                (term.origin.span().start() == at).then_some((block.id, values.as_slice()))
            })
            .expect("the original value-return terminator");
        let [returned] = early.1 else {
            panic!("one owned Int value")
        };
        let sequence = instructions(worker, early.0)
            .unwrap()
            .into_iter()
            .filter_map(|instruction| match &instruction.operation {
                Operation::Read {
                    source: PlaceAccess::Loan(loan),
                } if from_same_producer(worker, EntityId::Loan(*loan), read_loan)
                    && instruction.results.iter().any(|value| {
                        from_same_producer(worker, EntityId::Value(*returned), *value)
                    }) =>
                {
                    Some("read")
                }
                Operation::BorrowEnd { loan }
                    if from_same_producer(worker, EntityId::Loan(*loan), element_loan) =>
                {
                    Some("end element")
                }
                Operation::BorrowEnd { loan }
                    if from_same_producer(worker, EntityId::Loan(*loan), source_loan) =>
                {
                    Some("end source")
                }
                Operation::Drop { owner: released }
                    if from_same_producer(worker, EntityId::Value(*released), owner) =>
                {
                    Some("drop")
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(sequence, ["read", "end element", "end source", "drop"]);
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        #[cfg(target_os = "macos")]
        if !rooted {
            use crate::native_tests::boxed_enum_tests::{
                assert_success, run_counted_allocations_in_order,
            };
            let run = run_counted_allocations_in_order(&llvm, &[0, 1, 2]);
            assert_success(&run, expected_stdout);
        }
        #[cfg(not(target_os = "macos"))]
        assert!(!llvm.is_empty());
    }
}

#[test]
fn literal_int_array_copies_the_borrow_formal_before_closing_its_provider() {
    let worker = WORKER.replace("return item", "return mode");
    let driver = DRIVER.replace("f(0) == 8", "f(0) == 0");
    assert_int_value_return(&format!("{worker}\n{driver}"), false, Operand::Formal);
}

#[test]
fn literal_int_array_mixed_value_return_does_not_admit_other_return_operands() {
    let changed = WORKER.replace("return item", "return mode + 0");
    let (lowered, routed) = super::route(&changed);
    assert!(!routed, "a computed operand is outside this slice");
    verify_program(&lowered.expect("the previous route still handles this program")).unwrap();
}

const FACTORY_FORMAL_ORIGINAL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-cli/tests/fixtures/factory-array-formal-return/main.ko"
));

#[test]
fn factory_int_array_copies_the_borrow_formal_before_closing_its_provider() {
    // The exact public fixture has a visible break-vs-exhaustion oracle.
    // Independently require the ordinary Refine worker and real SSA cleanup
    // of its factory argument loans and provider, without ending the formal.
    assert_int_value_return_with_stdout(
        FACTORY_FORMAL_ORIGINAL,
        true,
        Operand::Formal,
        b"make\nvalue\nmake\nvisit\nbreak\nmake\nvisit\nvisit\nexhausted\n",
    );
}

#[test]
fn factory_int_array_mixed_value_return_does_not_admit_computed_operands() {
    let changed = FACTORY_FORMAL_ORIGINAL.replace("return mode", "return mode + 0");
    assert_ne!(changed, FACTORY_FORMAL_ORIGINAL);
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("factory-array-computed-return.ko", &changed)
        } else {
            UnitSource::analyze("factory-array-computed-return.ko", &changed)
        }
        .unwrap();
        unit.assert_frontend_clean();
        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.expect("the retained route still handles this program");
        verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let worker = module
            .functions
            .iter()
            .find(|function| function.name.contains(".f."))
            .unwrap();
        assert!(
            !routes.contains(&worker.name),
            "computed operand remains outside this slice"
        );
    }
}

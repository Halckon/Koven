//! Select the same live closure on two edges without constructing a new environment.
use super::*;

const SOURCE: &str = "fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, flag: Boolean) { var f: () -> Unit = { read(xs) }
f = if (flag) f else f
val used = f() }";

#[test]
fn conditional_self_selection_preserves_the_actual_borrowed_callable() {
    let unit = UnitSource::analyze("conditional-callable-reselection.ko", SOURCE).unwrap();
    unit.assert_frontend_clean();
    let (lowered, routes) = crate::ssa::refine::observe_routing(|| {
        unit.lower_entry(unit.declaration("run", SymbolKind::Function))
    });
    let (program, entry) = lowered.unwrap_or_else(|error| {
        panic!(
            "{error:?}; exact span {:?}; drops {:?}",
            error.span.and_then(|span| unit.sources().slice(span).ok()),
            unit.ownership().drops(),
        )
    });
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let run = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    assert!(routes.contains(&run.name), "{routes:?}");

    use crate::ssa::model::{LoanKind, PlaceAccess, TerminatorKind};
    let [EntityId::Value(original), flag] = run.blocks[0].parameters.as_slice() else {
        panic!(
            "actual List owner and Boolean parameter: {:?}",
            run.blocks[0].parameters
        );
    };
    let [(formed, closure, borrowed)] = run
        .instructions
        .iter()
        .filter_map(
            |instruction| match (&instruction.operation, instruction.results.as_slice()) {
                (Operation::ClosureConstruct { captures, .. }, [EntityId::Value(closure)]) => {
                    let [ClosureCaptureOperand::Shared(borrowed)] = captures.as_slice() else {
                        panic!("the sole environment borrows the original List");
                    };
                    Some((instruction, *closure, *borrowed))
                }
                _ => None,
            },
        )
        .collect::<Vec<_>>()[..]
    else {
        panic!("one closure formation, neither arm recreates it")
    };
    let [(place,)] = run
        .instructions
        .iter()
        .filter_map(
            |instruction| match (&instruction.operation, instruction.results.as_slice()) {
                (
                    Operation::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    },
                    [EntityId::Loan(loan)],
                ) if *loan == borrowed => Some((*place,)),
                _ => None,
            },
        )
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual acquisition of the captured source")
    };
    assert!(
        run.instructions
            .iter()
            .any(
                |instruction| instruction.operation == Operation::RootPlace { owner: *original }
                    && instruction.results == [EntityId::Place(place)]
            )
    );

    let [(invoke, invoked)] = run
        .instructions
        .iter()
        .filter_map(|instruction| match &instruction.operation {
            Operation::CallableInvoke {
                callable,
                arguments,
            } if arguments.is_empty() => Some((instruction, *callable)),
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one invocation of the selected environment")
    };
    assert_eq!(unit.sources().slice(invoke.origin.span()), Ok("f()"));
    let initial = run.block(formed.block).unwrap();
    let selected = run.block(invoke.block).unwrap();
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &initial.terminator.as_ref().unwrap().kind
    else {
        panic!("actual conditional selection after formation")
    };
    assert!(
        match flag {
            EntityId::Value(flag) => *condition == *flag,
            EntityId::Loan(flag) => run.instructions.iter().any(|instruction| {
                instruction.operation
                    == Operation::Read {
                        source: PlaceAccess::Loan(*flag),
                    }
                    && instruction.results == [EntityId::Value(*condition)]
            }),
            EntityId::Place(_) => false,
        },
        "the conditional must read the original flag"
    );

    assert_ne!(when_true.target, when_false.target);
    let drops = run
        .instructions
        .iter()
        .filter_map(|instruction| match &instruction.operation {
            Operation::Drop { owner } => Some((instruction, *owner)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [(holder_drop, holder), (backing_drop, backing)] = drops.as_slice() else {
        panic!("exact one holder and one backing owner cleanup")
    };
    assert_eq!(*holder, invoked);
    assert_eq!(
        (holder_drop.block, backing_drop.block),
        (invoke.block, invoke.block)
    );
    assert!(
        invoke.id.index() < holder_drop.id.index()
            && holder_drop.id.index() < backing_drop.id.index()
    );

    for selected_arm in [when_true, when_false] {
        let arm = run.block(selected_arm.target).unwrap();
        let TerminatorKind::Branch(outbound) = &arm.terminator.as_ref().unwrap().kind else {
            panic!("both arms continue to the invocation");
        };
        assert_eq!(outbound.target, selected.id);
        for (incoming, outgoing) in [(*original, *backing), (closure, invoked)] {
            let input_slot = selected_arm
                .arguments
                .iter()
                .position(|id| *id == EntityId::Value(incoming))
                .expect("formed owner reaches each actual arm");
            let output_slot = selected
                .parameters
                .iter()
                .position(|id| *id == EntityId::Value(outgoing))
                .expect("each arm supplies the owner cleaned after invocation");
            assert_eq!(outbound.arguments[output_slot], arm.parameters[input_slot]);
        }
    }

    let visible = SOURCE.replace(
        "fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"captured\") } }",
    );
    let executable =
        format!("{visible}\nfun entry(): Unit {{ run(listOf(7), true); run(listOf(7), false) }}");
    let llvm = crate::native_tests::boxed_enum_tests::lower_to_llvm(
        "conditional-callable-reselection.ko",
        &executable,
    );
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0, 1]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"captured\ncaptured\n");
}

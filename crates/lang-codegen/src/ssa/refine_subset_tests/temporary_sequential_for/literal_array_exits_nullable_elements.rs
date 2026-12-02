//! Nullable elements coverage, using the parent module fixtures.
use super::*;

#[test]
fn tagged_nullable_int_array_break_reads_real_element_then_retires_its_provider() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::{
            model::{EntityId, LoanKind, Operation, PlaceAccess, TerminatorKind},
            refine_subset_tests::routing::from_same_producer,
        },
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            UnitIterationExitKind as Exit,
        },
        type_checking::UnitSequentialIterationBinding,
    };
    let source = r#"fun make(own empty: Boolean): Array<Int?> {
    if (empty) { return arrayOf<Int?>() }
    return arrayOf<Int?>(0, null, 2)
}
fun f(): Unit {
    for (item in make(false)) {
        if (item == null) { println("null"); break }
        println("present")
    }
}
fun empty(): Unit {
    for (item in make(true)) {
        if (item == null) { println("unexpected null"); break }
        println("unexpected present")
    }
}
fun main(): Unit { f(); println("between"); empty(); println("done") }"#;
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("nullable-int-array-break.ko", source)
        } else {
            UnitSource::analyze("nullable-int-array-break.ko", source)
        }
        .unwrap();
        let plans = unit.ownership().iterations();
        assert_eq!(plans.len(), 2);
        for plan in plans {
            let descriptor = plan.descriptor();
            let provider = descriptor.statement();
            let UnitSequentialIterationBinding::Name(binding) = descriptor.binding() else {
                panic!("an actual element binding is needed");
            };
            let mut kinds = [false; 3];
            for edge in plan.exits() {
                let point = edge.point();
                let tail = match edge.kind() {
                    Exit::Fallthrough => {
                        assert!(!std::mem::replace(&mut kinds[0], true));
                        assert!(enter_element_end(edge.actions(), provider, *binding).is_empty());
                        continue;
                    }
                    Exit::Break(jump) => {
                        assert!(!std::mem::replace(&mut kinds[1], true));
                        assert_eq!(point, UnitDropPoint::ControlTransfer(jump));
                        assert_eq!(
                            unit.ownership().iteration_cleanup_at(point),
                            Some(edge.actions())
                        );
                        enter_element_end(edge.actions(), provider, *binding)
                    }
                    Exit::Exhaustion => {
                        assert!(!std::mem::replace(&mut kinds[2], true));
                        assert_eq!(point, UnitDropPoint::LoopExit(provider));
                        edge.actions()
                    }
                    other => panic!("unexpected exact exit {other:?}"),
                };
                assert!(
                    matches!(tail, [Action::FinishProvider(finished), Action::EndSource(source), Action::Drop(drop)]
                    if *finished == provider && *source == provider && drop.point() == point
                        && drop.target() == UnitDropTarget::Temporary(descriptor.source()) && !drop.is_conditional_temporary())
                );
            }
            assert_eq!(kinds, [true; 3]);
        }

        let entry = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(entry));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let make = module
            .functions
            .iter()
            .find(|f| f.name.contains(".make.d"))
            .unwrap();
        for name in [".f.d", ".empty.d"] {
            let f = module
                .functions
                .iter()
                .find(|f| f.name.contains(name))
                .unwrap();
            assert!(routes.contains(&f.name), "{routes:?}");
            let actual_factory = f
                .instructions
                .iter()
                .find(|i| {
                    matches!(i.operation,
                Operation::DirectCall { callee, .. } if callee == make.id)
                })
                .unwrap();
            let [array @ EntityId::Value(_)] = actual_factory.results.as_slice() else {
                panic!("actual owned array result");
            };
            let element = f
                .instructions
                .iter()
                .find_map(|row| match (&row.operation, row.results.as_slice()) {
                    (Operation::ContainerElementPlace { .. }, [EntityId::Place(place)]) => {
                        Some(*place)
                    }
                    _ => None,
                })
                .expect("real indexed element place");
            let actual_child = f
                .instructions
                .iter()
                .find_map(|row| match (&row.operation, row.results.as_slice()) {
                    (
                        Operation::BorrowBegin {
                            place,
                            kind: LoanKind::Shared,
                        },
                        [EntityId::Loan(loan)],
                    ) if *place == element => Some(*loan),
                    _ => None,
                })
                .expect("actual shared child loan");
            let read = f
                .instructions
                .iter()
                .find_map(|row| match (&row.operation, row.results.as_slice()) {
                    (
                        Operation::Read {
                            source: PlaceAccess::Loan(loan),
                        },
                        [value @ EntityId::Value(_)],
                    ) if from_same_producer(
                        f,
                        EntityId::Loan(*loan),
                        EntityId::Loan(actual_child),
                    ) =>
                    {
                        Some(*value)
                    }
                    _ => None,
                })
                .expect("copy of the tagged nullable element from its loan");
            // Ordinary scalar comparison emits a Boolean presence predicate;
            // it need not mint a payload loan as a NullableBranch would.
            let [predicate] = f
                .instructions
                .iter()
                .filter(|row| {
                    matches!(&row.operation,
                    Operation::NullableIsNull { owner }
                        if from_same_producer(f, EntityId::Value(*owner), read))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one null predicate of the actual copied element");
            };
            let [condition @ EntityId::Value(_)] = predicate.results.as_slice() else {
                panic!("actual Boolean null predicate");
            };
            assert!(matches!(
                f.block(predicate.block).unwrap().terminator.as_ref().map(|term| &term.kind),
                Some(TerminatorKind::Conditional { condition: branch, .. })
                    if from_same_producer(f, EntityId::Value(*branch), *condition)
            ));
            let drops = f
                .instructions
                .iter()
                .filter(|row| {
                    matches!(row.operation,
                Operation::Drop { owner } if from_same_producer(f, EntityId::Value(owner), *array))
                })
                .collect::<Vec<_>>();
            let [left, right] = drops.as_slice() else {
                panic!("exact break and exhaustion provider release sites");
            };
            assert_ne!(left.block, right.block);
        }
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        // 0 is Some, null ends the first iteration sequence, and an empty
        // source never enters the loop or allocates a physical backing buffer.
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[0]),
            b"present\nnull\nbetween\ndone\n",
        );
    }
}

#[test]
fn nullable_int_array_continue_and_return_transport_the_actual_element_copy() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::{
            model::{EntityId, LoanKind, Operation, PlaceAccess, TerminatorKind},
            refine_subset_tests::routing::from_same_producer,
        },
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            UnitIterationExitKind as Exit,
        },
        type_checking::UnitSequentialIterationBinding,
    };
    const HEADER: &str = r#"fun make(own firstNull: Boolean): Array<Int?> {
    if (firstNull) { return arrayOf<Int?>(null, 0) }
    return arrayOf<Int?>(0)
}
"#;
    let worker = r#"fun f(again: Boolean, own fallback: Int?): Int? {
    for (item in make(true)) {
        if (again) { println("skip"); continue }
        println("read")
        return item
    }
    return fallback
}"#;
    let present = worker
        .replace("fun f(", "fun present(")
        .replace("make(true)", "make(false)");
    let source = format!(
        r#"{HEADER}{worker}
{present}
fun main(): Unit {{
    val absent = f(false, 99)
    if (absent == null) {{ println("null") }}
    val exhausted = f(true, 99)
    if (exhausted!! == 99) {{ println("fallback") }}
    val zero = present(false, 99)
    if (zero!! == 0) {{ println("zero") }}
}}"#
    );
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("nullable-int-array-return.ko", &source)
        } else {
            UnitSource::analyze("nullable-int-array-return.ko", &source)
        }
        .unwrap();
        let plans = unit.ownership().iterations();
        assert_eq!(plans.len(), 2);
        for plan in plans {
            let descriptor = plan.descriptor();
            let provider = descriptor.statement();
            let UnitSequentialIterationBinding::Name(binding) = descriptor.binding() else {
                panic!("named iteration loan");
            };
            let mut seen = [false; 3];
            for exit in plan.exits() {
                let point = exit.point();
                let (slot, actions) = match exit.kind() {
                    Exit::Continue(jump) => {
                        assert_eq!(point, UnitDropPoint::ControlTransfer(jump));
                        assert_eq!(
                            unit.ownership().iteration_cleanup_at(point),
                            Some(exit.actions())
                        );
                        assert!(enter_element_end(exit.actions(), provider, *binding).is_empty());
                        assert!(!std::mem::replace(&mut seen[0], true));
                        continue;
                    }
                    Exit::Return(jump) => {
                        assert_eq!(point, UnitDropPoint::ControlTransfer(jump));
                        assert_eq!(
                            unit.ownership().iteration_cleanup_at(point),
                            Some(exit.actions())
                        );
                        (1, enter_element_end(exit.actions(), provider, *binding))
                    }
                    Exit::Exhaustion => {
                        assert_eq!(point, UnitDropPoint::LoopExit(provider));
                        (2, exit.actions())
                    }
                    kind => panic!("only exact Continue, Return and exhaustion allowed: {kind:?}"),
                };
                assert!(!std::mem::replace(&mut seen[slot], true));
                assert!(
                    matches!(actions, [Action::FinishProvider(finished), Action::EndSource(ended), Action::Drop(drop)]
                    if *finished == provider && *ended == provider && drop.point() == point
                        && drop.target() == UnitDropTarget::Temporary(descriptor.source()) && !drop.is_conditional_temporary())
                );
            }
            assert_eq!(seen, [true; 3]);
        }

        let entry = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(entry));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let make = module
            .functions
            .iter()
            .find(|f| f.name.contains(".make.d"))
            .unwrap();
        for name in [".f.d", ".present.d"] {
            let f = module
                .functions
                .iter()
                .find(|f| f.name.contains(name))
                .unwrap();
            assert!(routes.contains(&f.name), "{routes:?}");
            let array = f
                .instructions
                .iter()
                .find_map(|row| match (&row.operation, row.results.as_slice()) {
                    (Operation::DirectCall { callee, .. }, [owner @ EntityId::Value(_)])
                        if *callee == make.id =>
                    {
                        Some(*owner)
                    }
                    _ => None,
                })
                .unwrap();
            let root = f
                .instructions
                .iter()
                .find_map(|row| match (&row.operation, row.results.as_slice()) {
                    (Operation::RootPlace { owner }, [EntityId::Place(place)])
                        if from_same_producer(f, EntityId::Value(*owner), array) =>
                    {
                        Some(*place)
                    }
                    _ => None,
                })
                .unwrap();
            let source_loan = f
                .instructions
                .iter()
                .find_map(|row| match (&row.operation, row.results.as_slice()) {
                    (
                        Operation::BorrowBegin {
                            place,
                            kind: LoanKind::Shared,
                        },
                        [loan @ EntityId::Loan(_)],
                    ) if *place == root => Some(*loan),
                    _ => None,
                })
                .unwrap();
            let child =
                f.instructions
                    .iter()
                    .find_map(|row| match (&row.operation, row.results.as_slice()) {
                        (
                            Operation::ContainerElementPlace { owner, .. },
                            [EntityId::Place(place)],
                        ) if from_same_producer(f, *owner, source_loan) => Some(*place),
                        _ => None,
                    })
                    .unwrap();
            let loan = f
                .instructions
                .iter()
                .find_map(|row| match (&row.operation, row.results.as_slice()) {
                    (
                        Operation::BorrowBegin {
                            place,
                            kind: LoanKind::Shared,
                        },
                        [loan @ EntityId::Loan(_)],
                    ) if *place == child => Some(*loan),
                    _ => None,
                })
                .unwrap();
            let early = f
                .blocks
                .iter()
                .find(|block| {
                    block.terminator.as_ref().is_some_and(|term| {
                        unit.sources().slice(term.origin.span()).ok() == Some("return item")
                    })
                })
                .expect("actual typed element Return");
            let TerminatorKind::Return { values } = &early.terminator.as_ref().unwrap().kind else {
                panic!("actual return of the element copy");
            };
            let [returned] = values.as_slice() else {
                panic!("one copy");
            };
            let cleanup = early
                .instructions
                .iter()
                .filter_map(|id| {
                    let row = f.instruction(*id).unwrap();
                    match row.operation {
                        Operation::Read {
                            source: PlaceAccess::Loan(read),
                        } if from_same_producer(f, EntityId::Loan(read), loan)
                            && row.results.iter().any(|value| {
                                from_same_producer(f, EntityId::Value(*returned), *value)
                            }) =>
                        {
                            Some("copy")
                        }
                        Operation::BorrowEnd { loan: ended }
                            if from_same_producer(f, EntityId::Loan(ended), loan) =>
                        {
                            Some("end element")
                        }
                        Operation::BorrowEnd { loan: ended }
                            if from_same_producer(f, EntityId::Loan(ended), source_loan) =>
                        {
                            Some("end source")
                        }
                        Operation::Drop { owner }
                            if from_same_producer(f, EntityId::Value(owner), array) =>
                        {
                            Some("array")
                        }
                        _ => None,
                    }
                })
                .collect::<Vec<_>>();
            assert_eq!(cleanup, ["copy", "end element", "end source", "array"]);
        }
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[0, 1, 2]),
            b"read\nnull\nskip\nskip\nfallback\nread\nzero\n",
        );
    }
}

//! Caller loans coverage, using the parent module fixtures.
use super::*;

#[test]
fn conformance_p46_caller_retires_the_constructed_owner_after_its_final_borrow() {
    #[cfg(target_os = "macos")]
    use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};
    const SOURCE: &str =
        include_str!("../../../../../conformance/probes/p46_string_field_class.ko");
    let unit = UnitSource::analyze_rooted("p46_string_field_class.ko", SOURCE).unwrap();
    let owned = unit.ownership();
    let [plan] = owned.construction_plans() else {
        panic!("one real local class construction");
    };
    assert!(plan.root_obligation().is_some());
    let end = owned
        .direct_call_loan_ends()
        .iter()
        .find(|end| matches!(end.loan().target(), UnitLoanTarget::Place(place) if place.is_root()))
        .expect("actual caller normal argument End");
    let UnitLoanTarget::Place(root) = end.loan().target() else {
        unreachable!()
    };
    let [drop] = owned
        .drops()
        .iter()
        .filter(|drop| drop.point() == end.point())
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual same-call Drop");
    };
    assert_eq!(drop.target(), UnitDropTarget::Named(root.root()));
    assert_eq!(unit.sources().slice(drop.value_origin()), Ok("p"));

    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.expect("ordinary p46");
    let module = program.module(entry.module()).unwrap();
    let f = module.function(entry).unwrap();
    let callee = module
        .functions
        .iter()
        .find(|f| f.name.contains(".describe."))
        .unwrap();
    assert!(
        routes.contains(&f.name) && routes.contains(&callee.name),
        "{routes:?}"
    );
    let allocations = f
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::HeapAllocate { .. }))
        .collect::<Vec<_>>();
    let [allocation] = allocations.as_slice() else {
        panic!("one real heap owner");
    };
    let [EntityId::Value(person)] = allocation.results.as_slice() else {
        panic!("actual allocated Person");
    };
    let calls = f
        .instructions
        .iter()
        .filter(
            |i| matches!(i.operation, Operation::DirectCall { callee: id, .. } if id == callee.id),
        )
        .collect::<Vec<_>>();
    let [call] = calls.as_slice() else {
        panic!("describe dispatched exactly once");
    };
    let Operation::DirectCall {
        arguments,
        receiver: None,
        ..
    } = &call.operation
    else {
        unreachable!()
    };
    let [EntityId::Loan(loan)] = arguments.as_slice() else {
        panic!("ordinary borrowed parameter, not an owner ABI");
    };
    let rows = f
        .block(call.block)
        .unwrap()
        .instructions
        .iter()
        .map(|&id| f.instruction(id).unwrap())
        .collect::<Vec<_>>();
    let (begin_at, begin) = rows
        .iter()
        .enumerate()
        .find(|(_, i)| i.results.as_slice() == [EntityId::Loan(*loan)])
        .unwrap();
    let Operation::BorrowBegin {
        place,
        kind: LoanKind::Shared,
    } = begin.operation
    else {
        panic!("actual short shared loan");
    };
    let (root_at, root) = rows
        .iter()
        .enumerate()
        .find(|(_, i)| i.results.as_slice() == [EntityId::Place(place)])
        .unwrap();
    let Operation::RootPlace { owner: sent } = root.operation else {
        panic!("actual source owner");
    };
    assert!(super::super::routing::from_same_producer(
        f,
        EntityId::Value(sent),
        EntityId::Value(*person)
    ));
    let dispatched_at = rows.iter().position(|i| i.id == call.id).unwrap();
    let [(ended_at, _)] = rows
        .iter()
        .enumerate()
        .filter(|(_, i)| i.operation == Operation::BorrowEnd { loan: *loan })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual unique end");
    };
    let [(dropped_at, _)] = rows
        .iter()
        .enumerate()
        .filter(|(_, i)| i.operation == Operation::Drop { owner: sent })
        .collect::<Vec<_>>()[..]
    else {
        panic!("same physical owner dropped exactly once");
    };
    assert!(
        root_at < begin_at
            && begin_at < dispatched_at
            && dispatched_at < ended_at
            && ended_at < dropped_at
    );
    crate::ssa::verify::verify_program(&program).unwrap();
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    #[cfg(target_os = "macos")]
    assert_success(&run_counted_allocations_in_order(&llvm, &[0]), b"ann\n");
    #[cfg(not(target_os = "macos"))]
    assert!(!llvm.is_empty());

    let reused = SOURCE.replace("describe(p) }", "describe(p); describe(p) }");
    assert_ne!(SOURCE, reused);
    let unit = UnitSource::analyze_rooted("p46_string_field_class.ko", &reused).unwrap();
    let owned = unit.ownership();
    let mut ends = owned
        .direct_call_loan_ends()
        .iter()
        .filter(
            |end| matches!(end.loan().target(), UnitLoanTarget::Place(place) if place.is_root()),
        )
        .collect::<Vec<_>>();
    ends.sort_by_key(|end| end.loan().end_span().start());
    let [first, second] = ends.as_slice() else {
        panic!("two real, distinct Borrows");
    };
    assert!(
        owned
            .drops()
            .iter()
            .all(|drop| drop.point() != first.point())
    );
    assert!(
        owned
            .drops()
            .iter()
            .any(|drop| drop.point() == second.point())
    );
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    assert!(
        !routes.iter().any(|name| name.contains(".main.d")),
        "{routes:?}"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal subsequent Borrow").0).unwrap();
}

#[test]
fn conformance_x03_observer_uses_imported_string_loan_without_reopening_or_ending_it() {
    use crate::ssa::model::{EntityType, TerminatorKind};
    const SOURCE: &str =
        include_str!("../../../../../conformance/probes/x03_if_call_borrow_arg.ko");
    let unit = UnitSource::analyze_rooted("x03_if_call_borrow_arg.ko", SOURCE).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let observer = unit.declaration("observe", SymbolKind::Function);
    let span = unit.declaration_span(observer);
    let owned = unit.ownership();
    let [formal] = owned.bindings() else {
        panic!("actual imported observer parameter");
    };
    let loan = owned
        .loans()
        .iter()
        .find(|row| {
            row.end_span().source_id() == span.source_id()
                && row.end_span().start() > span.start()
                && row.end_span().end() <= span.end()
        })
        .expect("actual print loan source qualification");
    assert!(matches!(loan.target(), UnitLoanTarget::Place(place)
        if place.is_root() && place.root() == formal.symbol()));
    assert!(
        owned
            .direct_call_loan_ends()
            .iter()
            .all(|end| end.loan() != loan)
    );
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.unwrap();
    let module = program.module(entry.module()).unwrap();
    let observer = module
        .functions
        .iter()
        .find(|f| f.origin.span() == span)
        .unwrap();
    assert!(routes.contains(&observer.name), "{routes:?}");
    let block = observer.block(observer.entry_block().unwrap()).unwrap();
    let [formal @ EntityId::Loan(imported)] = block.parameters.as_slice() else {
        panic!("actual existing shared String ABI");
    };
    assert!(matches!(
        observer.entity(*formal).unwrap().ty,
        EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        }
    ));
    let [print] = observer.instructions.as_slice() else {
        panic!("no local borrow/drop instructions");
    };
    assert_eq!(print.operation, Operation::PrintString { value: *imported });
    assert!(
        observer
            .blocks
            .iter()
            .any(|b| matches!(&b.terminator.as_ref().unwrap().kind,
        TerminatorKind::Return { values } if values.is_empty()))
    );
    crate::ssa::verify::verify_program(&program).unwrap();
    let dir = TestDirectory::create();
    let object = dir.join("x03.o");
    let exe = dir.join("x03");
    crate::llvm::emit_verified_object(
        &program,
        unit.sources(),
        NativeEntryPlan::NoArguments { function: entry },
        &object,
    )
    .unwrap();
    let linked = Command::new(crate::test_support::clang())
        .arg(&object)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(linked.status.success(), "{linked:?}");
    let run = Command::new(exe).output().unwrap();
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"obs\ndone\n");

    let twice = SOURCE.replace("println(s)", "println(s); println(s)");
    assert_ne!(SOURCE, twice);
    let unit = UnitSource::analyze_rooted("x03_if_call_borrow_arg.ko", &twice).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    assert!(
        !routes.iter().any(|name| name.contains(".observe.d")),
        "{routes:?}"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal repeated imported observer").0)
        .unwrap();
}

#[test]
fn conformance_p11_caller_borrows_constructed_owner_to_static_generic_instance() {
    #[cfg(target_os = "macos")]
    use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};
    const SOURCE: &str = include_str!("../../../../../conformance/probes/p11_interface_bound.ko");
    let unit = UnitSource::analyze_rooted("p11_interface_bound.ko", SOURCE).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let greet = unit.declaration("greet", SymbolKind::Function);
    let greet_span = unit.declaration_span(greet);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.unwrap();
    let module = program.module(entry.module()).unwrap();
    let f = module.function(entry).unwrap();
    assert!(routes.contains(&f.name), "{routes:?}");
    let [worker] = module
        .functions
        .iter()
        .filter(|f| f.origin.span() == greet_span)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual concrete greet instance");
    };
    assert!(worker.name.contains(".greet.d") && worker.name.contains(".t"));
    let [end] = unit
        .ownership()
        .direct_call_loan_ends()
        .iter()
        .filter(|end| unit.sources().slice(end.loan().end_span()) == Ok("greet(Dog())"))
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual normal caller End");
    };
    let UnitLoanTarget::Temporary(root) = end.loan().target() else {
        unreachable!()
    };
    assert_eq!(end.point(), UnitDropPoint::CallReturn(end.loan().call()));
    assert!(unit.ownership().drops().iter().any(|drop| {
        drop.point() == end.point() && drop.target() == UnitDropTarget::Temporary(*root)
    }));

    let [call] = f
        .instructions
        .iter()
        .filter(|i| {
            matches!(i.operation,
        Operation::DirectCall { callee, .. } if callee == worker.id)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual generic static direct call");
    };
    let Operation::DirectCall {
        receiver: None,
        arguments,
        ..
    } = &call.operation
    else {
        unreachable!()
    };
    let [EntityId::Loan(loan)] = arguments.as_slice() else {
        panic!("same Borrow ABI");
    };
    let [allocated] = f
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::HeapAllocate { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual Dog allocation");
    };
    let [allocated_owner @ EntityId::Value(_)] = allocated.results.as_slice() else {
        unreachable!()
    };
    let rows = f
        .block(call.block)
        .unwrap()
        .instructions
        .iter()
        .map(|&id| f.instruction(id).unwrap())
        .collect::<Vec<_>>();
    let (before, begin) = rows
        .iter()
        .enumerate()
        .find(|(_, row)| row.results.as_slice() == [EntityId::Loan(*loan)])
        .unwrap();
    let Operation::BorrowBegin {
        kind: LoanKind::Shared,
        place,
    } = begin.operation
    else {
        panic!("actual short borrowed owner");
    };
    let root = rows
        .iter()
        .find(|r| r.results.as_slice() == [EntityId::Place(place)])
        .unwrap();
    let Operation::RootPlace { owner: sent } = root.operation else {
        unreachable!()
    };
    assert!(super::super::routing::from_same_producer(
        f,
        EntityId::Value(sent),
        *allocated_owner
    ));
    let dispatched = rows.iter().position(|row| row.id == call.id).unwrap();
    let [ended] = rows
        .iter()
        .enumerate()
        .filter_map(|(i, row)| (row.operation == Operation::BorrowEnd { loan: *loan }).then_some(i))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one physical normal End");
    };
    let [dropped] = rows
        .iter()
        .enumerate()
        .filter_map(|(i, row)| (row.operation == Operation::Drop { owner: sent }).then_some(i))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one same-owner Drop");
    };
    assert!(before < dispatched && dispatched < ended && ended < dropped);
    crate::ssa::verify::verify_program(&program).unwrap();
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    #[cfg(target_os = "macos")]
    assert_success(&run_counted_allocations_in_order(&llvm, &[0]), b"dog\n");
    #[cfg(not(target_os = "macos"))]
    assert!(!llvm.is_empty());

    let opaque = format!(
        "fun makeDog(): Dog = Dog()\n{}",
        SOURCE.replace("greet(Dog())", "greet(makeDog())")
    );
    assert_ne!(SOURCE, opaque);
    let unit = UnitSource::analyze_rooted("p11_interface_bound.ko", &opaque).unwrap();
    assert!(
        unit.ownership()
            .direct_call_loan_ends()
            .iter()
            .all(|end| unit.sources().slice(end.loan().end_span()) != Ok("greet(makeDog())"))
    );
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    assert!(
        !routes.iter().any(|name| name.contains(".main.d")),
        "{routes:?}"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal non-construction temporary").0)
        .unwrap();
}

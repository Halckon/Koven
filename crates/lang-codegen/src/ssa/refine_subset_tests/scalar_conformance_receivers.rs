//! Conformance receivers coverage, using the parent module fixtures.

#[test]
fn conformance_shared_class_static_string_methods_keep_the_imported_loan() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{
            model::{EntityId, EntityType, LoanKind, Operation, TerminatorKind},
            refine::observe_routing,
        },
    };
    use lang_frontend::name_resolution::SymbolKind;

    const BOUND: &str = include_str!("../../../../../conformance/probes/p11_interface_bound.ko");
    const STATIC: &str = include_str!("../../../../../conformance/probes/q16_interface_static.ko");
    const DELEGATED: &str =
        include_str!("../../../../../conformance/probes/z08_interface_delegation.ko");
    let effectful = STATIC.replace(r#"= "dog""#, r#"{ println("entered"); return "dog" }"#);
    assert_ne!(STATIC, effectful);
    for (file, source, method, stdout, refined) in [
        ("p11_interface_bound.ko", BOUND, ".Dog.name.", "dog", true),
        ("q16_interface_static.ko", STATIC, ".Dog.name.", "dog", true),
        (
            "z08_interface_delegation.ko",
            DELEGATED,
            ".BaseGreeter.label.",
            "delegated",
            true,
        ),
        (
            "q16_interface_static.ko",
            effectful.as_str(),
            ".Dog.name.",
            "dog",
            false,
        ),
    ] {
        let unit = UnitSource::analyze_rooted(file, source).unwrap();
        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let methods = module
            .functions
            .iter()
            .filter(|f| f.name.contains(method))
            .collect::<Vec<_>>();
        let [worker] = methods.as_slice() else {
            panic!("{file}: one actual receiver method");
        };
        assert_eq!(routes.contains(&worker.name), refined, "{routes:?}");
        // p11's callers have separate concrete-specialization proofs.
        if refined && file != "p11_interface_bound.ko" {
            assert!(
                routes.contains(&module.function(entry).unwrap().name),
                "{routes:?}"
            );
        }
        crate::ssa::verify::verify_program(&program).unwrap();
        if !refined {
            continue;
        }
        let [block] = worker.blocks.as_slice() else {
            panic!("pure static return is straight-line");
        };
        assert!(matches!(block.parameters.as_slice(), [EntityId::Loan(_)]));
        assert!(matches!(
            worker.receiver,
            Some(EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            })
        ));
        let rows = block
            .instructions
            .iter()
            .map(|&id| worker.instruction(id).unwrap())
            .collect::<Vec<_>>();
        let [literal] = rows.as_slice() else {
            panic!("no reopen, read, or close of the imported loan");
        };
        assert!(
            matches!(&literal.operation, Operation::StringLiteral { bytes, .. } if bytes.as_slice() == stdout.as_bytes())
        );
        let [EntityId::Value(owned)] = literal.results.as_slice() else {
            panic!("one actual String owner");
        };
        assert!(
            matches!(&block.terminator.as_ref().unwrap().kind, TerminatorKind::Return { values }
            if values.as_slice() == [*owned])
        );
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        #[cfg(target_os = "macos")]
        {
            use std::process::Command;
            let dir = crate::native_tests::TestDirectory::create();
            let ir = dir.join("method.ll");
            let exe = dir.join("method");
            std::fs::write(&ir, llvm).unwrap();
            let link = Command::new(crate::test_support::ir_clang())
                .arg(&ir)
                .arg("-o")
                .arg(&exe)
                .output()
                .unwrap();
            assert!(link.status.success(), "{link:?}");
            let run = Command::new(exe).output().unwrap();
            crate::native_tests::boxed_enum_tests::assert_success(
                &run,
                format!("{stdout}\n").as_bytes(),
            );
        }
        #[cfg(not(target_os = "macos"))]
        assert!(!llvm.is_empty(), "{file}");
    }
}

#[test]
fn conformance_builtin_error_static_message_borrows_until_actual_abort() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{
            model::{AbortReason, EntityId, LoanKind, Operation, TerminatorKind},
            refine::observe_routing,
        },
    };
    use lang_frontend::name_resolution::SymbolKind;
    const SOURCE: &str = include_str!("../../../../../conformance/probes/p45_abort_message.ko");
    let unit = UnitSource::analyze_rooted("p45_abort_message.ko", SOURCE).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.unwrap();
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    assert!(routes.contains(&function.name), "{routes:?}");

    let [block] = function.blocks.as_slice() else {
        panic!("message evaluated on one fatal edge");
    };
    let abort = block.terminator.as_ref().unwrap();
    assert!(matches!(abort.kind, TerminatorKind::Abort));
    let Some(AbortReason::Error { message }) = &abort.abort else {
        panic!("actual message loan");
    };
    let rows = block
        .instructions
        .iter()
        .map(|&id| function.instruction(id).unwrap())
        .collect::<Vec<_>>();
    let [literal, root, begin] = rows.as_slice() else {
        panic!("no early End, Drop, or synthetic dispatch: {rows:?}");
    };
    assert!(
        matches!(&literal.operation, Operation::StringLiteral { bytes, .. } if bytes.as_slice() == b"boom")
    );
    let [EntityId::Value(owner)] = literal.results.as_slice() else {
        panic!("real temporary owner");
    };
    assert_eq!(root.operation, Operation::RootPlace { owner: *owner });
    let [EntityId::Place(place)] = root.results.as_slice() else {
        panic!("real message storage");
    };
    assert_eq!(
        begin.operation,
        Operation::BorrowBegin {
            place: *place,
            kind: LoanKind::Shared
        }
    );
    assert_eq!(begin.results.as_slice(), [EntityId::Loan(*message)]);
    crate::ssa::verify::verify_program(&program).unwrap();
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    #[cfg(target_os = "macos")]
    {
        use std::{os::unix::process::ExitStatusExt, process::Command};
        let dir = crate::native_tests::TestDirectory::create();
        let ir = dir.join("abort.ll");
        let exe = dir.join("abort");
        std::fs::write(&ir, llvm).unwrap();
        let link = Command::new(crate::test_support::ir_clang())
            .arg(&ir)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(link.status.success(), "{link:?}");
        let run = Command::new(exe)
            .current_dir(dir.join("."))
            .output()
            .unwrap();
        assert_eq!(run.status.signal(), Some(6), "{run:?}");
        assert!(run.stdout.is_empty(), "{run:?}");
        assert_eq!(run.stderr, b"abort: boom\n");
    }
    #[cfg(not(target_os = "macos"))]
    assert!(!llvm.is_empty());

    let computed = format!(
        "fun message(): String = \"boom\"\n{}",
        SOURCE.replace(r#"error("boom")"#, "error(message())"),
    );
    let unit = UnitSource::analyze_rooted("p45_abort_message.ko", &computed).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    assert!(
        !routes.iter().any(|name| name.contains(".main.d")),
        "{routes:?}"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal computed-message neighbor").0)
        .unwrap();
}

#[test]
fn conformance_value_class_call_arithmetic_forwards_the_imported_shared_receiver() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{
            model::{
                AbortReason, CheckedArithmeticOperator, EntityId, EntityType, LoanKind, Operation,
                TerminatorKind,
            },
            refine::observe_routing,
        },
    };
    use lang_frontend::name_resolution::SymbolKind;

    const SOURCE: &str =
        include_str!("../../../../../conformance/probes/t09_vmethod_calls_method.ko");
    let overflow = SOURCE.replace("V(1).quad()", "V(600000000).quad()");
    let opaque = format!(
        "fun factor(): Int {{ println(\"factor\"); return 2 }}\n{}",
        SOURCE.replace("this.dbl() * 2", "this.dbl() * factor()")
    );
    assert_ne!(SOURCE, overflow);
    assert!(opaque.contains("this.dbl() * factor()"));
    for (source, refined, overflows) in [
        (SOURCE, true, false),
        (overflow.as_str(), true, true),
        (opaque.as_str(), false, false),
    ] {
        let unit = UnitSource::analyze_rooted("t09_vmethod_calls_method.ko", source).unwrap();
        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let find = |method: &str| {
            module
                .functions
                .iter()
                .find(|f| f.name.contains(method))
                .unwrap()
        };
        let (quad, dbl) = (find(".V.quad."), find(".V.dbl."));
        assert_eq!(routes.contains(&quad.name), refined, "{routes:?}");
        assert!(routes.contains(&dbl.name), "{routes:?}");
        crate::ssa::verify::verify_program(&program).unwrap();
        if !refined {
            continue;
        }
        assert!(
            routes.contains(&module.function(entry).unwrap().name),
            "{routes:?}"
        );
        let start = quad.block(quad.entry_block().unwrap()).unwrap();
        let [incoming @ EntityId::Loan(loan)] = start.parameters.as_slice() else {
            panic!("one actual incoming Shared receiver");
        };
        assert!(matches!(
            quad.entity(*incoming).unwrap().ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            }
        ));
        assert_eq!(quad.receiver, Some(quad.entity(*incoming).unwrap().ty));
        let calls = quad
            .instructions
            .iter()
            .filter(|r| matches!(r.operation, Operation::DirectCall { .. }))
            .collect::<Vec<_>>();
        let [call] = calls.as_slice() else {
            panic!("one actual forwarded call");
        };
        assert!(
            matches!(&call.operation, Operation::DirectCall { callee, receiver: Some(EntityId::Loan(actual)), arguments }
            if *callee == dbl.id && actual == loan && arguments.is_empty())
        );
        let [EntityId::Value(call_value)] = call.results.as_slice() else {
            panic!("actual scalar result");
        };
        let operations = quad
            .instructions
            .iter()
            .filter(|r| {
                matches!(r.operation,
            Operation::CheckedArithmetic { operator: CheckedArithmeticOperator::Multiply, left, .. }
            if left == *call_value)
            })
            .collect::<Vec<_>>();
        let [multiply] = operations.as_slice() else {
            panic!("actual call result feeds checked multiply");
        };
        let [EntityId::Value(product), EntityId::Value(failed)] = multiply.results.as_slice()
        else {
            panic!("real checked result and failure predicate");
        };
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &quad
            .block(multiply.block)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap()
            .kind
        else {
            panic!("checked multiply must branch");
        };
        assert_eq!(condition, failed);
        assert!(matches!(
            quad.block(when_true.target)
                .unwrap()
                .terminator
                .as_ref()
                .unwrap()
                .abort,
            Some(AbortReason::CheckedArithmetic {
                operator: CheckedArithmeticOperator::Multiply,
                ..
            })
        ));
        let mut cursor = when_false.target;
        let mut visited = std::collections::BTreeSet::new();
        loop {
            assert!(visited.insert(cursor));
            match &quad
                .block(cursor)
                .unwrap()
                .terminator
                .as_ref()
                .unwrap()
                .kind
            {
                TerminatorKind::Branch(edge) => cursor = edge.target,
                TerminatorKind::Return { values } => {
                    let [returned] = values.as_slice() else {
                        panic!("one actual scalar result");
                    };
                    assert!(super::super::routing::from_same_producer(
                        quad,
                        EntityId::Value(*returned),
                        EntityId::Value(*product)
                    ));
                    break;
                }
                other => panic!("never substitute an unrelated result: {other:?}"),
            }
        }
        assert!(quad.instructions.iter().all(|row| !matches!(
            row.operation,
            Operation::BorrowBegin { .. }
                | Operation::BorrowEnd { .. }
                | Operation::SharedReborrow { .. }
                | Operation::Drop { .. }
        )));
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        #[cfg(target_os = "macos")]
        {
            use std::{os::unix::process::ExitStatusExt, process::Command};
            let dir = crate::native_tests::TestDirectory::create();
            let ir = dir.join("vmethod.ll");
            let exe = dir.join("vmethod");
            std::fs::write(&ir, llvm).unwrap();
            let link = Command::new(crate::test_support::ir_clang())
                .arg(&ir)
                .arg("-o")
                .arg(&exe)
                .output()
                .unwrap();
            assert!(link.status.success(), "{link:?}");
            let run = Command::new(exe)
                .current_dir(dir.join("."))
                .output()
                .unwrap();
            if overflows {
                assert_eq!(run.status.signal(), Some(6), "{run:?}");
                assert!(run.stdout.is_empty(), "{run:?}");
                assert_eq!(run.stderr, b"abort: integer overflow in *\n");
            } else {
                crate::native_tests::boxed_enum_tests::assert_success(&run, b"vmethod-chain\n");
            }
        }
        #[cfg(not(target_os = "macos"))]
        assert!(!llvm.is_empty(), "overflows={overflows}");
    }
}

#[test]
fn conformance_q16_receiver_and_produced_string_retire_as_distinct_owners() {
    use crate::{
        llvm::entry::NativeEntryPlan,
        native_tests::{TestDirectory, boxed_enum_tests::unit_source::UnitSource},
        ssa::{
            model::{EntityId, LoanKind, Operation},
            refine::observe_routing,
        },
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{UnitDropPoint, UnitDropTarget, UnitLoanTarget},
    };
    use std::process::Command;

    const SOURCE: &str = include_str!("../../../../../conformance/probes/q16_interface_static.ko");
    let unit = UnitSource::analyze_rooted("q16_interface_static.ko", SOURCE).unwrap();
    let owned = unit.ownership();
    let [outer] = owned.direct_call_loan_ends() else {
        panic!("one exact outer normal End");
    };
    let print_loan = outer.loan();
    let producer = print_loan.argument();
    assert_eq!(print_loan.target(), &UnitLoanTarget::Temporary(producer));
    assert_eq!(outer.point(), UnitDropPoint::CallReturn(print_loan.call()));
    let [inner] = owned.receiver_call_return_ends() else {
        panic!("one exact receiver End");
    };
    assert_eq!(inner.point(), UnitDropPoint::CallReturn(producer));
    let lang_frontend::ownership_checking::UnitReceiverOwnershipTarget::Place(place) =
        inner.receiver().target()
    else {
        panic!("actual named receiver");
    };
    let [class_drop, string_drop] = owned.drops() else {
        panic!("distinct receiver and result Drops");
    };
    assert_eq!(class_drop.target(), UnitDropTarget::Named(place.root()));
    assert_eq!(class_drop.point(), inner.point());
    assert_eq!(string_drop.target(), UnitDropTarget::Temporary(producer));
    assert_eq!(string_drop.point(), outer.point());

    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.expect("ordinary q16");
    let module = program.module(entry.module()).unwrap();
    let f = module.function(entry).unwrap();
    let method = module
        .functions
        .iter()
        .find(|f| f.name.contains(".Dog.name."))
        .unwrap();
    assert!(
        routes.contains(&f.name) && routes.contains(&method.name),
        "{routes:?}"
    );
    let call = f
        .instructions
        .iter()
        .find(|row| {
            matches!(row.operation,
        Operation::DirectCall { callee, .. } if callee == method.id)
        })
        .unwrap();
    let Operation::DirectCall {
        receiver: Some(EntityId::Loan(receiver)),
        ..
    } = call.operation
    else {
        panic!("actual existing Shared receiver ABI");
    };
    let [EntityId::Value(text)] = call.results.as_slice() else {
        panic!("actual returned String");
    };
    let rows = f
        .block(call.block)
        .unwrap()
        .instructions
        .iter()
        .map(|&id| f.instruction(id).unwrap())
        .collect::<Vec<_>>();
    let row = |pred: &dyn Fn(&Operation) -> bool| {
        rows.iter()
            .enumerate()
            .find(|(_, row)| pred(&row.operation))
            .unwrap()
    };
    let (_, receiver_begin) = rows
        .iter()
        .enumerate()
        .find(|(_, row)| row.results.as_slice() == [EntityId::Loan(receiver)])
        .unwrap();
    let Operation::BorrowBegin {
        place: recv,
        kind: LoanKind::Shared,
    } = receiver_begin.operation
    else {
        panic!("actual receiver ready before dispatch");
    };
    let recv_root = rows
        .iter()
        .find(|row| row.results.as_slice() == [EntityId::Place(recv)])
        .unwrap();
    let Operation::RootPlace { owner: dog } = recv_root.operation else {
        unreachable!()
    };
    assert_ne!(dog, *text);
    let inner_call = rows.iter().position(|row| row.id == call.id).unwrap();
    let (recv_end, _) = row(&|op| *op == Operation::BorrowEnd { loan: receiver });
    let (recv_drop, _) = row(&|op| *op == Operation::Drop { owner: dog });
    let (text_root, text_row) = row(&|op| *op == Operation::RootPlace { owner: *text });
    let [EntityId::Place(storage)] = text_row.results.as_slice() else {
        unreachable!()
    };
    let (text_begin, text_row) = row(&|op| {
        *op == Operation::BorrowBegin {
            place: *storage,
            kind: LoanKind::Shared,
        }
    });
    let [EntityId::Loan(text_loan)] = text_row.results.as_slice() else {
        unreachable!()
    };
    let (printed, _) = row(&|op| *op == Operation::PrintString { value: *text_loan });
    let (text_end, _) = row(&|op| *op == Operation::BorrowEnd { loan: *text_loan });
    let (text_drop, _) = row(&|op| *op == Operation::Drop { owner: *text });
    let order = [
        inner_call, recv_end, recv_drop, text_root, text_begin, printed, text_end, text_drop,
    ];
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    crate::ssa::verify::verify_program(&program).unwrap();
    let dir = TestDirectory::create();
    let object = dir.join("q16.o");
    let exe = dir.join("q16");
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
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"dog\n");

    let p11 = include_str!("../../../../../conformance/probes/p11_interface_bound.ko");
    let imported_concrete = p11.replace("fun <T : Named> greet(x: T)", "fun greet(x: Dog)");
    let unit = UnitSource::analyze_rooted("p11_interface_bound.ko", &imported_concrete).unwrap();
    assert!(
        unit.ownership().direct_call_loan_ends().iter().all(|end| {
            !matches!(end.loan().target(), UnitLoanTarget::Temporary(owner)
            if unit.parsed().ast().expressions().get(owner.expression()).is_ok_and(|e|
                unit.sources().slice(e.span()) == Ok("x.name()")))
        }),
        "a non-specialized imported receiver is not authorized by the named-local or concrete-generic contract"
    );
}

#[test]
fn conformance_p44b_caller_retires_receiver_before_scalar_branch() {
    #[cfg(target_os = "macos")]
    use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{
            model::{ComparisonOperator, EntityId, LoanKind, Operation, TerminatorKind},
            refine::observe_routing,
        },
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{UnitDropPoint, UnitDropTarget},
    };
    const SOURCE: &str = include_str!("../../../../../conformance/probes/p44b_method_on_class.ko");
    let false_case = SOURCE.replace("Meter(2)", "Meter(1)");
    assert_ne!(SOURCE, false_case);
    for (source, out) in [
        (SOURCE, b"cmethod\n".as_slice()),
        (false_case.as_str(), b""),
    ] {
        let unit = UnitSource::analyze_rooted("p44b_method_on_class.ko", source).unwrap();
        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let f = module.function(entry).unwrap();
        let worker = module
            .functions
            .iter()
            .find(|f| f.name.contains(".Meter.cm."))
            .unwrap();
        assert!(
            routes.contains(&f.name) && routes.contains(&worker.name),
            "{routes:?}"
        );
        let find = |predicate: &dyn Fn(&Operation) -> bool| {
            let rows = f
                .instructions
                .iter()
                .filter(|row| predicate(&row.operation))
                .collect::<Vec<_>>();
            let [row] = rows.as_slice() else {
                panic!("expected exactly one operation: {rows:?}");
            };
            *row
        };
        let alloc = find(&|op| matches!(op, Operation::HeapAllocate { .. }));
        let [EntityId::Value(created)] = alloc.results.as_slice() else {
            unreachable!()
        };
        let call =
            find(&|op| matches!(op, Operation::DirectCall { callee, .. } if *callee == worker.id));
        let Operation::DirectCall {
            receiver: Some(EntityId::Loan(loan)),
            ..
        } = call.operation
        else {
            panic!("existing shared ABI");
        };
        let [EntityId::Value(result)] = call.results.as_slice() else {
            panic!("one actual scalar result");
        };
        let begin = find(&|op| {
            matches!(
                op,
                Operation::BorrowBegin {
                    kind: LoanKind::Shared,
                    ..
                }
            ) && f
                .instructions
                .iter()
                .any(|row| &row.operation == op && row.results.as_slice() == [EntityId::Loan(loan)])
        });
        let Operation::BorrowBegin { place, .. } = begin.operation else {
            unreachable!()
        };
        let root = f
            .instructions
            .iter()
            .find(|row| row.results.as_slice() == [EntityId::Place(place)])
            .unwrap();
        let Operation::RootPlace { owner } = root.operation else {
            unreachable!()
        };
        assert!(super::super::routing::from_same_producer(
            f,
            EntityId::Value(owner),
            EntityId::Value(*created)
        ));
        let end = find(&|op| *op == Operation::BorrowEnd { loan });
        let drop = find(&|op| *op == Operation::Drop { owner });
        let compare = find(
            &|op| matches!(op, Operation::Compare { operator: ComparisonOperator::Equal, left, .. } if *left == *result),
        );
        let [EntityId::Value(predicate)] = compare.results.as_slice() else {
            unreachable!()
        };
        let block = f.block(call.block).unwrap();
        let order = [root, begin, call, end, drop, compare].map(|row| {
            block
                .instructions
                .iter()
                .position(|&id| id == row.id)
                .unwrap()
        });
        assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
        assert!(matches!(block.terminator.as_ref().unwrap().kind,
            TerminatorKind::Conditional { condition, .. } if condition == *predicate));
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        #[cfg(target_os = "macos")]
        assert_success(&run_counted_allocations_in_order(&llvm, &[0]), out);
        #[cfg(not(target_os = "macos"))]
        assert!(!llvm.is_empty(), "{out:?}");
    }
    let retained = SOURCE.replace(
        r#"println("cmethod")"#,
        r#"if (m.cm() == 200) { println("cmethod") }"#,
    );
    assert_ne!(SOURCE, retained);
    let unit = UnitSource::analyze_rooted("p44b_method_on_class.ko", &retained).unwrap();
    let owned = unit.ownership();
    let mut ends = owned.receiver_call_return_ends().iter().collect::<Vec<_>>();
    ends.sort_by_key(|end| end.receiver().end_span().start());
    let [first, _later] = ends.as_slice() else {
        panic!("two actual receiver uses");
    };
    let first_point = UnitDropPoint::CallReturn(first.receiver().call());
    assert!(
        owned.drops().iter().all(|drop| drop.point() != first_point
            || !matches!(drop.target(), UnitDropTarget::Named(_)))
    );
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    assert!(
        !routes.iter().any(|name| name.contains(".main.d")),
        "{routes:?}"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal later receiver reference").0)
        .unwrap();
}

#[test]
fn conformance_p29_qualified_super_concat_uses_exact_static_targets_and_owner_order() {
    use crate::{
        llvm::entry::NativeEntryPlan,
        native_tests::{TestDirectory, boxed_enum_tests::unit_source::UnitSource},
        ssa::{
            model::{EntityId, EntityType, LoanKind, Operation, TerminatorKind},
            refine::observe_routing,
        },
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{UnitDropPoint, UnitDropTarget},
    };
    use std::process::Command;
    const SOURCE: &str = include_str!("../../../../../conformance/probes/p29_default_super.ko");
    let unit = UnitSource::analyze_rooted("p29_default_super.ko", SOURCE).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.unwrap();
    let module = program.module(entry.module()).unwrap();
    let find = |stem: &str| {
        module
            .functions
            .iter()
            .find(|f| f.name.contains(stem))
            .unwrap()
    };
    let (worker, left, right) = (find(".C.hi."), find(".A.hi."), find(".B.hi."));
    for f in [worker, left, right, module.function(entry).unwrap()] {
        assert!(routes.contains(&f.name), "{routes:?}");
    }
    let owned = unit.ownership();
    let mut proofs = owned
        .receiver_call_return_ends()
        .iter()
        .filter(|row| {
            matches!(
                unit.sources().slice(row.receiver().end_span()),
                Ok("super<A>.hi()" | "super<B>.hi()")
            )
        })
        .collect::<Vec<_>>();
    proofs.sort_by_key(|end| end.receiver().end_span().start());
    let [a, b] = proofs.as_slice() else {
        panic!("both actual super receiver Ends");
    };
    let drops = owned
        .drops()
        .iter()
        .filter(|d| matches!(d.point(), UnitDropPoint::AfterBinaryOperands(_)))
        .map(|d| d.target())
        .collect::<Vec<_>>();
    assert_eq!(
        drops,
        [
            UnitDropTarget::Temporary(b.receiver().call()),
            UnitDropTarget::Temporary(a.receiver().call())
        ]
    );
    assert!(matches!(
        worker.receiver,
        Some(EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        })
    ));
    let [block] = worker.blocks.as_slice() else {
        panic!("ordinary straight-line concat");
    };
    let [EntityId::Loan(imported)] = block.parameters.as_slice() else {
        panic!("actual imported receiver");
    };
    let rows = block
        .instructions
        .iter()
        .map(|&id| worker.instruction(id).unwrap())
        .collect::<Vec<_>>();
    let [first, second, concat, drop_right, drop_left] = rows.as_slice() else {
        panic!("no ABI wrappers or premature loan cleanup: {rows:?}");
    };
    let result = |row: &crate::ssa::model::Instruction| {
        let [EntityId::Value(owner)] = row.results.as_slice() else {
            panic!("one real owned result");
        };
        *owner
    };
    let (a, b, combined) = (result(first), result(second), result(concat));
    for (row, target) in [(first, left.id), (second, right.id)] {
        assert!(
            matches!(&row.operation, Operation::DirectCall { callee, receiver: Some(EntityId::Loan(loan)), arguments }
            if *callee == target && loan == imported && arguments.is_empty())
        );
    }
    assert_eq!(
        concat.operation,
        Operation::StringConcat {
            left: EntityId::Value(a),
            right: EntityId::Value(b)
        }
    );
    assert_eq!(drop_right.operation, Operation::Drop { owner: b });
    assert_eq!(drop_left.operation, Operation::Drop { owner: a });
    assert!(
        matches!(&block.terminator.as_ref().unwrap().kind, TerminatorKind::Return { values }
        if values.as_slice() == [combined])
    );
    crate::ssa::verify::verify_program(&program).unwrap();
    let dir = TestDirectory::create();
    let object = dir.join("super.o");
    let exe = dir.join("super");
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
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"ab\n");

    let ordinary = SOURCE
        .replace(
            "C() : A, B {",
            r#"C() : A, B { fun normal(): String = "b";"#,
        )
        .replace("super<B>.hi()", "this.normal()");
    assert_ne!(SOURCE, ordinary);
    let unit = UnitSource::analyze_rooted("p29_default_super.ko", &ordinary).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    assert!(
        !routes.iter().any(|name| name.contains(".C.hi.")),
        "{routes:?}"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal ordinary member neighbor").0)
        .unwrap();
}

#[test]
fn conformance_x01_explicit_return_reads_the_existing_imported_class_loan() {
    #[cfg(target_os = "macos")]
    use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{
            model::{EntityId, EntityType, LoanKind, Operation, TerminatorKind},
            refine::observe_routing,
        },
    };
    use lang_frontend::name_resolution::SymbolKind;

    const SOURCE: &str =
        include_str!("../../../../../conformance/probes/x01_nullable_class_retest.ko");
    let unit = UnitSource::analyze_rooted("x01_nullable_class_retest.ko", SOURCE).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let worker = unit.declaration("use", SymbolKind::Function);
    let worker_span = unit.declaration_span(worker);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.unwrap();
    let module = program.module(entry.module()).unwrap();
    let worker = module
        .functions
        .iter()
        .find(|f| f.origin.span() == worker_span)
        .unwrap();
    assert!(routes.contains(&worker.name), "{routes:?}");
    assert!(
        routes.contains(&module.function(entry).unwrap().name),
        "nullable caller unchanged: {routes:?}"
    );
    let start = worker.block(worker.entry_block().unwrap()).unwrap();
    let [actual @ EntityId::Loan(imported)] = start.parameters.as_slice() else {
        panic!("actual shared Node borrowed parameter");
    };
    assert!(matches!(
        worker.entity(*actual).unwrap().ty,
        EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        }
    ));
    let [read] = worker.instructions.as_slice() else {
        panic!("no local loan or Drop must be invented");
    };
    assert_eq!(
        read.operation,
        Operation::HeapFieldRead {
            receiver: *imported,
            field: 0
        }
    );
    let [field @ EntityId::Value(_)] = read.results.as_slice() else {
        panic!("actual copied field");
    };
    let returns = worker
        .blocks
        .iter()
        .filter_map(|b| match &b.terminator.as_ref()?.kind {
            TerminatorKind::Return { values } => Some(values.as_slice()),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [returned] = returns.as_slice() else {
        panic!("one actual copied return");
    };
    let [value] = *returned else {
        panic!("one actual returned value");
    };
    assert!(super::super::routing::from_same_producer(
        worker,
        EntityId::Value(*value),
        *field
    ));
    crate::ssa::verify::verify_program(&program).unwrap();
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    #[cfg(target_os = "macos")]
    assert_success(&run_counted_allocations_in_order(&llvm, &[0]), b"retest\n");
    #[cfg(not(target_os = "macos"))]
    assert!(!llvm.is_empty());

    let computed = SOURCE.replace("return n.v", "return n.v + 1");
    assert_ne!(SOURCE, computed);
    let unit = UnitSource::analyze_rooted("x01_nullable_class_retest.ko", &computed).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    assert!(
        !routes.iter().any(|name| name.contains(".use.d")),
        "{routes:?}"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal computed field result").0).unwrap();
}

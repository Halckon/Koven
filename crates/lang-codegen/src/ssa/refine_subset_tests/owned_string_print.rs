//! Native receipt for the unchanged p08 corpus source.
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

#[test]
fn conformance_p08_owned_string_print_refines_and_ends_exact_normal_temp() {
    let source = include_str!("../../../../../conformance/probes/p08_when_int.ko");
    let unit = UnitSource::analyze_rooted("p08_when_int.ko", source).unwrap();
    unit.assert_frontend_clean();
    let rendered = |id: lang_frontend::type_checking::UnitExpressionId| {
        unit.sources()
            .slice(
                unit.parsed()
                    .ast()
                    .expressions()
                    .get(id.expression())
                    .unwrap()
                    .span(),
            )
            .unwrap()
    };
    let [end] = unit
        .ownership()
        .direct_call_loan_ends()
        .iter()
        .filter(|end| {
            rendered(end.loan().call()) == "println(name(2))"
                && rendered(end.loan().argument()) == "name(2)"
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one real normal println End");
    };
    let loan = end.loan();
    let point = UnitDropPoint::CallReturn(loan.call());
    assert_eq!(end.point(), point);
    assert_eq!(end.preceding_drops(), 0);
    assert_eq!(end.preceding_call_loan_ends(), 0);
    assert_eq!(loan.target(), &UnitLoanTarget::Temporary(loan.argument()));
    let [drop] = unit
        .ownership()
        .drops()
        .iter()
        .filter(|drop| drop.point() == point)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact normal String drop");
    };
    assert_eq!(drop.target(), UnitDropTarget::Temporary(loan.argument()));
    assert_eq!(unit.sources().slice(drop.value_origin()), Ok("name(2)"));

    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.expect("ordinary corpus native SSA");
    let module = program.module(entry.module()).unwrap();
    let caller = module.function(entry).unwrap();
    assert!(routes.contains(&caller.name), "{routes:?}");
    let name = module
        .functions
        .iter()
        .find(|f| f.name.contains(".name.d"))
        .unwrap();
    assert!(routes.contains(&name.name), "{routes:?}");
    let [producer] = caller
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::DirectCall { callee,.. } if callee == name.id))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual producer");
    };
    let [EntityId::Value(owner)] = producer.results.as_slice() else {
        panic!("one owned result");
    };
    let tail = caller
        .instructions
        .iter()
        .filter(|i| {
            matches!(i.operation,
                Operation::RootPlace { owner: value } if value == *owner
            ) || matches!(
                i.operation,
                Operation::BorrowBegin {
                    kind: LoanKind::Shared,
                    ..
                } | Operation::PrintString { .. }
                    | Operation::BorrowEnd { .. }
                    | Operation::Drop { .. }
            )
        })
        .collect::<Vec<_>>();
    let [place, borrow, print, end, drop] = &tail[tail.len() - 5..] else {
        unreachable!()
    };
    let [EntityId::Place(place)] = place.results.as_slice() else {
        panic!("actual String place");
    };
    assert_eq!(
        borrow.operation,
        Operation::BorrowBegin {
            place: *place,
            kind: LoanKind::Shared
        }
    );
    let [EntityId::Loan(loan)] = borrow.results.as_slice() else {
        panic!("actual loan");
    };
    assert_eq!(print.operation, Operation::PrintString { value: *loan });
    assert_eq!(end.operation, Operation::BorrowEnd { loan: *loan });
    assert_eq!(drop.operation, Operation::Drop { owner: *owner });

    let dir = TestDirectory::create();
    let obj = dir.join("p08.o");
    let exe = dir.join("p08");
    crate::llvm::emit_verified_object(
        &program,
        unit.sources(),
        NativeEntryPlan::NoArguments { function: entry },
        &obj,
    )
    .unwrap();
    let linked = Command::new(crate::test_support::clang())
        .arg(&obj)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(linked.status.success(), "{linked:?}");
    let observed = Command::new(exe).output().unwrap();
    assert!(
        observed.status.success() && observed.stderr.is_empty(),
        "{observed:?}"
    );
    assert_eq!(
        observed.stdout,
        b"two
"
    );

    let negative = r#"
fun name(n: Int): String = "two"
fun use(s: String, n: Int): Unit { println(s) }
fun aborted(): Unit { println(name(error("abort"))) }
fun interrupted(): Unit { use(name(2), return) }
fun main(): Unit {}
"#;
    let unit = UnitSource::analyze("print-prefix.ko", negative).unwrap();
    let mut transfer = 0;
    for end in unit.ownership().direct_call_loan_ends() {
        let text = unit
            .sources()
            .slice(
                unit.parsed()
                    .ast()
                    .expressions()
                    .get(end.loan().call().expression())
                    .unwrap()
                    .span(),
            )
            .unwrap();
        assert_ne!(
            text, "println(name(error(\"abort\")))",
            "no loan formed for aborted print"
        );
        if text == "use(name(2), return)" {
            assert!(matches!(end.point(), UnitDropPoint::ControlTransfer(_)));
            transfer += 1;
        }
    }
    assert_eq!(
        transfer, 1,
        "actual pending source temporary ends only at transfer"
    );
}

#[test]
fn conformance_p11_static_greet_forwards_imported_receiver_and_drops_only_printed_result() {
    use crate::ssa::model::EntityType;
    const SOURCE: &str = include_str!("../../../../../conformance/probes/p11_interface_bound.ko");
    let two = SOURCE.replace(
        "fun main(): Unit { greet(Dog()) }",
        r#"class Cat() : Named { override fun name(): String = "cat" }
fun main(): Unit { greet(Dog()); greet(Cat()) }"#,
    );
    assert_ne!(SOURCE, two);
    for (text, expected, methods) in [
        (SOURCE, b"dog\n".as_slice(), &[".Dog.name."][..]),
        (
            two.as_str(),
            b"dog\ncat\n".as_slice(),
            &[".Dog.name.", ".Cat.name."][..],
        ),
    ] {
        let unit = UnitSource::analyze_rooted("p11_interface_bound.ko", text).unwrap();
        let main = unit.declaration("main", SymbolKind::Function);
        let origin = unit.declaration_span(unit.declaration("greet", SymbolKind::Function));
        let owned = unit.ownership();
        let [inner] = owned.receiver_call_return_ends() else {
            panic!("one source-qualified logical receiver End");
        };
        let UnitLoanTarget::Temporary(result) = owned.direct_call_loan_ends().iter().find(|row|
            matches!(row.loan().target(), UnitLoanTarget::Temporary(id) if *id == inner.receiver().call()))
            .expect("E2 must publish the outer String End; otherwise this route stays closed").loan().target()
        else { unreachable!() };
        assert_eq!(*result, inner.receiver().call());
        assert!(
            owned
                .drops()
                .iter()
                .all(|drop| drop.point() != inner.point()
                    || !matches!(drop.target(), UnitDropTarget::Named(_)))
        );

        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let workers = module
            .functions
            .iter()
            .filter(|f| f.origin.span() == origin)
            .collect::<Vec<_>>();
        assert_eq!(workers.len(), methods.len());
        let mut targets = std::collections::BTreeSet::new();
        for f in workers {
            assert!(routes.contains(&f.name), "{routes:?}");
            let block = f.block(f.entry_block().unwrap()).unwrap();
            let [incoming @ EntityId::Loan(imported)] = block.parameters.as_slice() else {
                panic!("one shared imported concrete instance receiver");
            };
            assert!(matches!(
                f.entity(*incoming).unwrap().ty,
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    ..
                }
            ));
            let rows = block
                .instructions
                .iter()
                .map(|&id| f.instruction(id).unwrap())
                .collect::<Vec<_>>();
            let [call, root, begin, print, end, release] = rows.as_slice() else {
                panic!("no local receiver reborrow, End or Drop: {rows:?}");
            };
            let Operation::DirectCall {
                callee,
                receiver: Some(EntityId::Loan(actual)),
                arguments,
            } = &call.operation
            else {
                panic!("direct concrete method, not interface/virtual dispatch");
            };
            assert_eq!(actual, imported);
            assert!(arguments.is_empty());
            assert!(targets.insert(*callee));
            let [EntityId::Value(result)] = call.results.as_slice() else {
                panic!("only the returned String is owned");
            };
            assert_eq!(root.operation, Operation::RootPlace { owner: *result });
            let [EntityId::Place(place)] = root.results.as_slice() else {
                unreachable!()
            };
            assert_eq!(
                begin.operation,
                Operation::BorrowBegin {
                    place: *place,
                    kind: LoanKind::Shared
                }
            );
            let [EntityId::Loan(string)] = begin.results.as_slice() else {
                unreachable!()
            };
            assert_eq!(print.operation, Operation::PrintString { value: *string });
            assert_eq!(end.operation, Operation::BorrowEnd { loan: *string });
            assert_eq!(release.operation, Operation::Drop { owner: *result });
        }
        for stem in methods {
            assert!(
                targets
                    .iter()
                    .any(|id| module.function(*id).unwrap().name.contains(stem))
            );
        }
        crate::ssa::verify::verify_program(&program).unwrap();
        let dir = TestDirectory::create();
        let object = dir.join("greet.o");
        let exe = dir.join("greet");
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
        crate::native_tests::boxed_enum_tests::assert_success(&run, expected);
    }

    let concrete = SOURCE.replace("fun <T : Named> greet(x: T)", "fun greet(x: Dog)");
    assert_ne!(SOURCE, concrete);
    let unit = UnitSource::analyze_rooted("p11_interface_bound.ko", &concrete).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    assert!(
        !routes.iter().any(|name| name.contains(".greet.d")),
        "{routes:?}"
    );
    crate::ssa::verify::verify_program(
        &lowered.expect("legal non-specialized imported receiver").0,
    )
    .unwrap();
}

#[test]
fn conformance_q13_refines_the_named_string_join_and_exact_last_print() {
    const SOURCE: &str = include_str!("../../../../../conformance/probes/q13_if_expr_value.ko");
    let small = SOURCE.replace("val x = 3", "val x = 1");
    assert_ne!(SOURCE, small);
    for (source, output) in [
        (
            SOURCE,
            b"big
"
            .as_slice(),
        ),
        (
            small.as_str(),
            b"small
",
        ),
    ] {
        let unit = UnitSource::analyze_rooted("q13_if_expr_value.ko", source).unwrap();
        unit.assert_frontend_clean();
        let [end] = unit.ownership().direct_call_loan_ends() else {
            panic!("exact normal named println End");
        };
        let loan = end.loan();
        let point = UnitDropPoint::CallReturn(loan.call());
        let UnitLoanTarget::Place(place) = loan.target() else {
            panic!("not a temporary");
        };
        assert!(place.is_root());
        assert_eq!(
            loan.kind(),
            lang_frontend::ownership_checking::LoanKind::Shared
        );
        assert_eq!(end.point(), point);
        assert_eq!(end.preceding_drops(), 0);
        assert_eq!(end.preceding_call_loan_ends(), 0);
        let [cleanup] = unit
            .ownership()
            .drops()
            .iter()
            .filter(|fact| fact.point() == point)
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact ordinary root Drop");
        };
        assert_eq!(cleanup.target(), UnitDropTarget::Named(place.root()));
        assert_eq!(unit.sources().slice(cleanup.value_origin()), Ok("s"));
        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.expect("q13 selected ordinary String owner");
        let f = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        assert!(routes.contains(&f.name), "{routes:?}");
        let [print] = f
            .instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::PrintString { .. }))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual print");
        };
        let Operation::PrintString { value: loan } = print.operation else {
            unreachable!();
        };
        let block = f.block(print.block).unwrap();
        let tail = block
            .instructions
            .iter()
            .map(|id| f.instruction(*id).unwrap())
            .collect::<Vec<_>>();
        let (begin_at, begin) = tail
            .iter()
            .enumerate()
            .find(|(_, i)| i.results.as_slice() == [EntityId::Loan(loan)])
            .unwrap();
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = begin.operation
        else {
            panic!("shared join loan");
        };
        let (root_at, root) = tail
            .iter()
            .enumerate()
            .find(|(_, i)| i.results.as_slice() == [EntityId::Place(place)])
            .unwrap();
        let Operation::RootPlace { owner } = root.operation else {
            panic!("joined owner place");
        };
        assert!(block.parameters.contains(&EntityId::Value(owner)));
        let print_at = tail.iter().position(|i| i.id == print.id).unwrap();
        let [(end_at, _)] = tail
            .iter()
            .enumerate()
            .filter(|(_, i)| i.operation == Operation::BorrowEnd { loan })
            .collect::<Vec<_>>()[..]
        else {
            panic!("unique physical End");
        };
        let [(drop_at, _)] = tail
            .iter()
            .enumerate()
            .filter(|(_, i)| i.operation == Operation::Drop { owner })
            .collect::<Vec<_>>()[..]
        else {
            panic!("unique physical Drop");
        };
        assert!(root_at < begin_at && begin_at < print_at && print_at < end_at && end_at < drop_at);

        let dir = TestDirectory::create();
        let object = dir.join("q13.o");
        let exe = dir.join("q13");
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
        crate::native_tests::boxed_enum_tests::assert_success(&run, output);
    }

    let twice = SOURCE.replace("println(s)", "println(s); println(s)");
    let unit = UnitSource::analyze_rooted("q13_if_earlier_observation.ko", &twice).unwrap();
    let ast = unit.parsed().ast().expressions();
    let mut prints = ast
        .iter()
        .filter_map(|(id, node)| {
            (unit.sources().slice(node.span()) == Ok("println(s)")).then_some(id)
        })
        .collect::<Vec<_>>();
    prints.sort_by_key(|id| ast.get(*id).unwrap().span().start());
    let [first, last] = prints.as_slice() else {
        panic!("both exact print sites");
    };
    let [last_end] = unit.ownership().direct_call_loan_ends() else {
        panic!("only last-use Drop admits this exception");
    };
    assert_eq!(last_end.loan().call().expression(), *last);
    assert_ne!(last_end.loan().call().expression(), *first);
}

#[test]
fn conformance_p46_refines_imported_string_field_print_without_ending_parent() {
    const SOURCE: &str =
        include_str!("../../../../../conformance/probes/p46_string_field_class.ko");
    let unit = UnitSource::analyze_rooted("p46_string_field_class.ko", SOURCE).unwrap();
    unit.assert_frontend_clean();
    let rendered = |id: lang_frontend::type_checking::UnitExpressionId| {
        unit.sources()
            .slice(
                unit.parsed()
                    .ast()
                    .expressions()
                    .get(id.expression())
                    .unwrap()
                    .span(),
            )
            .unwrap()
    };
    let [receipt] = unit
        .ownership()
        .direct_call_loan_ends()
        .iter()
        .filter(|row| rendered(row.loan().call()) == "println(p.name)")
        .collect::<Vec<_>>()[..]
    else {
        panic!("one real terminal child End");
    };
    let loan = receipt.loan();
    assert_eq!(rendered(loan.argument()), "p.name");
    let UnitLoanTarget::Place(place) = loan.target() else {
        panic!("the borrowed field's qualified place");
    };
    let projection = unit.types().aggregate_projection(loan.argument()).unwrap();
    assert_eq!(place.as_field_path(), Some(&[projection.field()][..]));
    let point = UnitDropPoint::CallReturn(loan.call());
    assert_eq!(receipt.point(), point);
    assert_eq!(receipt.preceding_drops(), 0);
    assert_eq!(receipt.preceding_call_loan_ends(), 0);
    assert!(
        !unit
            .ownership()
            .drops()
            .iter()
            .any(|row| row.point() == point)
    );

    let main = unit.declaration("main", SymbolKind::Function);
    let (result, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = result.expect("the original corpus can still lower normally");
    let module = program.module(entry.module()).unwrap();
    let f = module
        .functions
        .iter()
        .find(|f| f.name.contains(".describe.d"))
        .unwrap();
    assert!(routes.contains(&f.name), "{routes:?}");
    let start = f.block(f.entry_block().unwrap()).unwrap();
    let [EntityId::Loan(parent)] = start.parameters.as_slice() else {
        panic!("imported Shared parameter");
    };
    let relevant = f
        .instructions
        .iter()
        .filter(|instruction| {
            matches!(
                instruction.operation,
                Operation::SharedHeapFieldLoan { .. }
                    | Operation::PrintString { .. }
                    | Operation::BorrowEnd { .. }
                    | Operation::Drop { .. }
            )
        })
        .collect::<Vec<_>>();
    let [projection, print, end] = relevant.as_slice() else {
        panic!("child projection, print, End only; no parent End or Drop: {relevant:?}");
    };
    assert_eq!(
        projection.operation,
        Operation::SharedHeapFieldLoan {
            base: *parent,
            field: 0
        }
    );
    let [EntityId::Loan(child)] = projection.results.as_slice() else {
        panic!("the actual child loan");
    };
    assert_ne!(child, parent);
    assert_eq!(print.operation, Operation::PrintString { value: *child });
    assert_eq!(end.operation, Operation::BorrowEnd { loan: *child });
    let dir = TestDirectory::create();
    let obj = dir.join("p46.o");
    let exe = dir.join("p46");
    crate::llvm::emit_verified_object(
        &program,
        unit.sources(),
        NativeEntryPlan::NoArguments { function: entry },
        &obj,
    )
    .unwrap();
    let linked = Command::new(crate::test_support::clang())
        .arg(obj)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(linked.status.success(), "{linked:?}");
    let observed = Command::new(exe).output().unwrap();
    assert!(
        observed.status.success() && observed.stderr.is_empty(),
        "{observed:?}"
    );
    assert_eq!(observed.stdout, b"ann\n");

    let owned = SOURCE.replace("describe(p: Person)", "describe(own p: Person)");
    assert_ne!(owned, SOURCE);
    let owned = UnitSource::analyze_rooted("p46_string_field_class.ko", &owned).unwrap();
    owned.assert_frontend_clean();
    assert!(
        !owned.ownership().direct_call_loan_ends().iter().any(|row| {
            let span = owned
                .parsed()
                .ast()
                .expressions()
                .get(row.loan().call().expression())
                .unwrap()
                .span();
            owned.sources().slice(span) == Ok("println(p.name)")
        }),
        "an owning parameter does not inherit the imported Shared receipt"
    );
}

#[test]
fn conformance_p10_observes_the_delivered_string_then_retires_it_before_scalar_suffix() {
    use crate::ssa::model::SsaTypeKind;
    const SOURCE: &str = include_str!("../../../../../conformance/probes/p10_generic_fn.ko");
    let unit = UnitSource::analyze_rooted("p10_generic_fn.ko", SOURCE).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.expect("ordinary p10");
    let module = program.module(entry.module()).unwrap();
    let caller = module.function(entry).unwrap();
    assert!(routes.contains(&caller.name), "{routes:?}");
    let mut string_worker = None;
    let mut scalar_worker = None;
    for f in module
        .functions
        .iter()
        .filter(|f| f.name.contains(".identity."))
    {
        let [ty] = f.return_types.as_slice() else {
            panic!("one actual result");
        };
        match module.types.get(ty.index()) {
            Some(SsaTypeKind::StringOwner) => string_worker = Some(f),
            Some(SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            }) => scalar_worker = Some(f),
            other => panic!("actual specialized ABI: {other:?}"),
        }
        assert!(
            routes.contains(&f.name),
            "identity route unchanged: {routes:?}"
        );
    }
    let (string_worker, scalar_worker) = (string_worker.unwrap(), scalar_worker.unwrap());
    let operation = |callee| {
        caller.instructions.iter().find(|row| {
        matches!(row.operation, Operation::DirectCall { callee: id, .. } if id == callee)
    }).unwrap()
    };
    let produce = operation(string_worker.id);
    let scalar = operation(scalar_worker.id);
    let [EntityId::Value(result)] = produce.results.as_slice() else {
        panic!("the real result owner");
    };
    let Operation::DirectCall {
        arguments,
        receiver: None,
        ..
    } = &produce.operation
    else {
        unreachable!()
    };
    let [actual @ EntityId::Value(_)] = arguments.as_slice() else {
        panic!("a truly delivered Value");
    };
    let block = caller.block(produce.block).unwrap();
    assert_eq!(produce.block, scalar.block);
    let rows = block
        .instructions
        .iter()
        .map(|&id| caller.instruction(id).unwrap())
        .collect::<Vec<_>>();
    let consume = |what: &dyn Fn(&Operation) -> bool| {
        rows.iter()
            .enumerate()
            .find(|(_, row)| what(&row.operation))
            .unwrap()
    };
    let built_at = rows.iter().position(|row| {
        row.results.as_slice() == [*actual]
            && matches!(&row.operation, Operation::StringLiteral { bytes, .. } if bytes.as_slice() == b"generic")
    }).unwrap();
    let produce_at = rows.iter().position(|row| row.id == produce.id).unwrap();
    let (root_at, root) = consume(&|op| *op == Operation::RootPlace { owner: *result });
    let [EntityId::Place(place)] = root.results.as_slice() else {
        panic!("actual return storage");
    };
    let (begin_at, begin) = consume(&|op| {
        *op == Operation::BorrowBegin {
            place: *place,
            kind: LoanKind::Shared,
        }
    });
    let [EntityId::Loan(loan)] = begin.results.as_slice() else {
        panic!("actual print loan");
    };
    let (print_at, _) = consume(&|op| *op == Operation::PrintString { value: *loan });
    let (end_at, _) = consume(&|op| *op == Operation::BorrowEnd { loan: *loan });
    let (drop_at, _) = consume(&|op| *op == Operation::Drop { owner: *result });
    let scalar_at = rows.iter().position(|row| row.id == scalar.id).unwrap();
    let order = [
        built_at, produce_at, root_at, begin_at, print_at, end_at, drop_at, scalar_at,
    ];
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    assert_eq!(
        caller
            .instructions
            .iter()
            .filter(|row| row.operation == Operation::Drop { owner: *result })
            .count(),
        1
    );
    crate::ssa::verify::verify_program(&program).unwrap();
    let dir = TestDirectory::create();
    let object = dir.join("p10.o");
    let exe = dir.join("p10");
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
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"generic\nint\n");

    let twice = SOURCE.replace("println(s)", "println(s); println(s)");
    assert_ne!(SOURCE, twice);
    let unit = UnitSource::analyze_rooted("p10_generic_fn.ko", &twice).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    assert!(
        !routes.iter().any(|name| name.contains(".main.d")),
        "{routes:?}"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal repeated observation").0).unwrap();
}

#[test]
fn conformance_p46_caller_retires_the_constructed_owner_after_its_final_borrow() {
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
    assert!(super::routing::from_same_producer(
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
    assert!(super::routing::from_same_producer(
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

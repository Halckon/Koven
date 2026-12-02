//! Analyze the actual mixed receiver/argument receipt and verify its emitted CFG.

#[test]
fn ordinary_backend_consumes_member_argument_return_joint_receipt() {
    check_member_argument_return_joint_receipt(false, false, false, false);
}

#[test]
fn ordinary_member_argument_return_retires_borrowed_scalar_only_on_continuation() {
    check_member_argument_return_joint_receipt(true, false, false, false);
}

#[test]
fn ordinary_member_argument_return_borrows_computed_scalar_only_after_success() {
    for rooted in [false, true] {
        check_member_argument_return_joint_receipt(true, true, rooted, false);
    }
}

#[test]
fn ordinary_member_argument_return_authenticates_actual_guard_comparison() {
    for rooted in [false, true] {
        check_member_argument_return_joint_receipt(false, false, rooted, true);
    }
}

fn check_member_argument_return_joint_receipt(
    shared_scalar: bool,
    computed: bool,
    rooted: bool,
    guarded: bool,
) {
    use crate::native_tests::boxed_enum_tests::{
        assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
    };
    use crate::ssa::{
        model::{CheckedArithmeticOperator, EntityId, Operation, TerminatorKind},
        verify::verify_program,
    };
    use lang_frontend::name_resolution::SymbolKind;

    let text = r#"class Reader(val tag: Int) {
        fun observe(items: List<Int>, own n: Int): Unit {
            if (items.size == 2 && n == 1 && this.tag == 9) { println("observed") }
        }
        fun present(): Int = this.tag
    }
    fun id(input: List<Int>): borrow List<Int> from input = input
    fun consume(own value: List<Int>): Unit { println("moved") }
    fun run(reader: Reader, stop: Boolean): Unit {
        val xs = listOf(7, 9)
        reader.observe(id(xs), if (stop) { return } else 1)
        consume(xs)
    }
    fun entry(): Unit {
        val reader = Reader(9)
        run(reader, true)
        run(reader, false)
        if (reader.present() == 9) { println("reader live") }
    }"#;
    let text = if shared_scalar {
        text.replace("own n: Int", "n: Int")
    } else {
        text.to_owned()
    };
    let text = if computed {
        text.replace(
            "if (stop) { return } else 1",
            "if (stop) { return } else 1 + 0",
        )
    } else {
        text
    };
    let text = if guarded {
        text.replace("if (stop)", "if (stop == true)")
    } else {
        text
    };
    let unit = if rooted {
        UnitSource::analyze_rooted("early-reader-member.ko", &text)
    } else {
        UnitSource::analyze("early-reader-member.ko", &text)
    }
    .expect("ordinary analysis uses actual same normal and early products");
    let [normal] = unit.ownership().borrow_call_transports() else {
        panic!("one real normal joint row");
    };
    let [_, source] = normal.ended_loans();
    let [early] = unit.ownership().return_borrow_retirements_at(source.call()) else {
        panic!("one real early joint row");
    };
    assert_eq!(early.member_receiver(), normal.member_receiver());
    assert!(early.member_receiver().is_some());
    assert_eq!(early.member_guard().is_some(), guarded);
    if shared_scalar {
        use lang_frontend::ownership_checking::{LoanKind, UnitLoanTarget};
        let scalar = normal
            .member_scalar()
            .expect("actual normal-only scalar token");
        assert_eq!(scalar.call(), early.member_receiver().unwrap().call());
        assert_eq!(scalar.argument(), early.control());
        assert_eq!(scalar.kind(), LoanKind::Shared);
        assert_eq!(scalar.target(), &UnitLoanTarget::Temporary(early.control()));
    } else {
        assert!(normal.member_scalar().is_none());
    }
    let (program, entry) = unit
        .lower_entry(unit.declaration("entry", SymbolKind::Function))
        .expect("ordinary backend consumes the same actual pair of full records");
    verify_program(&program).expect("actual verified SSA");
    let module = program.module(entry.module()).unwrap();
    let run = module
        .functions
        .iter()
        .find(|f| f.name.contains("run"))
        .unwrap();
    if guarded {
        use crate::ssa::model::{ComparisonOperator, ScalarConstant};
        assert!(run.instructions.iter().any(|inst| {
            matches!(inst.operation, Operation::Compare { operator: ComparisonOperator::Equal, right, .. }
                if run.instructions.iter().any(|c| c.results.as_slice() == [EntityId::Value(right)]
                    && c.operation == Operation::Constant(ScalarConstant::Boolean(true))))
        }), "the actual guard must lower as a comparison");
    }
    let split = &run.blocks[0];
    let EntityId::Loan(parent) = split.parameters[0] else {
        panic!("real imported Reader formal");
    };
    let receiver_child = run
        .instructions
        .iter()
        .find_map(|inst| {
            if matches!(inst.operation, Operation::SharedReborrow { source } if source == parent)
                && let [EntityId::Loan(child)] = inst.results.as_slice()
            {
                Some(*child)
            } else {
                None
            }
        })
        .expect("actual SharedReborrow child");
    let (list_child, list_root_loan) = run
        .instructions
        .iter()
        .find_map(|inst| {
            if let Operation::BorrowCall { source, .. } = inst.operation
                && let [EntityId::Loan(child)] = inst.results.as_slice()
            {
                Some((*child, source))
            } else {
                None
            }
        })
        .expect("actual List BorrowCall and source");
    let origin = run
        .instructions
        .iter()
        .find_map(|inst| {
            if new_entity(inst, EntityId::Loan(list_root_loan))
                && let Operation::BorrowBegin { place, .. } = inst.operation
            {
                Some(place)
            } else {
                None
            }
        })
        .expect("real local List borrowed place");
    let backing = run
        .instructions
        .iter()
        .find_map(|inst| {
            if new_entity(inst, EntityId::Place(origin))
                && let Operation::RootPlace { owner } = inst.operation
            {
                Some(owner)
            } else {
                None
            }
        })
        .expect("real List root owner");
    let Some(TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    }) = split.terminator.as_ref().map(|term| &term.kind)
    else {
        panic!("real condition from the argument: {run:?}");
    };
    let scalar_loan = if shared_scalar {
        let operand = run
            .instructions
            .iter()
            .find_map(|inst| {
                if let Operation::DirectCall {
                    callee, arguments, ..
                } = &inst.operation
                    && module.function(*callee).unwrap().name.contains("observe")
                    && let [_, EntityId::Loan(scalar)] = arguments.as_slice()
                {
                    Some(*scalar)
                } else {
                    None
                }
            })
            .expect("actual second argument passed as a borrowed scalar");
        Some(operand)
    } else {
        None
    };
    if computed {
        assert!(
            !split
                .instructions
                .iter()
                .any(|&id| run.instructions.iter().any(|inst| {
                    inst.id == id
                        && matches!(
                            inst.operation,
                            Operation::CheckedArithmetic {
                                operator: CheckedArithmeticOperator::Add,
                                ..
                            }
                        )
                }))
        );
    }
    for (mut edge, continuing) in [(when_true, false), (when_false, true)] {
        let mut roots = [
            EntityId::Loan(parent),
            EntityId::Loan(receiver_child),
            EntityId::Loan(list_child),
            EntityId::Loan(list_root_loan),
            EntityId::Value(backing),
        ];
        let mut events = Vec::new();
        let mut checked_value = None;
        let mut checked_place = None;
        let mut closed = false;
        for _ in 0..run.blocks.len() {
            let block = run.block(edge.target).unwrap();
            for root in &mut roots {
                let previous = *root;
                let mut same = edge
                    .arguments
                    .iter()
                    .zip(&block.parameters)
                    .filter_map(|(actual, next)| (*actual == previous).then_some(*next));
                if let Some(next) = same.next() {
                    *root = next;
                }
                assert!(same.next().is_none());
            }
            for entity in [&mut checked_value, &mut checked_place] {
                if let Some(previous) = *entity
                    && let Some((_, successor)) = edge
                        .arguments
                        .iter()
                        .zip(&block.parameters)
                        .find(|(source, _)| **source == previous)
                {
                    *entity = Some(*successor);
                }
            }
            let mut checked_add = None;
            for &id in &block.instructions {
                let inst = run
                    .instructions
                    .iter()
                    .find(|instruction| instruction.id == id)
                    .unwrap();
                match &inst.operation {
                    Operation::CheckedArithmetic {
                        operator: CheckedArithmeticOperator::Add,
                        ..
                    } => {
                        let [result @ EntityId::Value(_), EntityId::Value(failed)] =
                            inst.results.as_slice()
                        else {
                            panic!("checked add returns value and failure");
                        };
                        assert!(computed && continuing);
                        assert!(checked_add.replace(*failed).is_none());
                        assert!(checked_value.replace(*result).is_none());
                        events.push("add");
                    }
                    Operation::RootPlace { owner }
                        if checked_value == Some(EntityId::Value(*owner)) =>
                    {
                        let [place @ EntityId::Place(_)] = inst.results.as_slice() else {
                            panic!("root place for the actual checked scalar value");
                        };
                        assert!(checked_place.replace(*place).is_none());
                    }
                    Operation::BorrowBegin { place, .. }
                        if scalar_loan
                            .is_some_and(|loan| inst.results.contains(&EntityId::Loan(loan))) =>
                    {
                        if computed {
                            assert_eq!(checked_place, Some(EntityId::Place(*place)));
                        }
                        events.push("scalar begin");
                    }
                    Operation::BorrowEnd { loan } => {
                        if Some(*loan) == scalar_loan {
                            events.push("scalar end");
                        }
                        let loan = EntityId::Loan(*loan);
                        assert_ne!(loan, roots[0], "never end inherited Reader");
                        if let Some(event) = [
                            (roots[1], "reader"),
                            (roots[2], "child"),
                            (roots[3], "source"),
                        ]
                        .into_iter()
                        .find_map(|(root, event)| (root == loan).then_some(event))
                        {
                            events.push(event);
                        }
                    }
                    Operation::Drop { owner } if EntityId::Value(*owner) == roots[4] => {
                        events.push("drop")
                    }
                    Operation::DirectCall {
                        callee,
                        receiver,
                        arguments,
                    } if module.function(*callee).unwrap().name.contains("observe") => {
                        assert_eq!(*receiver, Some(roots[1]));
                        assert_eq!(arguments.first().copied(), Some(roots[2]));
                        events.push("observe");
                    }
                    Operation::DirectCall {
                        callee, arguments, ..
                    } if module.function(*callee).unwrap().name.contains("consume") => {
                        assert_eq!(arguments.as_slice(), &[roots[4]]);
                        events.push("move");
                    }
                    _ => {}
                }
            }
            match block.terminator.as_ref().map(|term| &term.kind) {
                Some(TerminatorKind::Branch(next)) => edge = next,
                Some(TerminatorKind::Conditional {
                    condition,
                    when_true,
                    when_false,
                }) if checked_add == Some(*condition) => {
                    assert!(matches!(
                        run.block(when_true.target)
                            .unwrap()
                            .terminator
                            .as_ref()
                            .map(|term| &term.kind),
                        Some(TerminatorKind::Abort)
                    ));
                    edge = when_false;
                }
                Some(TerminatorKind::Return { .. }) => {
                    closed = true;
                    break;
                }
                _ => panic!("bounded path does not return: {run:?}"),
            }
        }
        assert!(closed);
        if continuing && shared_scalar {
            let mut expected = vec![
                "scalar begin",
                "observe",
                "scalar end",
                "child",
                "source",
                "reader",
                "move",
            ];
            if computed {
                expected.insert(0, "add");
            }
            assert_eq!(events, expected);
        } else if continuing {
            assert_eq!(events, ["observe", "child", "source", "reader", "move"]);
        } else {
            assert_eq!(events, ["child", "source", "reader", "drop"]);
        }
    }
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output = run_counted_allocations_in_order(&llvm, &[1, 2, 0]);
    assert_success(&output, b"observed\nmoved\nreader live\n");

    if shared_scalar {
        let unsupported = text
            .replace(
                "if (stop) { return } else 1 + 0",
                "if (stop) { return } else 1",
            )
            .replace(
                "if (stop) { return } else 1",
                "if (stop) { return } else 1 - 0",
            );
        let rejected = UnitSource::analyze("outside-member-return-scalar.ko", &unsupported)
            .err()
            .expect("no arbitrary value-producing branch");
        assert!(rejected.report.diagnostics.iter().any(|(_, diagnostic)| {
            diagnostic.code().to_string() == "L0164"
                && rejected.sources.slice(diagnostic.primary_span()) == Ok("id(xs)")
        }));
        return;
    }

    let operand = if guarded {
        "if (stop == true) { return } else 1)"
    } else {
        "if (stop) { return } else 1)"
    };
    assert_eq!(text.matches(operand).count(), 1);
    let extra = text
        .replace("own n: Int): Unit", "own n: Int, own extra: Int): Unit")
        .replacen(
            operand,
            &format!("{}, 2)", operand.trim_end_matches(')')),
            1,
        );
    let resource = text.replace(
        "class Reader(val tag: Int) {",
        r#"class Reader(val tag: Int) { deinit() { println("drop reader") }"#,
    );
    let different_source = text
        .replace(
            "fun run(reader: Reader, stop: Boolean)",
            "fun run(reader: Reader, stop: Boolean, other: List<Int>)",
        )
        .replace("reader.observe(id(xs),", "reader.observe(id(other),")
        .replace("run(reader, true)", "run(reader, true, listOf(8))")
        .replace("run(reader, false)", "run(reader, false, listOf(8))");
    let side_effect_guard = text
        .replace("if (stop == true)", "if (stop)")
        .replace("if (stop)", "if (guardEffect(stop))")
        + "\nfun guardEffect(flag: Boolean): Boolean { println(\"guard\"); return flag }";
    for (candidate, operand) in [
        (side_effect_guard, "id(xs)"),
        (extra, "id(xs)"),
        (resource, "id(xs)"),
        (different_source, "id(other)"),
    ] {
        let rejected = UnitSource::analyze("outside-member-return.ko", &candidate)
            .err()
            .expect("ordinary early member is not general admission");
        assert!(
            rejected.report.diagnostics.iter().any(|(_, diagnostic)| {
                diagnostic.code().to_string() == "L0164"
                    && rejected.sources.slice(diagnostic.primary_span()) == Ok(operand)
            }),
            "{:?}",
            rejected.report.diagnostics
        );
    }

    fn new_entity(instruction: &crate::ssa::model::Instruction, entity: EntityId) -> bool {
        instruction.results.contains(&entity)
    }
}

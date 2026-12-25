use super::*;

#[test]
fn ordinary_shared_calls_forward_the_correct_one_of_two_entry_loans() {
    let source = r#"class Node(val tag: Int) {
    fun touch(): Int {
        if (this.tag == 7) { println("left") } else { println("right") }
        return this.tag
    }
}
fun run(left: Node, right: Node): Unit { left.touch(); right.touch(); left.touch() }
fun entry(): Unit { val left = Node(7); val right = Node(9); run(left, right) }"#;
    verify_two_root_sequence(
        source,
        [
            ("left.touch()", None),
            ("right.touch()", None),
            ("left.touch()", None),
        ],
        true,
        b"left\nright\nleft\n",
    );
}

#[test]
fn ordinary_two_root_sequence_forwards_one_exact_int_operand() {
    let source = r#"class Node(val tag: Int) {
    fun touch(): Int {
        if (this.tag == 7) { println("left") } else { println("right") }
        return this.tag
    }
    fun touchValue(own x: Int): Int {
        if (this.tag == 9 && x == 13) { println("right-value") }
        return x
    }
}
fun run(left: Node, right: Node): Unit { left.touch(); right.touchValue(13); left.touch() }
fun entry(): Unit { val left = Node(7); val right = Node(9); run(left, right) }"#;
    let expected = b"left\nright-value\nleft\n";
    verify_two_root_sequence(
        source,
        [
            ("left.touch()", None),
            ("right.touchValue(13)", Some(13)),
            ("left.touch()", None),
        ],
        true,
        expected,
    );

    let named = source.replace("right.touchValue(13)", "right.touchValue(x = 13)");
    assert_ne!(named, source);
    verify_two_root_sequence(
        &named,
        [
            ("left.touch()", None),
            ("right.touchValue(x = 13)", Some(13)),
            ("left.touch()", None),
        ],
        true,
        expected,
    );
}

#[test]
fn ordinary_two_root_sequence_proves_one_literal_value_call_per_root() {
    let source = r#"class Node(val tag: Int) {
    fun touch(): Int {
        if (this.tag == 7) { println("left") } else { println("right") }
        return this.tag
    }
    fun touchValue(own x: Int): Int {
        if (this.tag == 7 && x == 11) { println("left-value") }
        if (this.tag == 9 && x == 13) { println("right-value") }
        return x
    }
}
fun run(left: Node, right: Node): Unit { left.touchValue(11); right.touchValue(13); left.touch() }
fun entry(): Unit { val left = Node(7); val right = Node(9); run(left, right) }"#;
    verify_two_root_sequence(
        source,
        [
            ("left.touchValue(11)", Some(11)),
            ("right.touchValue(13)", Some(13)),
            ("left.touch()", None),
        ],
        true,
        b"left-value\nright-value\nleft\n",
    );

    let named_pair = source.replace("right.touchValue(13)", "right.touchValue(x = 13)");
    assert_ne!(named_pair, source);
    verify_two_root_sequence(
        &named_pair,
        [
            ("left.touchValue(11)", Some(11)),
            ("right.touchValue(x = 13)", Some(13)),
            ("left.touch()", None),
        ],
        true,
        b"left-value\nright-value\nleft\n",
    );

    let same_root = source.replace(
        "right.touchValue(13); left.touch()",
        "right.touch(); left.touchValue(11)",
    );
    assert_ne!(same_root, source);
    verify_two_root_sequence(
        &same_root,
        [
            ("left.touchValue(11)", Some(11)),
            ("right.touch()", None),
            ("left.touchValue(11)", Some(11)),
        ],
        true,
        b"left-value\nright\nleft-value\n",
    );

    // This migration changes only the repeated literal site bound. The
    // existing single named scalar limit still excludes two named sites.
    let repeated_named = same_root.replace("left.touchValue(11)", "left.touchValue(x = 11)");
    assert_ne!(repeated_named, same_root);
    verify_two_root_sequence(
        &repeated_named,
        [
            ("left.touchValue(x = 11)", Some(11)),
            ("right.touch()", None),
            ("left.touchValue(x = 11)", Some(11)),
        ],
        false,
        b"left-value\nright\nleft-value\n",
    );
}

fn verify_two_root_sequence(
    source: &str,
    expected_calls: [(&str, Option<i64>); 3],
    refine: bool,
    expected: &[u8],
) {
    use lang_frontend::ownership_checking::UnitReceiverOwnershipTarget;

    let mut sources = SourceMap::new();
    let (source_id, parsed) = unit_lower_test_support::parsed(&mut sources, "two_roots.ko", source);
    let (environment, types) = standard_environments();
    for input in [
        SourceUnitInput::new("root", "two_roots.ko", source_id, &parsed),
        SourceUnitInput::memory_document(source_id, &parsed),
    ] {
        let inputs = [input];
        let (names, typed, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let declaration = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|declaration| declaration.name() == "entry")
            .unwrap()
            .id();
        let mut facts = owned
            .ownership()
            .receiver_facts()
            .iter()
            .filter_map(|fact| {
                let span = fact.end_span();
                let text = sources.slice(span).unwrap();
                let (_, expected_scalar) = expected_calls
                    .iter()
                    .find(|(expected, _)| *expected == text)?;
                let descriptor = typed
                    .types()
                    .call(fact.call())
                    .expect("actual source-qualified member descriptor");
                if expected_scalar.is_some() {
                    let [mapped] = descriptor.arguments() else {
                        panic!("a complete one-to-one mapping for the scalar site");
                    };
                    use lang_frontend::type_checking::ParameterMode;
                    assert_eq!(
                        (
                            mapped.argument_index(),
                            mapped.parameter_index(),
                            mapped.mode()
                        ),
                        (0, 0, ParameterMode::Value)
                    );
                    assert!(!mapped.crosses_thread());
                } else {
                    assert!(descriptor.arguments().is_empty());
                }
                let UnitReceiverOwnershipTarget::Place(place) = fact.target() else {
                    panic!("expected exact imported root place");
                };
                assert!(place.is_root());
                Some((span.start(), fact.call(), place.root()))
            })
            .collect::<Vec<_>>();
        facts.sort_by_key(|fact| fact.0);
        let [first, second, third] = facts.as_slice() else {
            panic!("three distinct source-qualified receiver facts");
        };
        assert!(first.0 < second.0 && second.0 < third.0);
        assert_ne!(first.1, second.1);
        assert_ne!(first.1, third.1);
        assert_ne!(second.1, third.1);
        assert_eq!(first.1.source_unit(), second.1.source_unit());
        assert_eq!(first.1.source_unit(), third.1.source_unit());
        assert_eq!(first.2, third.2);
        assert_ne!(first.2, second.2);

        let ((lowered, routes), receipts) = crate::ssa::refine::receiver_receipt::observe(|| {
            crate::ssa::refine::observe_routing(|| {
                crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                    &sources,
                    &inputs,
                    &names,
                    &types,
                    &typed,
                    &owned,
                    declaration,
                )
            })
        });
        let (program, entry) = lowered.unwrap();
        verify_program(&program).unwrap();
        let module = &program.modules[0];
        let outer = module.function(entry).unwrap();
        let [outer_block] = outer.blocks.as_slice() else {
            panic!("straight-line outer");
        };
        let rows = outer_block
            .instructions
            .iter()
            .map(|id| outer.instruction(*id).unwrap())
            .collect::<Vec<_>>();
        let (call_at, callee, loans) = rows
            .iter()
            .enumerate()
            .find_map(|(index, row)| match &row.operation {
                Operation::DirectCall {
                    callee,
                    receiver: None,
                    arguments,
                } if sources.slice(row.origin.span()).unwrap() == "run(left, right)" => {
                    Some((index, *callee, arguments.as_slice()))
                }
                _ => None,
            })
            .expect("outer call to the original run");
        let [EntityId::Loan(left), EntityId::Loan(right)] = loans else {
            panic!("two distinct outer argument loans");
        };
        assert_ne!(left, right);
        let owners = rows
            .iter()
            .filter_map(|row| {
                if let Operation::HeapAllocate { .. } = row.operation {
                    let [EntityId::Value(owner)] = row.results.as_slice() else {
                        panic!("allocated owner");
                    };
                    Some(*owner)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(owners.len(), 2);
        let position = |predicate: &dyn Fn(&crate::ssa::model::Instruction) -> bool| {
            let positions = rows
                .iter()
                .enumerate()
                .filter_map(|(index, row)| predicate(row).then_some(index))
                .collect::<Vec<_>>();
            let [index] = positions.as_slice() else {
                panic!("one unique cleanup or formation action");
            };
            *index
        };
        for (&loan, &owner) in [left, right].into_iter().zip(&owners) {
            let root_at = position(&|row| row.operation == Operation::RootPlace { owner });
            let [EntityId::Place(place)] = rows[root_at].results.as_slice() else {
                panic!("root place for this owner");
            };
            let begin_at = position(&|row| {
                row.operation
                    == Operation::BorrowBegin {
                        place: *place,
                        kind: LoanKind::Shared,
                    }
                    && row.results.as_slice() == [EntityId::Loan(loan)]
            });
            let end_at = position(&|row| row.operation == Operation::BorrowEnd { loan });
            let drop_at = position(&|row| row.operation == Operation::Drop { owner });
            assert!(
                root_at < begin_at && begin_at < call_at && call_at < end_at && end_at < drop_at
            );
        }

        let run = module.function(callee).unwrap();
        assert_eq!(routes.contains(&run.name), refine, "{routes:?}");
        assert!(receipts.iter().all(|receipt| receipt.caller != callee));
        let [run_block] = run.blocks.as_slice() else {
            panic!("straight-line borrowed caller");
        };
        let [EntityId::Loan(left), EntityId::Loan(right)] = run_block.parameters.as_slice() else {
            panic!("exactly two imported entry loans");
        };
        assert_ne!(left, right);
        let inner = run_block
            .instructions
            .iter()
            .map(|id| run.instruction(*id).unwrap())
            .collect::<Vec<_>>();
        let forwards = inner
            .iter()
            .enumerate()
            .filter_map(|(call_at, row)| match &row.operation {
                Operation::DirectCall {
                    callee,
                    receiver: Some(EntityId::Loan(loan)),
                    arguments,
                } => {
                    let span = row.origin.span();
                    assert_eq!(span.source_id(), source_id);
                    let actual_call = sources.slice(span).unwrap();
                    let target = module.function(*callee).unwrap();
                    let definition = sources.slice(target.origin.span()).unwrap();
                    let (_, scalar) = expected_calls
                        .iter()
                        .find(|(expected, _)| *expected == actual_call)
                        .expect("one known exact source call");
                    if let Some(number) = scalar {
                        let [argument @ EntityId::Value(_)] = arguments.as_slice() else {
                            panic!("exact Value argument");
                        };
                        let (definition_at, value) = inner
                            .iter()
                            .enumerate()
                            .find(|(_, value)| value.results.as_slice() == [*argument])
                            .expect("actual scalar definition");
                        assert!(definition_at < call_at);
                        assert_eq!(
                            value.operation,
                            Operation::Constant(ScalarConstant::Integer((*number).into()))
                        );
                        assert!(definition.starts_with("fun touchValue("));
                        let parameters = &target
                            .block(target.entry_block().unwrap())
                            .unwrap()
                            .parameters;
                        assert!(matches!(
                            parameters.as_slice(),
                            [EntityId::Loan(_), EntityId::Value(_)]
                        ));
                    } else {
                        assert!(arguments.is_empty());
                        assert!(definition.starts_with("fun touch("));
                    }
                    Some((span.start(), *loan))
                }
                Operation::Constant(_) => None,
                other => {
                    panic!("only scalar or inherited loan forwards are expected, got {other:?}")
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(
            forwards,
            [(first.0, *left), (second.0, *right), (third.0, *left)]
        );
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations};
        assert_success(&run_counted_allocations(&llvm, 2), expected);
    }
}

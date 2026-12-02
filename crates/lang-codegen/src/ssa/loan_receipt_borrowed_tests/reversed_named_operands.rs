//! Distinguish lexical evaluation, parameter order, and inherited receiver custody.
use super::*;

#[test]
fn reversed_named_shared_operands_evaluate_lexically_and_use_abi_slot_order() {
    let text = r#"class Node {
    fun touch(own first: Int, own second: Int): Int {
        if (first == 7) { println("first=A") }
        if (second == 9) { println("second=B") }
        return first
    }
}
fun nextA(): Int { println("eval A"); return 7 }
fun nextB(): Int { println("eval B"); return 9 }
fun run(node: Node): Unit { node.touch(second = nextB(), first = nextA()) }
fun entry(): Unit { val node = Node(); run(node) }"#;
    verify_reversed_named(text, "nextB()", true);
    let with_input = text
        .replace(
            r#"fun nextB(): Int { println("eval B"); return 9 }"#,
            r#"fun nextB(own value: Int): Int { println("eval B"); return value }"#,
        )
        .replace("second = nextB()", "second = nextB(9)");
    assert_ne!(with_input, text);
    verify_reversed_named(&with_input, "nextB(9)", false);
}

fn verify_reversed_named(text: &str, second_producer: &str, refine: bool) {
    let member = format!("node.touch(second = {second_producer}, first = nextA())");
    let mut sources = SourceMap::new();
    let (source, parsed) = unit_lower_test_support::parsed(&mut sources, "reverse_named.ko", text);
    let (environment, types) = standard_environments();
    for input in [
        SourceUnitInput::new("root", "reverse_named.ko", source, &parsed),
        SourceUnitInput::memory_document(source, &parsed),
    ] {
        let inputs = [input];
        let (names, typed, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let call = owned
            .ownership()
            .receiver_facts()
            .iter()
            .find(|fact| sources.slice(fact.end_span()).unwrap() == member)
            .expect("actual source-qualified receiver fact");
        let descriptor = typed
            .types()
            .call(call.call())
            .expect("actual member call descriptor");
        let mut mapped = descriptor
            .arguments()
            .iter()
            .map(|argument| {
                (
                    argument.argument_index(),
                    argument.parameter_index(),
                    argument.mode(),
                )
            })
            .collect::<Vec<_>>();
        mapped.sort_by_key(|(argument, _, _)| *argument);
        use lang_frontend::type_checking::ParameterMode;
        assert_eq!(
            mapped,
            [(0, 1, ParameterMode::Value), (1, 0, ParameterMode::Value)]
        );
        let entry = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|declaration| declaration.name() == "entry")
            .unwrap()
            .id();
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| {
            crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &types, &typed, &owned, entry,
            )
        });
        let (program, entry) = lowered.expect("legal ordinary lowering");
        verify_program(&program).unwrap();
        let module = &program.modules[0];
        let outer = module.function(entry).unwrap();
        let [entry_block] = outer.blocks.as_slice() else {
            panic!("straight-line outer caller");
        };
        let unique = |predicate: fn(&Operation) -> bool| {
            let rows = entry_block
                .instructions
                .iter()
                .enumerate()
                .map(|(index, id)| (index, outer.instruction(*id).unwrap()))
                .filter(|(_, row)| predicate(&row.operation))
                .collect::<Vec<_>>();
            assert_eq!(rows.len(), 1);
            rows[0]
        };
        let (alloc_at, allocation) = unique(|op| matches!(op, Operation::HeapAllocate { .. }));
        let [EntityId::Value(owner)] = allocation.results.as_slice() else {
            panic!("the actual allocated owner");
        };
        let (root_at, root) = unique(|op| matches!(op, Operation::RootPlace { .. }));
        assert_eq!(root.operation, Operation::RootPlace { owner: *owner });
        let [EntityId::Place(place)] = root.results.as_slice() else {
            panic!("the owner's actual root place");
        };
        let (begin_at, begin) = unique(|op| matches!(op, Operation::BorrowBegin { .. }));
        assert_eq!(
            begin.operation,
            Operation::BorrowBegin {
                place: *place,
                kind: LoanKind::Shared
            }
        );
        let [EntityId::Loan(loan)] = begin.results.as_slice() else {
            panic!("outer shared loan");
        };
        let (call_at, call) = unique(|op| matches!(op, Operation::DirectCall { .. }));
        let Operation::DirectCall {
            callee,
            receiver: None,
            arguments,
        } = &call.operation
        else {
            panic!("actual outer call to run");
        };
        assert_eq!(sources.slice(call.origin.span()).unwrap(), "run(node)");
        assert_eq!(arguments.as_slice(), [EntityId::Loan(*loan)]);
        let (end_at, end) = unique(|op| matches!(op, Operation::BorrowEnd { .. }));
        assert_eq!(end.operation, Operation::BorrowEnd { loan: *loan });
        let (drop_at, drop) = unique(|op| matches!(op, Operation::Drop { .. }));
        assert_eq!(drop.operation, Operation::Drop { owner: *owner });
        assert!(alloc_at < root_at && root_at < begin_at && begin_at < call_at);
        assert!(call_at < end_at && end_at < drop_at);

        let run = module.function(*callee).unwrap();
        assert_eq!(
            routes.contains(&run.name),
            refine,
            "ordinary route mismatch: {routes:?}"
        );
        let [block] = run.blocks.as_slice() else {
            panic!("straight-line inherited borrower");
        };
        let [EntityId::Loan(imported)] = block.parameters.as_slice() else {
            panic!("the only entry loan");
        };
        let rows = block
            .instructions
            .iter()
            .map(|id| run.instruction(*id).unwrap())
            .collect::<Vec<_>>();
        let (produce_b, produce_a, forward, b_inputs) = match rows.as_slice() {
            [b, a, forward] if refine => (*b, *a, *forward, Vec::new()),
            [input, b, a, forward] if !refine => {
                assert_eq!(
                    input.operation,
                    Operation::Constant(ScalarConstant::Integer(9))
                );
                let [value @ EntityId::Value(_)] = input.results.as_slice() else {
                    panic!("producer's exact argument value");
                };
                (*b, *a, *forward, vec![*value])
            }
            rows => panic!("expected only producer/forward operations, got {rows:?}"),
        };
        let produced = |row: &crate::ssa::model::Instruction,
                        expression: &str,
                        function: &str,
                        expected: &[EntityId]| {
            let Operation::DirectCall {
                callee,
                receiver: None,
                arguments,
            } = &row.operation
            else {
                panic!("ordinary direct scalar producer");
            };
            assert_eq!(arguments.as_slice(), expected);
            assert_eq!(sources.slice(row.origin.span()).unwrap(), expression);
            let definition = module.function(*callee).unwrap().origin.span();
            assert!(sources.slice(definition).unwrap().starts_with(function));
            let [result @ EntityId::Value(_)] = row.results.as_slice() else {
                panic!("producer's actual scalar value");
            };
            *result
        };
        let b = produced(produce_b, second_producer, "fun nextB(", &b_inputs);
        let a = produced(produce_a, "nextA()", "fun nextA(", &[]);
        assert_ne!(a, b);
        let Operation::DirectCall {
            callee,
            receiver: Some(receiver),
            arguments,
        } = &forward.operation
        else {
            panic!("actual direct Shared member call");
        };
        assert_eq!(sources.slice(forward.origin.span()).unwrap(), member);
        assert_eq!(*receiver, EntityId::Loan(*imported));
        assert_eq!(
            arguments.as_slice(),
            [a, b],
            "actual parameter slots, not lexical order"
        );
        let method = module.function(*callee).unwrap();
        assert!(
            sources
                .slice(method.origin.span())
                .unwrap()
                .starts_with("fun touch(")
        );
        let method_entry = method.block(method.entry_block().unwrap()).unwrap();
        assert!(matches!(
            method_entry.parameters.as_slice(),
            [EntityId::Loan(_), EntityId::Value(_), EntityId::Value(_)]
        ));

        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations};
        assert_success(
            &run_counted_allocations(&llvm, 1),
            b"eval B\neval A\nfirst=A\nsecond=B\n",
        );
    }
}

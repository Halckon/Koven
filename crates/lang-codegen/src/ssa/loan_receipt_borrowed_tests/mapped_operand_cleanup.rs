//! A returned Int does not erase the cleanup obligation of a producer's argument.
use super::*;

const SOURCE: &str = r#"class Token {}
class Node {
    fun touch(own first: Int, own second: Int): Int {
        if (first == 7) { println("first=A") }
        if (second == 9) { println("second=B") }
        return first
    }
}
fun nextB(token: Token): Int { println("eval B"); return 9 }
fun nextA(): Int { println("eval A"); return 7 }
fun run(node: Node): Unit { node.touch(second = nextB(Token()), first = nextA()) }
fun entry(): Unit { val node = Node(); run(node) }"#;
#[test]
fn reversed_named_producers_retain_temporary_cleanup_before_the_next_operand() {
    verify_producers(SOURCE, "nextA()", &[1, 0]);
}

#[test]
fn reversed_named_producers_end_and_drop_two_independent_temporaries() {
    let text = SOURCE
        .replace("fun nextA(): Int", "fun nextA(token: Token): Int")
        .replace("first = nextA()", "first = nextA(Token())");
    assert_ne!(text, SOURCE);
    verify_producers(&text, "nextA(Token())", &[1, 2, 0]);
}

fn verify_producers(text: &str, producer_a: &str, release_order: &[usize]) {
    use lang_frontend::ownership_checking::UnitLoanTarget;
    let member_text = format!("node.touch(second = nextB(Token()), first = {producer_a})");
    let mut sources = SourceMap::new();
    let (source, parsed) = unit_lower_test_support::parsed(&mut sources, "named_cleanup.ko", text);
    let (environment, types) = standard_environments();
    for input in [
        SourceUnitInput::new("root", "named_cleanup.ko", source, &parsed),
        SourceUnitInput::memory_document(source, &parsed),
    ] {
        let inputs = [input];
        let (names, typed, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        // Check independently published ownership facts, not just the fact that
        // ordinary Refine happened to accept this body.
        let product = owned.ownership();
        let temporary_facts = product
            .loans()
            .iter()
            .filter(|loan| {
                let end = sources.slice(loan.end_span()).unwrap();
                end == "nextB(Token())" || (producer_a != "nextA()" && end == producer_a)
            })
            .collect::<Vec<_>>();
        assert_eq!(temporary_facts.len(), release_order.len() - 1);
        for fact in &temporary_facts {
            assert_eq!(
                fact.kind(),
                lang_frontend::ownership_checking::LoanKind::Shared
            );
            assert_eq!(fact.target(), &UnitLoanTarget::Temporary(fact.argument()));
            assert_eq!(sources.slice(fact.begin_span()).unwrap(), "Token()");
            let point = lang_frontend::ownership_checking::UnitDropPoint::CallReturn(fact.call());
            assert_eq!(
                product
                    .direct_call_loan_ends()
                    .iter()
                    .filter(|row| row.point() == point
                        && row.loan() == *fact
                        && row.preceding_drops() == 0)
                    .count(),
                1
            );
            assert_eq!(
                product
                    .drops()
                    .iter()
                    .filter(|row| row.point() == point
                        && row.target()
                            == lang_frontend::ownership_checking::UnitDropTarget::Temporary(
                                fact.argument()
                            )
                        && !row.is_conditional_temporary())
                    .count(),
                1
            );
        }
        if let [first, second] = temporary_facts.as_slice() {
            assert_ne!(first.call(), second.call());
            assert_ne!(first.argument(), second.argument());
        }
        let entry = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|declaration| declaration.name() == "entry")
            .unwrap()
            .id();
        let (result, routes) = crate::ssa::refine::observe_routing(|| {
            crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &types, &typed, &owned, entry,
            )
        });
        let (program, entry) = result.expect("legal ordinary lowering with a borrowed temporary");
        verify_program(&program).unwrap();
        let module = &program.modules[0];
        let outer = module.function(entry).unwrap();
        let run = outer
            .instructions
            .iter()
            .find_map(|row| {
                if let Operation::DirectCall {
                    callee,
                    receiver: None,
                    ..
                } = row.operation
                    && sources.slice(row.origin.span()).unwrap() == "run(node)"
                {
                    module.function(callee)
                } else {
                    None
                }
            })
            .expect("actual outer call to run");
        assert!(
            routes.contains(&run.name),
            "ordinary Refine must consume the validated nested cleanup: {routes:?}"
        );
        let [block] = run.blocks.as_slice() else {
            panic!("straight-line borrowed caller");
        };
        let [EntityId::Loan(imported)] = block.parameters.as_slice() else {
            panic!("outer Node loan is imported");
        };
        let rows = block
            .instructions
            .iter()
            .map(|id| run.instruction(*id).unwrap())
            .collect::<Vec<_>>();
        let unique = |predicate: &dyn Fn(&crate::ssa::model::Instruction) -> bool| {
            let matches = rows
                .iter()
                .enumerate()
                .filter(|(_, row)| predicate(row))
                .collect::<Vec<_>>();
            let [(index, instruction)] = matches.as_slice() else {
                panic!("one exact operation in the original block: {rows:?}");
            };
            (*index, **instruction)
        };
        let produce = |source_text: &str| {
            unique(&|row| {
                matches!(row.operation, Operation::DirectCall { receiver: None, .. })
                    && sources.slice(row.origin.span()).unwrap() == source_text
            })
        };
        let cleanup = |at, producer: &crate::ssa::model::Instruction| {
            let Operation::DirectCall { arguments, .. } = &producer.operation else {
                unreachable!();
            };
            let [EntityId::Loan(loan)] = arguments.as_slice() else {
                panic!("expected exact shared loan of the owned temporary");
            };
            assert_ne!(loan, imported);
            let (begin_at, begin) =
                unique(&|row| row.results.as_slice() == [EntityId::Loan(*loan)]);
            let Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } = begin.operation
            else {
                panic!("actual local borrow of the temporary");
            };
            let (root_at, root) = unique(&|row| row.results.as_slice() == [EntityId::Place(place)]);
            let Operation::RootPlace { owner } = root.operation else {
                panic!("loan's actual owner");
            };
            let (alloc_at, allocation) =
                unique(&|row| row.results.as_slice() == [EntityId::Value(owner)]);
            assert!(matches!(
                allocation.operation,
                Operation::HeapAllocate { .. }
            ));
            let (end_at, _) = unique(&|row| row.operation == Operation::BorrowEnd { loan: *loan });
            let (drop_at, _) = unique(&|row| row.operation == Operation::Drop { owner });
            assert!(alloc_at < root_at && root_at < begin_at && begin_at < at);
            assert!(at < end_at && end_at < drop_at);
            (alloc_at, drop_at, owner, *loan)
        };
        let (b_at, b) = produce("nextB(Token())");
        let (a_at, a) = produce(producer_a);
        let (_, drop_b, owner_b, loan_b) = cleanup(b_at, b);
        let latest_cleanup = if release_order.len() == 3 {
            let (alloc_a, drop_a, owner_a, loan_a) = cleanup(a_at, a);
            assert_ne!(owner_b, owner_a);
            assert_ne!(loan_b, loan_a);
            assert!(
                drop_b < alloc_a,
                "finish B's child before starting A's allocation"
            );
            drop_a
        } else {
            assert!(drop_b < a_at);
            a_at
        };
        let [b_result @ EntityId::Value(_)] = b.results.as_slice() else {
            panic!("actual Int received from B");
        };
        let [a_result @ EntityId::Value(_)] = a.results.as_slice() else {
            panic!("actual Int received from A");
        };
        let (member_at, member) = unique(&|row| {
            matches!(
                row.operation,
                Operation::DirectCall {
                    receiver: Some(_),
                    ..
                }
            ) && sources.slice(row.origin.span()).unwrap() == member_text
        });
        let Operation::DirectCall {
            receiver,
            arguments,
            ..
        } = &member.operation
        else {
            unreachable!()
        };
        assert_eq!(*receiver, Some(EntityId::Loan(*imported)));
        assert_eq!(arguments.as_slice(), [*a_result, *b_result]);
        assert!(latest_cleanup < member_at);
        assert_eq!(
            rows.iter()
                .filter(|row| matches!(row.operation, Operation::BorrowEnd { .. }))
                .count(),
            release_order.len() - 1,
            "only the child loans end in run"
        );
        assert_eq!(
            rows.iter()
                .filter(|row| matches!(row.operation, Operation::Drop { .. }))
                .count(),
            release_order.len() - 1,
            "only the child owners drop in run"
        );

        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        use crate::native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order,
        };
        // Outer Node is allocation 0. Both lexical children must die before it.
        assert_success(
            &run_counted_allocations_in_order(&llvm, release_order),
            b"eval B\neval A\nfirst=A\nsecond=B\n",
        );
    }
}

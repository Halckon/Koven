//! Copy a temporary class field, then consume the existing parent cleanup fact.
use super::*;
use crate::ssa::{model::EntityId, refine, verify::verify_program};

#[test]
fn direct_constructor_field_copy_reuses_refine_cleanup() {
    for receiver in ["Holder(7)", "(Holder(7))", "((Holder(7)))"] {
        for deinit in ["", " { deinit() {} }"] {
            let source = format!(
                "class Holder(val value: Int){deinit}\nfun entry(): Int = {receiver}.value"
            );
            for constants in [false, true] {
                let (result, routed) = refine::observe_routing(|| lower(&source, constants));
                let (program, _) = result.expect("complete constructor field facts lower");
                assert!(
                    routed
                        .iter()
                        .any(|name| name.starts_with("koven.test.entry.d")),
                    "{routed:?}"
                );
                assert_copy_cleanup(&program, false);
            }
        }
    }
}

#[test]
fn compatibility_route_remains_closed() {
    for constants in [false, true] {
        let source = "class Holder(val value: Int)\nfun entry(): Int = Holder(7).value";
        let result = refine::with_per_family_lowering(|| lower(source, constants));
        assert_eq!(
            result
                .err()
                .expect("compatibility route remains unsupported")
                .kind,
            LoweringErrorKind::UnsupportedNode
        );
    }
}

fn assert_copy_cleanup(program: &Program, factory: bool) {
    verify_program(program).unwrap();
    let function = entry(program);
    let allocations = function
        .instructions
        .iter()
        .enumerate()
        .filter(|(_, i)| {
            if factory {
                matches!(i.operation, Operation::DirectCall { .. })
            } else {
                matches!(i.operation, Operation::HeapAllocate { .. })
            }
        })
        .collect::<Vec<_>>();
    let [(allocation_index, allocation)] = allocations.as_slice() else {
        panic!("one constructor evaluation");
    };
    let [EntityId::Value(owner)] = allocation.results.as_slice() else {
        panic!("heap owner");
    };
    let reads = function
        .instructions
        .iter()
        .enumerate()
        .filter_map(|(i, instruction)| match instruction.operation {
            Operation::HeapFieldRead { receiver, .. } => Some((i, receiver)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [(read, loan)] = reads.as_slice() else {
        panic!("one actual field read");
    };
    let end = function
        .instructions
        .iter()
        .position(|instruction| instruction.operation == Operation::BorrowEnd { loan: *loan })
        .unwrap();
    let drops = function
        .instructions
        .iter()
        .enumerate()
        .filter(|(_, instruction)| instruction.operation == Operation::Drop { owner: *owner })
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let [drop] = drops.as_slice() else {
        panic!("exactly one cleanup of constructed parent");
    };
    assert!(allocation_index < read && *read < end && end < *drop);
    crate::llvm::render_verified_program(program).unwrap();
}

#[test]
fn owned_factory_field_copy_reuses_call_and_result_cleanup() {
    for receiver in ["make(7)", "(make(7))", "((make(7)))"] {
        for deinit in ["", " { deinit() {} }"] {
            let source = format!(
                "class Holder(val value: Int){deinit}\nfun make(own n: Int): Holder = Holder(n)\nfun entry(): Int = {receiver}.value"
            );
            for constants in [false, true] {
                let (result, routed) = refine::observe_routing(|| lower(&source, constants));
                let (program, _) = result.expect("owned factory result lowers");
                assert!(
                    routed
                        .iter()
                        .any(|name| name.starts_with("koven.test.entry.d")),
                    "{routed:?}"
                );
                assert_copy_cleanup(&program, true);
            }
        }
    }
}

#[test]
fn factory_borrow_argument_and_result_are_each_released_once() {
    let source = "class Holder(val value: Int) { deinit() {} }\nfun make(prefix: String, own n: Int): Holder = Holder(n)\nfun entry(): Int = (make(\"prefix\", 7)).value";
    for constants in [false, true] {
        let (program, _) = lower(source, constants).expect("factory keeps argument cleanup");
        assert_copy_cleanup(&program, true);
        let function = entry(&program);
        let strings = function
            .instructions
            .iter()
            .filter(|instruction| matches!(instruction.operation, Operation::StringLiteral { .. }))
            .collect::<Vec<_>>();
        let [string] = strings.as_slice() else {
            panic!("one argument owner");
        };
        let [EntityId::Value(owner)] = string.results.as_slice() else {
            panic!("string result");
        };
        let drops = function
            .instructions
            .iter()
            .enumerate()
            .filter_map(|(i, instruction)| {
                (instruction.operation == Operation::Drop { owner: *owner }).then_some(i)
            })
            .collect::<Vec<_>>();
        let [drop] = drops.as_slice() else {
            panic!("one argument cleanup");
        };
        let call = function
            .instructions
            .iter()
            .position(|instruction| matches!(instruction.operation, Operation::DirectCall { .. }))
            .unwrap();
        let read = function
            .instructions
            .iter()
            .position(|instruction| {
                matches!(instruction.operation, Operation::HeapFieldRead { .. })
            })
            .unwrap();
        assert!(call < *drop && *drop < read);
    }
}

#[test]
fn diverging_factory_receiver_preserves_only_the_evaluated_prefix() {
    for argument in ["return 9", "stop()"] {
        let call = format!("make(\"prefix\", {argument})");
        for receiver in [call.clone(), format!("({call})"), format!("(({call}))")] {
            let source = format!(
                "class Holder(val value: Int)\nfun make(prefix: String, own n: Int): Holder = Holder(n)\nfun stop(): Nothing = stop()\nfun entry(): Int {{ return {receiver}.value }}"
            );
            for constants in [false, true] {
                let (result, routed) = refine::observe_routing(|| lower(&source, constants));
                let (program, _) = result.expect("non-dispatching factory prefix lowers");
                assert!(
                    routed
                        .iter()
                        .any(|name| name.starts_with("koven.test.entry.d")),
                    "{routed:?}"
                );
                verify_program(&program).unwrap();
                let function = entry(&program);
                assert!(function.instructions.iter().all(|i| !matches!(
                    i.operation,
                    Operation::HeapAllocate { .. } | Operation::HeapFieldRead { .. }
                )));
                for instruction in &function.instructions {
                    if let Operation::DirectCall { callee, .. } = instruction.operation {
                        let called = program
                            .modules
                            .iter()
                            .flat_map(|m| &m.functions)
                            .find(|f| f.id == callee)
                            .unwrap();
                        assert!(
                            called.name.contains(".stop."),
                            "unexpected call {}",
                            called.name
                        );
                    }
                }
                let strings = function
                    .instructions
                    .iter()
                    .filter(|i| matches!(i.operation, Operation::StringLiteral { .. }))
                    .collect::<Vec<_>>();
                let [string] = strings.as_slice() else {
                    panic!("one evaluated prefix");
                };
                let [EntityId::Value(owner)] = string.results.as_slice() else {
                    panic!("prefix owner");
                };
                let drops = function
                    .instructions
                    .iter()
                    .filter(|i| i.operation == Operation::Drop { owner: *owner })
                    .count();
                assert_eq!(drops, usize::from(argument == "return 9"));
                if argument == "return 9" {
                    let place_instruction = function
                        .instructions
                        .iter()
                        .find(|i| i.operation == Operation::RootPlace { owner: *owner })
                        .unwrap();
                    let [EntityId::Place(place)] = place_instruction.results.as_slice() else {
                        panic!("prefix root place");
                    };
                    let borrow = function.instructions.iter().find(|i| matches!(i.operation, Operation::BorrowBegin { place: p, .. } if p == *place)).unwrap();
                    let [EntityId::Loan(loan)] = borrow.results.as_slice() else {
                        panic!("prefix loan");
                    };
                    let end = function
                        .instructions
                        .iter()
                        .position(|i| i.operation == Operation::BorrowEnd { loan: *loan })
                        .unwrap();
                    let drop = function
                        .instructions
                        .iter()
                        .position(|i| i.operation == Operation::Drop { owner: *owner })
                        .unwrap();
                    assert!(end < drop);
                }

                let returns = function
                    .blocks
                    .iter()
                    .filter_map(|block| block.terminator.as_ref())
                    .filter(|term| {
                        matches!(term.kind, crate::ssa::model::TerminatorKind::Return { .. })
                    })
                    .count();
                assert_eq!(returns, usize::from(argument == "return 9"));
                crate::llvm::render_verified_program(&program).unwrap();
            }
        }
    }
}

#[test]
fn non_dispatching_factory_calls_release_only_their_evaluated_prefixes() {
    for (body, prefix_count) in [
        (
            "fun entry(): Int { make(\"prefix\", return 9); return 0 }",
            1,
        ),
        (
            "fun number(prefix: String, own n: Int): Int = n\nfun entry(): Int = make(\"outer\", number(\"inner\", return 9)).value",
            2,
        ),
    ] {
        let source = format!(
            "class Holder(val value: Int)\nfun make(prefix: String, own n: Int): Holder = Holder(n)\n{body}"
        );
        for constants in [false, true] {
            let (program, _) =
                lower(&source, constants).expect("direct and nested source call prefixes lower");
            verify_program(&program).unwrap();
            let function = entry(&program);
            assert!(function.instructions.iter().all(|i| !matches!(
                i.operation,
                Operation::DirectCall { .. }
                    | Operation::HeapAllocate { .. }
                    | Operation::HeapFieldRead { .. }
            )));
            let owners = function
                .instructions
                .iter()
                .filter_map(|i| {
                    if matches!(i.operation, Operation::StringLiteral { .. }) {
                        let [EntityId::Value(owner)] = i.results.as_slice() else {
                            panic!("one owned String prefix");
                        };
                        Some(*owner)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            let drops = function
                .instructions
                .iter()
                .filter_map(|i| {
                    if let Operation::Drop { owner } = i.operation {
                        Some(owner)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            assert_eq!(owners.len(), prefix_count);
            assert_eq!(drops, owners.iter().rev().copied().collect::<Vec<_>>());
            for owner in owners {
                let root = function
                    .instructions
                    .iter()
                    .find(|i| i.operation == Operation::RootPlace { owner })
                    .unwrap();
                let [EntityId::Place(place)] = root.results.as_slice() else {
                    panic!("the prefix owner has a root place");
                };
                let begin = function.instructions.iter().find(|i| matches!(
                    i.operation,
                    Operation::BorrowBegin { place: p, kind: crate::ssa::model::LoanKind::Shared }
                        if p == *place
                )).unwrap();
                let [EntityId::Loan(loan)] = begin.results.as_slice() else {
                    panic!("the prefix establishes its own shared loan");
                };
                let end = function
                    .instructions
                    .iter()
                    .position(|i| i.operation == Operation::BorrowEnd { loan: *loan })
                    .unwrap();
                let drop = function
                    .instructions
                    .iter()
                    .position(|i| i.operation == Operation::Drop { owner })
                    .unwrap();
                assert!(end < drop, "each loan ends before its owner drops");
            }
            let returns = function
                .blocks
                .iter()
                .filter_map(|block| {
                    use crate::ssa::model::TerminatorKind;
                    match &block.terminator.as_ref()?.kind {
                        TerminatorKind::Return { values } => Some(values.as_slice()),
                        _ => None,
                    }
                })
                .collect::<Vec<_>>();
            let [[returned]] = returns.as_slice() else {
                panic!("the abandoned call has exactly one early result");
            };
            let nine = Operation::Constant(crate::ssa::model::ScalarConstant::Integer(9));
            assert!(function.instructions.iter().any(|i| {
                i.operation == nine && i.results.as_slice() == [EntityId::Value(*returned)]
            }));
            crate::llvm::render_verified_program(&program).unwrap();
        }
    }
}

mod constructor_prefix;

/// SPEC-1375：临时父对象的 `String` 字段经借用参与比较，不移出字段；父对象在比较后析构一次。
#[test]
fn direct_temporary_move_only_field_is_compared_in_place() {
    for receiver in [
        "Bundle(\"owned\", 7)",
        "(Bundle(\"owned\", 7))",
        "((Bundle(\"owned\", 7)))",
    ] {
        for constants in [false, true] {
            let source = format!(
                "class Bundle(val text: String, val count: Int)\nfun entry(): Boolean = {receiver}.text == \"owned\""
            );
            let (program, _) = lower(&source, constants).expect("temporary String field compares");
            verify_program(&program).unwrap();
            let instructions = &entry(&program).instructions;
            let owner = instructions
                .iter()
                .find_map(|i| match (&i.operation, i.results.as_slice()) {
                    (Operation::HeapAllocate { .. }, [EntityId::Value(owner)]) => Some(*owner),
                    _ => None,
                })
                .expect("one constructor evaluation");
            let positions = |matches: &dyn Fn(&Operation) -> bool| {
                instructions
                    .iter()
                    .enumerate()
                    .filter_map(|(at, i)| matches(&i.operation).then_some(at))
                    .collect::<Vec<_>>()
            };
            let drops = positions(&|operation| *operation == Operation::Drop { owner });
            let ends = positions(&|operation| matches!(operation, Operation::BorrowEnd { .. }));
            let [drop] = drops.as_slice() else {
                panic!("the parent drops exactly once: {source}");
            };
            assert!(
                !ends.is_empty() && ends.iter().any(|end| end < drop),
                "the field loan ends before its parent drops: {source}"
            );
            assert!(
                positions(&|operation| matches!(operation, Operation::HeapFieldRead { .. }))
                    .is_empty(),
                "the field is borrowed, never read out as an owner: {source}"
            );
            crate::llvm::render_verified_program(&program).unwrap();
        }
    }
}

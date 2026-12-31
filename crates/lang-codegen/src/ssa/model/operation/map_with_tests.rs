//! 正常源码产物的真实 slot、共享 callback 与清理合同；不改写 IR。
use crate::ssa::{
    borrow_memory_test_support::single as memory_unit, borrow_storage_contract_tests::unit,
    model::*, verify::verify_program,
};
#[test]
fn map_with_memory_and_rooted_verify_real_slot_callback_and_temporary_cleanup() {
    for (name, text, _) in crate::native_map_with_cases::cases() {
        for program in [memory_unit(&text).unwrap(), unit(&text).unwrap()] {
            verify_program(&program).unwrap();
            let module = &program.modules[0];
            let llvm = crate::llvm::render_verified_program(&program).unwrap();
            let mut queries = 0;
            for function in &module.functions {
                for (index, i) in function.instructions.iter().enumerate() {
                    let Operation::MapWithValue {
                        source,
                        key,
                        action,
                    } = i.operation
                    else {
                        continue;
                    };
                    queries += 1;
                    let result = function.entity(i.results[0]).unwrap().ty;
                    assert!(crate::ssa::verify_ownership::root_exchange::integer::map::verify_map_operation(
                        module,
                        function,
                        &i.operation,
                        &[result]
                    ));
                    assert!(!crate::ssa::verify_ownership::root_exchange::integer::map::verify_map_operation(
                        module,
                        function,
                        &Operation::MapWithValue {
                            source: action,
                            key,
                            action
                        },
                        &[result]
                    ));
                    assert!(!crate::ssa::verify_ownership::root_exchange::integer::map::verify_map_operation(
                        module,
                        function,
                        &Operation::MapWithValue {
                            source,
                            key,
                            action: source
                        },
                        &[result]
                    ));
                    assert!(!crate::ssa::verify_ownership::root_exchange::integer::map::verify_map_operation(
                        module,
                        function,
                        &i.operation,
                        &[function.entity(EntityId::Loan(source)).unwrap().ty]
                    ));
                    let source_type = function
                        .entity(EntityId::Loan(source))
                        .unwrap()
                        .ty
                        .semantic_type();
                    let value_type = module.map_container(source_type).unwrap().2;
                    let action_type = function
                        .entity(EntityId::Loan(action))
                        .unwrap()
                        .ty
                        .semantic_type();
                    let signature = module.callable_signature(action_type).unwrap();
                    assert_eq!(
                        signature.parameters,
                        [EntityType::Loan {
                            kind: LoanKind::Shared,
                            target: value_type
                        }]
                    );
                    assert!(signature.returns.is_empty());
                    let end = |target| {
                        function.instructions.iter().position(
                            |j| matches!(j.operation,Operation::BorrowEnd {loan} if loan==target),
                        )
                    };
                    let action_end = end(action).unwrap();
                    assert!(index < action_end);
                    let EntityId::Loan(key_loan) = key else {
                        unreachable!()
                    };
                    let key_end = end(key_loan).unwrap();
                    assert!(index < key_end);
                    if let Some(source_end) = end(source) {
                        assert!(index < source_end);
                    }
                    // A real temporary key/callback must be dropped after its loan has ended.
                    for (loan, ended) in [(key_loan, key_end), (action, action_end)] {
                        let place = function
                            .instructions
                            .iter()
                            .find_map(|j| match j.operation {
                                Operation::BorrowBegin { place, .. }
                                    if j.results == [EntityId::Loan(loan)] =>
                                {
                                    Some(place)
                                }
                                _ => None,
                            });
                        let owner = place.and_then(|place| {
                            function
                                .instructions
                                .iter()
                                .find_map(|j| match j.operation {
                                    Operation::RootPlace { owner }
                                        if j.results == [EntityId::Place(place)] =>
                                    {
                                        Some(owner)
                                    }
                                    _ => None,
                                })
                        });
                        if let Some(owner)=owner.and_then(|owner|function.instructions.iter().position(|j|matches!(j.operation,Operation::Drop {owner:current} if current==owner))) {assert!(ended<owner,"{name}");}
                    }
                }
            }
            assert!(queries > 0);
            assert_eq!(
                llvm.lines()
                    .filter(|l| l.contains("with.value.slot")
                        && l.contains(" = getelementptr")
                        && l.ends_with(", i32 0, i32 2"))
                    .count(),
                queries
            );
            for body in llvm
                .split("with.found")
                .skip(1)
                .filter(|s| s.starts_with(':'))
            {
                let found = body.split("with.missing").next().unwrap();
                assert_eq!(found.lines().filter(|l| l.contains("call void")).count(), 1);
            }
        }
    }
}

#[test]
fn map_with_value_rejects_a_non_returning_callback_signature() {
    use crate::ssa::verify::{VerifyErrorKind, VerifyLocation};

    let (_, text, _) = crate::native_map_with_cases::cases()
        .into_iter()
        .next()
        .unwrap();
    let mut program = unit(&text).unwrap();
    let module = &mut program.modules[0];
    let (instruction, ty) = module
        .functions
        .iter()
        .find_map(|function| {
            function.instructions.iter().find_map(|instruction| {
                let Operation::MapWithValue { action, .. } = instruction.operation else {
                    return None;
                };
                let ty = function.entity(EntityId::Loan(action))?.ty.semantic_type();
                Some((instruction.id, ty))
            })
        })
        .unwrap();
    let (SsaTypeKind::FunctionPointer { signature }
    | SsaTypeKind::ConcreteClosure { signature, .. }) = &mut module.types[ty.index()]
    else {
        panic!("expected a callback");
    };
    signature.never_returns = true;
    assert!(
        verify_program(&program)
            .unwrap_err()
            .errors
            .iter()
            .any(|error| {
                error.location == VerifyLocation::Instruction(instruction)
                    && matches!(error.kind, VerifyErrorKind::OperationContract { .. })
            })
    );
}

#[test]
fn map_with_inout_reborrows_shared_and_ends_only_query_loans_in_both_units() {
    let text = r#"fun visit(inout m: MutableMap<String, String>): Boolean {
    return m.withValue("a", { value -> println(value) })
}
fun entry(): Unit {
    var m = mutableMapOf<String, String>()
    m.put("a".clone(), "old".clone())
    println("${visit(&m)}")
}"#;
    for program in [memory_unit(text).unwrap(), unit(text).unwrap()] {
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = &program.modules[0];
        let mut count = 0;
        for function in &module.functions {
            for (query, instruction) in function.instructions.iter().enumerate() {
                let Operation::MapWithValue {
                    source,
                    key,
                    action,
                } = instruction.operation
                else {
                    continue;
                };
                count += 1;
                let EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                } = function.entity(EntityId::Loan(source)).unwrap().ty
                else {
                    panic!(
                        "Map query must consume the shared reborrow, not the caller's exclusive loan"
                    );
                };
                let (formation, parent) = function
                    .instructions
                    .iter()
                    .enumerate()
                    .find_map(|(index, row)| match row.operation {
                        Operation::SharedReborrow { source: parent }
                            if row.results == [EntityId::Loan(source)] =>
                        {
                            Some((index, parent))
                        }
                        _ => None,
                    })
                    .expect("query uses its own physical SharedReborrow");
                let incoming = function.entity(EntityId::Loan(parent)).unwrap();
                assert_eq!(
                    incoming.ty,
                    EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        target
                    }
                );
                assert!(matches!(
                    incoming.definition,
                    Definition::BlockParameter { .. }
                ));
                assert!(formation < query);
                let end = |loan| {
                    function.instructions.iter().enumerate().filter_map(|(index, row)| {
                    matches!(row.operation, Operation::BorrowEnd { loan: ended } if ended == loan).then_some(index)
                }).collect::<Vec<_>>()
                };
                let EntityId::Loan(key) = key else {
                    panic!("query uses a loan of the temporary key")
                };
                let [action_end] = end(action)[..] else {
                    panic!("one callback end")
                };
                let [key_end] = end(key)[..] else {
                    panic!("one key end")
                };
                let [source_end] = end(source)[..] else {
                    panic!("one query receiver end")
                };
                assert!(query < action_end && action_end < key_end && key_end < source_end);
                assert!(
                    end(parent).is_empty(),
                    "caller owns the incoming exclusive loan"
                );
                let result = function.entity(instruction.results[0]).unwrap().ty;
                assert!(!crate::ssa::verify_ownership::root_exchange::integer::map::verify_map_operation(
                    module, function,
                    &Operation::MapWithValue { source: parent, key: EntityId::Loan(key), action },
                    &[result]
                ));
            }
        }
        assert_eq!(count, 1);
    }
}

#[test]
fn mbc02_inline_field_ordinary_callback_physical_child_both_units() {
    for (inout, capture) in [(false, false), (true, false), (true, true)] {
        let mode = if inout { "inout" } else { "borrow" };
        let param = if capture { ", row: String" } else { "" };
        let tail = if capture { "; println(row)" } else { "" };
        let receiver = if inout { "&m" } else { "m" };
        let arg = if capture { ", \"fixed\"" } else { "" };
        let text = format!(
            r#"value class Entry(val label: String)
fun visit({mode} m: MutableMap<String, Entry>{param}): Boolean {{
    return m.withValue("a", {{ value -> println(value.label){tail} }})
}}
fun entry(): Unit {{
    var m = mutableMapOf<String, Entry>()
    m.put("a".clone(), Entry("old".clone()))
    println("${{visit({receiver}{arg})}}")
}}"#
        );
        for program in [memory_unit(&text).unwrap(), unit(&text).unwrap()] {
            verify_program(&program).unwrap();
            crate::llvm::render_verified_program(&program).unwrap();
            let module = &program.modules[0];
            let [(caller, query)] = module
                .functions
                .iter()
                .flat_map(|function| {
                    function.instructions.iter().filter_map(move |row| {
                        matches!(row.operation, Operation::MapWithValue { .. })
                            .then_some((function, row))
                    })
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual Map query");
            };
            let Operation::MapWithValue {
                source,
                key,
                action,
            } = query.operation
            else {
                unreachable!()
            };
            let defining = |entity| {
                let Definition::InstructionResult { instruction, .. } =
                    caller.entity(entity).unwrap().definition
                else {
                    panic!("actual local definition")
                };
                caller.instruction(instruction).unwrap()
            };
            let action_formation = defining(EntityId::Loan(action));
            let backing = match action_formation.operation {
                Operation::CallableViewOf { source } | Operation::SharedReborrow { source } => {
                    source
                }
                _ => action,
            };
            let Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } = defining(EntityId::Loan(backing)).operation
            else {
                panic!("actual action loan");
            };
            let Operation::RootPlace { owner } = defining(EntityId::Place(place)).operation else {
                panic!("actual action owner")
            };
            let formed = defining(EntityId::Value(owner));
            let thunk = match formed.operation {
                Operation::FunctionAddress { target } if !capture => target,
                Operation::ClosureConstruct { thunk, .. } if capture => thunk,
                ref other => panic!("exact direct action: {other:?}"),
            };
            let thunk = module.function(thunk).unwrap();
            assert_eq!(thunk.origin.span(), formed.origin.span());
            let map_type = caller
                .entity(EntityId::Loan(source))
                .unwrap()
                .ty
                .semantic_type();
            let value_type = module.map_container(map_type).unwrap().2;
            let entry = thunk.block(thunk.entry_block().unwrap()).unwrap();
            let EntityId::Loan(parent) = *entry.parameters.last().unwrap() else {
                panic!("callback formal loan");
            };
            assert_eq!(
                thunk.entity(EntityId::Loan(parent)).unwrap().ty,
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: value_type,
                }
            );
            let [(formation, child)] = thunk
                .instructions
                .iter()
                .filter_map(|row| match row.operation {
                    Operation::SharedFieldLoan { base, field: 0 } if base == parent => {
                        let [EntityId::Loan(child)] = row.results.as_slice() else {
                            panic!("one inline child")
                        };
                        Some((row, *child))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact formal's inline child, not a heap field");
            };
            assert_eq!(
                thunk.entity(EntityId::Loan(child)).unwrap().ty,
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: module.aggregate_fields(value_type).unwrap()[0],
                }
            );
            let [print] = thunk
                .instructions
                .iter()
                .filter(|row| row.operation == Operation::PrintString { value: child })
                .collect::<Vec<_>>()[..]
            else {
                panic!("same physical child print");
            };
            let [end] = thunk
                .instructions
                .iter()
                .filter(|row| row.operation == Operation::BorrowEnd { loan: child })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual child End");
            };
            assert!(formation.id.index() < print.id.index() && print.id.index() < end.id.index());
            assert_eq!(formation.block, print.block);
            assert_eq!(print.block, end.block);
            assert!(
                !thunk
                    .instructions
                    .iter()
                    .any(|row| row.operation == Operation::BorrowEnd { loan: parent })
            );
            let end_of = |loan| {
                caller
                    .instructions
                    .iter()
                    .find(|row| row.operation == Operation::BorrowEnd { loan })
                    .map(|row| row.id.index())
            };
            let EntityId::Loan(key) = key else {
                panic!("actual key loan");
            };
            let action_end = end_of(action).unwrap();
            let key_end = end_of(key).unwrap();
            assert!(query.id.index() < action_end && action_end < key_end);
            if inout {
                let Operation::SharedReborrow { source: incoming } =
                    defining(EntityId::Loan(source)).operation
                else {
                    panic!("query-only map reborrow");
                };
                assert!(key_end < end_of(source).unwrap());
                assert!(end_of(incoming).is_none());
            } else {
                assert!(end_of(source).is_none());
            }
        }
    }
}

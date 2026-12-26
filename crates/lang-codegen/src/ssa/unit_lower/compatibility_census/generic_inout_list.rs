//! SPEC-0719 original generic Inout receiver and physical element delivery.
use super::{Counts, UnitSource, observe};
use crate::ssa::{
    borrow_memory_test_support::borrowed_cleanup_carrier::{incoming, parameter, result},
    model::{
        EntityId, EntityType, Function, LoanKind, Module, Operation, Origin,
        SequentialContainerKind, SsaTypeKind,
    },
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::SymbolKind,
    parser::{Expression, Item, NameMarker},
    source::Span,
};
use std::collections::BTreeSet;

const P40: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../conformance/probes/p40_nested_generic_class.ko"
));

fn native_string_source() -> &'static str {
    let native = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/native_cli/mutable_list_delivery.rs"
    ));
    native
        .split_once("fn generic_mutable_list_field_append_writes_back() {")
        .unwrap()
        .1
        .split_once("r#\"")
        .unwrap()
        .1
        .split_once("\"#,")
        .unwrap()
        .0
}

fn exact_refine(function: &Function, routes: &Counts) {
    let span = function.origin.span();
    let key = (function.name.clone(), span.start(), span.end());
    let completed: Vec<_> = routes
        .iter()
        .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
        .collect();
    assert_eq!(completed, ["refine"], "{key:?}");
}

fn actual_root(function: &Function, entity: EntityId, root: EntityId) -> bool {
    let mut pending = vec![entity];
    let mut seen = BTreeSet::new();
    let mut roots = BTreeSet::new();
    while let Some(entity) = pending.pop() {
        if !seen.insert(entity) {
            continue;
        }
        assert_eq!(
            function.entity(entity).unwrap().ty,
            function.entity(root).unwrap().ty
        );
        if let Some((block, slot)) = parameter(function, entity)
            && Some(block) != function.entry_block()
        {
            let edges = incoming(function, block);
            assert!(!edges.is_empty());
            pending.extend(edges.iter().map(|(_, edge)| edge.arguments[slot]));
        } else {
            roots.insert(entity);
        }
    }
    roots == BTreeSet::from([root])
}

fn member_spans(unit: &UnitSource, name: &str) -> (Span, Span) {
    let ast = unit.parsed().ast().items();
    let [class] = unit
        .parsed()
        .roots()
        .iter()
        .filter_map(|root| {
            let Item::Classifier(classifier) = ast.get(*root).ok()?.payload() else {
                return None;
            };
            Some(classifier)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("exact authored Stack classifier");
    };
    let [pair] = class
        .body
        .as_ref()
        .unwrap()
        .members
        .iter()
        .filter_map(|id| {
            let outer = ast.get(*id).ok()?;
            let mut inner = outer;
            while let Item::Modified { declaration, .. } = inner.payload() {
                inner = ast.get(*declaration).ok()?;
            }
            let Item::Function {
                name: NameMarker::Present(span),
                ..
            } = inner.payload()
            else {
                return None;
            };
            (unit.sources().slice(*span) == Ok(name)).then_some((outer.span(), inner.span()))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("unique original member {name}");
    };
    pair
}

fn actual_member<'a>(module: &'a Module, unit: &UnitSource, name: &str) -> &'a Function {
    // Modifier wrapper and actual function item are exact authored spans.
    let (outer, inner) = member_spans(unit, name);
    let [function] = module
        .functions
        .iter()
        .filter(|f| f.origin == Origin::Source(outer) || f.origin == Origin::Source(inner))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual instance of {name}");
    };
    function
}

#[test]
fn original_generic_list_receivers_refine_exact_inout_field_and_owned_element_abi() {
    let string = native_string_source();
    assert!(string.contains("stack.push(\"five\" + \"!\")"));
    for (source, strings, methods) in [
        (P40, false, &["push"][..]),
        (string, true, &["push", "pushExplicit"][..]),
    ] {
        for analyze in [UnitSource::analyze, UnitSource::analyze_rooted] {
            let unit = analyze("generic-list-receiver.ko", source).unwrap();
            unit.assert_frontend_clean();
            assert_eq!(
                unit.sources().source_text(unit.parsed().source_id()),
                Ok(source)
            );
            let main = unit.declaration("main", SymbolKind::Function);
            let (lowered, routes) = observe(|| unit.lower_entry(main));
            let (program, entry) = lowered.expect("ordinary original Unit");
            verify_program(&program).unwrap();
            crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
            let module = program.module(entry.module()).unwrap();
            let caller = module.function(entry).unwrap();
            assert_eq!(caller.origin, Origin::Source(unit.declaration_span(main)));
            exact_refine(caller, &routes);
            let [construction] = caller
                .instructions
                .iter()
                .filter(|row| matches!(row.operation, Operation::HeapAllocate { .. }))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one Stack heap owner");
            };
            let [owner @ EntityId::Value(_)] = construction.results.as_slice() else {
                panic!("actual caller owner");
            };
            let owner_ty = caller.entity(*owner).unwrap().ty.semantic_type();
            let mut seen_calls = BTreeSet::new();
            for &name in methods {
                let member = actual_member(module, &unit, name);
                exact_refine(member, &routes);
                let [block] = member.blocks.as_slice() else {
                    panic!("straight-line append member");
                };
                let [
                    receiver @ EntityId::Loan(base),
                    actual @ EntityId::Value(element),
                ] = block.parameters.as_slice()
                else {
                    panic!("Inout receiver then owned element formal");
                };
                let receiver_ty = EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target: owner_ty,
                };
                assert_eq!(member.receiver(), Some(receiver_ty));
                assert_eq!(member.entity(*receiver).unwrap().ty, receiver_ty);
                let element_ty = member.entity(*actual).unwrap().ty.semantic_type();
                assert_eq!(
                    member.entity(*actual).unwrap().ty,
                    EntityType::Value(element_ty)
                );
                if strings {
                    assert_eq!(
                        module.type_kind(element_ty),
                        Some(&SsaTypeKind::StringOwner)
                    );
                } else {
                    assert_eq!(
                        module.type_kind(element_ty),
                        Some(&SsaTypeKind::Integer {
                            bits: 32,
                            signed: true
                        })
                    );
                }
                let [append] = member
                    .instructions
                    .iter()
                    .filter(|row| matches!(row.operation, Operation::ContainerAppendInout { .. }))
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual field append");
                };
                let Operation::ContainerAppendInout {
                    loan,
                    element: appended,
                } = append.operation
                else {
                    unreachable!();
                };
                assert_eq!(appended, *element);
                assert!(append.results.is_empty());
                let projection = result(member, EntityId::Loan(loan)).unwrap();
                assert_eq!(
                    projection.operation,
                    Operation::ExclusiveHeapFieldLoan {
                        base: *base,
                        field: 0
                    }
                );
                let EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target: list_ty,
                } = member.entity(EntityId::Loan(loan)).unwrap().ty
                else {
                    panic!("actual field loan");
                };
                assert_eq!(
                    module.type_kind(list_ty),
                    Some(&SsaTypeKind::SequentialContainer {
                        kind: SequentialContainerKind::MutableList,
                        element: element_ty
                    })
                );
                let Some(SsaTypeKind::HeapOwner {
                    payload: Some(payload),
                    boxed: false,
                    ..
                }) = module.type_kind(owner_ty)
                else {
                    panic!("concrete class payload");
                };
                let Some(SsaTypeKind::Aggregate { fields, .. }) = module.type_kind(*payload) else {
                    panic!("actual heap storage");
                };
                assert_eq!(fields.as_slice(), [list_ty]);
                let [end] = member
                    .instructions
                    .iter()
                    .filter(|row| row.operation == Operation::BorrowEnd { loan })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one field loan end");
                };
                let position = |id| block.instructions.iter().position(|r| *r == id).unwrap();
                assert!(
                    position(projection.id) < position(append.id)
                        && position(append.id) < position(end.id)
                );
                assert!(!member.instructions.iter().any(|row|
                    matches!(row.operation, Operation::Drop { .. })
                    || matches!(row.operation, Operation::BorrowEnd { loan } if loan == *base)));

                let expressions = unit.parsed().ast().expressions();
                let authored: Vec<_> = expressions
                    .iter()
                    .filter_map(|(_, node)| {
                        let Expression::Call {
                            callee, arguments, ..
                        } = node.payload()
                        else {
                            return None;
                        };
                        let callee = expressions.get(*callee).ok()?;
                        let Expression::Member { name_span, .. } = callee.payload() else {
                            return None;
                        };
                        let [argument] = arguments.as_slice() else {
                            return None;
                        };
                        (unit.sources().slice(*name_span) == Ok(name))
                            .then_some((node.span(), expressions.get(argument.value).ok()?.span()))
                    })
                    .collect();
                assert_eq!(
                    authored.len(),
                    if strings {
                        if name == "push" { 3 } else { 2 }
                    } else {
                        1
                    }
                );
                let calls: Vec<_> = caller.instructions.iter().filter(|row|
                    matches!(row.operation, Operation::DirectCall { callee, .. } if callee == member.id())).collect();
                assert_eq!(calls.len(), authored.len());
                for (span, argument_span) in authored {
                    let [call] = calls
                        .iter()
                        .copied()
                        .filter(|row| row.origin == Origin::Source(span))
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one exact dispatched original call");
                    };
                    assert!(seen_calls.insert(call.id));
                    let Operation::DirectCall {
                        receiver: Some(actual_receiver @ EntityId::Loan(receiver_id)),
                        arguments,
                        ..
                    } = &call.operation
                    else {
                        panic!("actual Inout receiver operand");
                    };
                    assert_eq!(caller.entity(*actual_receiver).unwrap().ty, receiver_ty);
                    let [value @ EntityId::Value(_)] = arguments.as_slice() else {
                        panic!("owned argument");
                    };
                    assert_eq!(
                        caller.entity(*value).unwrap().ty,
                        EntityType::Value(element_ty)
                    );
                    let [value_source] = caller
                        .instructions
                        .iter()
                        .filter(|row| {
                            row.origin == Origin::Source(argument_span)
                                && matches!(
                                    row.operation,
                                    Operation::StringLiteral { .. }
                                        | Operation::StringConcat { .. }
                                        | Operation::Constant(_)
                                )
                        })
                        .flat_map(|row| row.results.iter().copied())
                        .filter(|entity| {
                            caller.entity(*entity).unwrap().ty == EntityType::Value(element_ty)
                        })
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one authored argument producer");
                    };
                    assert!(actual_root(caller, *value, value_source));
                    let begin = result(caller, *actual_receiver).unwrap();
                    let Operation::BorrowBegin {
                        place,
                        kind: LoanKind::Exclusive,
                    } = begin.operation
                    else {
                        panic!("call creates actual exclusive receiver");
                    };
                    let place_row = result(caller, EntityId::Place(place)).unwrap();
                    let Operation::RootPlace {
                        owner: actual_owner,
                    } = place_row.operation
                    else {
                        panic!("receiver borrows actual caller owner");
                    };
                    assert!(actual_root(caller, EntityId::Value(actual_owner), *owner));
                    let [end] = caller
                        .instructions
                        .iter()
                        .filter(|row| row.operation == Operation::BorrowEnd { loan: *receiver_id })
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("receiver loan ends after call");
                    };
                    assert_eq!(begin.block, call.block);
                    assert_eq!(end.block, call.block);
                    let call_block = caller.block(call.block).unwrap();
                    let pos = |id| {
                        call_block
                            .instructions
                            .iter()
                            .position(|r| *r == id)
                            .unwrap()
                    };
                    assert!(pos(begin.id) < pos(call.id) && pos(call.id) < pos(end.id));
                }
            }
            assert_eq!(seen_calls.len(), if strings { 5 } else { 1 });
        }
    }
}

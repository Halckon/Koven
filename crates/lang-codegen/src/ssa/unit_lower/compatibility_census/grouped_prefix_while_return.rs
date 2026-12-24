//! Diagnostic only: ordinary default Unit of an existing forced-native fixture.
//! A diagnostic success is not a migration, nor does an absent route imply Compatibility.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::model::{EntityId, EntityType, LoanKind, Operation, Origin, SsaTypeKind};
use lang_frontend::{
    parser::Expression,
    type_checking::{BuiltinType, ParameterMode, UnitCallTarget, UnitExpressionId},
};

fn original_source(test: &str) -> &'static str {
    let native = include_str!("../../../native_return_control_tests.rs");
    native
        .split_once(test)
        .expect("original native oracle")
        .1
        .split_once(concat!("let source = r#", "\""))
        .expect("original authored fixture")
        .1
        .split_once("\"#;")
        .expect("end original fixture")
        .0
}

#[test]
fn original_grouped_prefix_while_return_reports_actual_ordinary_route() {
    for (test, grouped) in [
        (
            "fn grouped_call_argument_while_return_uses_the_same_prefix_owner()",
            true,
        ),
        (
            "fn call_argument_while_return_keeps_prefix_loan_on_each_reachable_edge()",
            false,
        ),
    ] {
        let source = original_source(test);
        for rooted in [true, false] {
            let unit = if rooted {
                UnitSource::analyze_rooted("prefix-while.ko", source)
            } else {
                UnitSource::analyze("prefix-while.ko", source)
            }
            .expect("original legal Unit fixture");
            unit.assert_frontend_clean();
            let work = unit.declaration("work", SymbolKind::Function);
            let consume = unit.declaration("consume", SymbolKind::Function);
            let span = unit.declaration_span(work);
            let origin = Origin::Source(span);
            let names = unit.names().names().index().declarations();
            let source_unit = names
                .get(work.index())
                .expect("original work identity")
                .source_unit();
            let typed = unit.types();
            let owned = unit.ownership();
            let ast = unit.parsed().ast();
            let [(call, node)] = ast
                .expressions()
                .iter()
                .filter_map(|(id, node)| {
                    let id = UnitExpressionId::new(source_unit, id);
                    let s = node.span();
                    (s.source_id() == span.source_id()
                        && s.start() >= span.start()
                        && s.end() <= span.end()
                        && typed.call(id).is_some_and(|desc| {
                            desc.target() == UnitCallTarget::Declaration(consume)
                        }))
                    .then_some((id, node))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one original consume call inside work")
            };
            let Expression::Call { arguments, .. } = node.payload() else {
                panic!("source direct call")
            };
            let [first, second] = arguments.as_slice() else {
                panic!("original two positional arguments")
            };
            let prefix = UnitExpressionId::new(source_unit, first.value);
            let continuation = UnitExpressionId::new(source_unit, second.value);
            let descriptor = typed.call(call).unwrap();
            let [first_mapping, second_mapping] = descriptor.arguments() else {
                panic!("two declared formal mappings")
            };
            assert_eq!(
                (
                    first_mapping.argument_index(),
                    first_mapping.parameter_index(),
                    first_mapping.mode()
                ),
                (0, 0, ParameterMode::Borrow)
            );
            assert_eq!(
                (
                    second_mapping.argument_index(),
                    second_mapping.parameter_index(),
                    second_mapping.mode()
                ),
                (1, 1, ParameterMode::Borrow)
            );
            let string = typed.types().builtin(BuiltinType::String).unwrap();
            let boolean = typed.types().builtin(BuiltinType::Boolean).unwrap();
            assert_eq!(typed.expression_type(prefix), Some(string));
            assert_eq!(first_mapping.parameter_type(), string);
            assert_eq!(second_mapping.parameter_type(), boolean);
            let prefix_node = ast.expressions().get(first.value).unwrap();
            assert_eq!(
                matches!(prefix_node.payload(), Expression::Group { .. }),
                grouped
            );
            assert!(matches!(
                ast.expressions().get(second.value).unwrap().payload(),
                Expression::If { .. }
            ));
            assert_eq!(typed.expression_falls_through(prefix), Some(true));
            let loans = owned
                .loans()
                .iter()
                .filter(|loan| loan.call() == call)
                .collect::<Vec<_>>();
            let ends = owned
                .direct_call_loan_ends()
                .iter()
                .filter(|row| row.loan().call() == call)
                .collect::<Vec<_>>();
            let drops = owned
                .drops()
                .iter()
                .filter(|row| {
                    let s = row.value_origin();
                    s.source_id() == span.source_id()
                        && s.start() >= span.start()
                        && s.end() <= span.end()
                })
                .collect::<Vec<_>>();
            println!(
                "grouped-prefix-while grouped={grouped} rooted={rooted} call={call:?} prefix={prefix:?} continuation={continuation:?} dispatch={:?} loans={loans:?} ends={ends:?} drops={drops:?}",
                owned.call_may_dispatch(call)
            );
            let (lowered, routes) =
                observe(|| unit.lower_entry(unit.declaration("main", SymbolKind::Function)));
            let (program, entry) = match lowered {
                Ok(value) => value,
                Err(error) => {
                    println!(
                        "grouped-prefix-while grouped={grouped} rooted={rooted} SSA-rejected={error:?}; route=unavailable, completed-partial={routes:?}"
                    );
                    continue;
                }
            };
            crate::ssa::verify::verify_program(&program)
                .expect("successful default Unit must verify");
            let module = program.module(entry.module()).unwrap();
            let [function] = module
                .functions
                .iter()
                .filter(|f| f.origin == origin)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one emitted authored work identity")
            };
            let consume_origin = Origin::Source(unit.declaration_span(consume));
            let [consumer] = module
                .functions
                .iter()
                .filter(|f| f.origin == consume_origin)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one emitted authored consume")
            };
            let [dispatch] = function.instructions.iter().filter(|inst| matches!(inst.operation, Operation::DirectCall { callee, .. } if callee == consumer.id())).collect::<Vec<_>>()[..] else { panic!("only continuing branch may have the actual consumer dispatch") };
            let Operation::DirectCall {
                arguments,
                receiver: None,
                ..
            } = &dispatch.operation
            else {
                panic!("ordinary direct consumer")
            };
            let [first, _] = arguments.as_slice() else {
                panic!("actual two ABI arguments")
            };
            let EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            } = function.entity(*first).unwrap().ty
            else {
                panic!("actual String prefix is lent, not transferred")
            };
            assert!(matches!(first, EntityId::Loan(_)));
            assert_eq!(
                module.types.get(target.index()),
                Some(&SsaTypeKind::StringOwner)
            );
            let key = (function.name.clone(), span.start(), span.end());
            let completed = routes
                .iter()
                .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            assert!(
                completed.len() <= 1,
                "one actual route per authored function"
            );
            let route = completed.first().copied().unwrap_or("unclassified");
            println!(
                "grouped-prefix-while grouped={grouped} rooted={rooted} verified-route={route} function={key:?} actual dispatch={dispatch:?}"
            );
            for block in &function.blocks {
                println!(
                    "block={:?} parameters={:?} origin={:?} term={:?}",
                    block.id, block.parameters, block.origin, block.terminator
                );
            }
            for inst in &function.instructions {
                println!("instruction={inst:?}");
            }
        }
    }
}

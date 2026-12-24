//! Actual ordinary default Unit route of the existing native prefix/while fixtures.
//! Keep the original forced-native counterpart independently.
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
    let mut failed = Vec::new();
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
            let lower =
                || observe(|| unit.lower_entry(unit.declaration("main", SymbolKind::Function)));
            // Inspect the same ordinary lowering invocation, not an injected SSA
            // model or a second verifier run. An absent snapshot means failure
            // before the final verifier, not an inferred verification error.
            #[cfg(feature = "loan-observation-test-support")]
            let ((lowered, routes), snapshots) =
                crate::ssa::unit_lower::orchestrate::observe_final_verifier(lower);
            #[cfg(not(feature = "loan-observation-test-support"))]
            let (lowered, routes) = lower();
            #[cfg(feature = "loan-observation-test-support")]
            println!(
                "grouped-prefix-final-verifier grouped={grouped} rooted={rooted} calls={}",
                snapshots.len()
            );
            let (program, entry) = match lowered {
                Ok(value) => value,
                Err(error) => {
                    println!(
                        "grouped-prefix-while grouped={grouped} rooted={rooted} SSA-rejected={error:?}; route=unavailable, completed-partial={routes:?}"
                    );
                    #[cfg(feature = "loan-observation-test-support")]
                    for (ordinal, snapshot) in snapshots.iter().enumerate() {
                        println!(
                            "grouped-prefix-final-verifier grouped={grouped} rooted={rooted} ordinal={ordinal}\n{snapshot}"
                        );
                    }
                    failed.push((grouped, rooted, error));
                    // Diagnose all four exact inputs before failing this strict
                    // test; never count a missing Program as a migrated route.
                    continue;
                }
            };
            #[cfg(feature = "loan-observation-test-support")]
            assert_eq!(snapshots.len(), 1, "one actual final verifier invocation");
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
            assert_eq!(route, "refine", "actual original work route");
            crate::llvm::render_verified_program(&program).expect("actual ordinary Unit LLVM");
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
    assert!(
        failed.is_empty(),
        "original sources must lower through ordinary Unit: {failed:?}"
    );
}

/// Preserve the exact two frontend negative controls from
/// unit_direct_call_loan_ends/result_temporary_borrow/concat_prefix_receipt.rs.
/// The prefix loan/drop facts do not imply an authenticated input to the new
/// family anchor: every candidate requires its exact normal and abrupt ends.
#[test]
fn named_and_effectful_prefixes_lack_the_ordinary_unwind_anchor() {
    use lang_frontend::ownership_checking::{
        LoanKind as SourceLoanKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget,
    };

    for (prefix, named) in [
        (r#""outer" + " loan""#, true),
        (r#"make() + " loan""#, false),
    ] {
        let continuation = "if (outer) { while (flag) { return }; return } else { true }";
        let call = if named {
            format!("consume(text = {prefix}, flag = {continuation})")
        } else {
            format!("consume({prefix}, {continuation})")
        };
        let source = format!(
            "fun make(): String = \"outer\"\nfun consume(text: String, flag: Boolean): Unit {{ println(text) }}\nfun work(outer: Boolean, flag: Boolean): Unit {{ {call} }}"
        );
        for rooted in [true, false] {
            let unit = if rooted {
                UnitSource::analyze_rooted("prefix-while-negative.ko", &source)
            } else {
                UnitSource::analyze("prefix-while-negative.ko", &source)
            }
            .expect("both original negatives are legal frontend inputs");
            unit.assert_frontend_clean();
            let work = unit.declaration("work", SymbolKind::Function);
            let consume = unit.declaration("consume", SymbolKind::Function);
            let span = unit.declaration_span(work);
            let owned = unit.ownership();
            let typed = unit.types();
            let text = |s: lang_frontend::source::Span| {
                assert_eq!(s.source_id(), span.source_id());
                &source[s.start()..s.end()]
            };
            let matching = owned
                .loans()
                .iter()
                .filter(|loan| {
                    loan.end_span().source_id() == span.source_id()
                        && loan.begin_span().source_id() == span.source_id()
                        && text(loan.end_span()) == call
                        && text(loan.begin_span()) == prefix
                })
                .collect::<Vec<_>>();
            let [loan] = matching.as_slice() else {
                panic!("exact original prefix loan: {matching:?}");
            };
            let descriptor = typed
                .call(loan.call())
                .expect("exact authored call descriptor");
            assert_eq!(descriptor.target(), UnitCallTarget::Declaration(consume));
            let call_node = unit
                .parsed()
                .ast()
                .expressions()
                .get(loan.call().expression())
                .unwrap();
            let Expression::Call { arguments, .. } = call_node.payload() else {
                panic!("original direct call");
            };
            let [a, b] = arguments.as_slice() else {
                panic!("two authored operands");
            };
            assert_eq!(a.named_prefix.is_some(), named);
            assert_eq!(b.named_prefix.is_some(), named);
            assert_eq!(
                loan.argument(),
                UnitExpressionId::new(loan.call().source_unit(), a.value)
            );
            assert_eq!(loan.kind(), SourceLoanKind::Shared);
            assert_eq!(loan.target(), &UnitLoanTarget::Temporary(loan.argument()));
            let [a, b] = descriptor.arguments() else {
                panic!("two typed formal mappings");
            };
            assert_eq!(
                (a.argument_index(), a.parameter_index(), a.mode()),
                (0, 0, ParameterMode::Borrow)
            );
            assert_eq!(
                (b.argument_index(), b.parameter_index(), b.mode()),
                (1, 1, ParameterMode::Borrow)
            );
            let drops = owned
                .drops()
                .iter()
                .filter(|drop| drop.target() == UnitDropTarget::Temporary(loan.argument()))
                .collect::<Vec<_>>();
            assert_eq!(drops.len(), 3, "two abrupt and one normal cleanup");
            let mut normal = 0;
            let mut transfers = std::collections::BTreeSet::new();
            for drop in drops {
                assert_eq!(drop.value_origin(), loan.begin_span());
                assert!(!drop.is_conditional_temporary());
                match drop.point() {
                    UnitDropPoint::CallReturn(id) if id == loan.call() => normal += 1,
                    UnitDropPoint::ControlTransfer(transfer) => {
                        assert!(transfers.insert(transfer));
                        let node = unit
                            .parsed()
                            .ast()
                            .expressions()
                            .get(transfer.expression())
                            .unwrap();
                        assert!(matches!(
                            node.payload(),
                            Expression::Return { value: None, .. }
                        ));
                        assert_eq!(text(node.span()), "return");
                    }
                    other => panic!("unexpected source cleanup {other:?}"),
                }
            }
            assert_eq!((normal, transfers.len()), (1, 2));

            // This is a decisive negative for completed_direct_prefix_unwind:
            // it requires an exact normal prefix end and at least one exact
            // transfer end from these actual qualified *same-loan* rows.
            // Neither exists, despite the valid typed loan and three drops.
            // Do not derive a route from a subsequent error.
            assert!(
                !owned
                    .direct_call_loan_ends()
                    .iter()
                    .any(|end| end.loan().call() == loan.call()
                        && end.loan().argument() == loan.argument())
            );
            println!(
                "direct-prefix-negative named={named} rooted={rooted} anchor=missing-exact-prefix-end call={:?} loan={loan:?}",
                loan.call()
            );

            let (lowered, routes) = observe(|| unit.lower_entry(work));
            match lowered {
                Ok((program, entry)) => {
                    crate::ssa::verify::verify_program(&program)
                        .expect("successful default Unit must verify");
                    let function = program
                        .module(entry.module())
                        .unwrap()
                        .function(entry)
                        .unwrap();
                    assert_eq!(function.origin, Origin::Source(span));
                    let key = (function.name.clone(), span.start(), span.end());
                    let completed: Vec<_> = routes
                        .iter()
                        .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                        .collect();
                    assert!(completed.len() <= 1, "one actual route");
                    println!(
                        "direct-prefix-negative named={named} rooted={rooted} actual-route={completed:?}; anchor proof absent independently"
                    );
                }
                Err(error) => {
                    println!(
                        "direct-prefix-negative named={named} rooted={rooted} phase=SSA-lowering error={error:?}; actual-route=unavailable partial={routes:?}; anchor proof absent independently"
                    );
                }
            }
        }
    }
}

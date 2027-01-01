//! Actual ordinary default Unit route of the existing native prefix/while fixtures.
//! Keep the original native counterpart independently, using the default route.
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

/// The actual R14 Project observer retained one ordinary Compatibility callee.
/// The exact original source now requires all three actual Refine roles and
/// the untouched incoming Shared String/Boolean ABI; the historical first
/// rejection remains separately recorded from the previous fixed tree.
#[test]
#[ignore = "D10-R14 original Project consumer strict actual Refine and physical evidence"]
fn original_grouped_prefix_consumer_reports_actual_first_gate() {
    use super::r05_named_neighbors::full_residual::{physical, source_facts};
    use crate::ssa::{refine::route_gate_trace, verify::verify_program};
    use lang_frontend::ownership_checking::OwnershipBindingKind;

    // Exact native source and existing Project observer: raw337B
    // b29bf7509675cedd2df769a80d94d9a2fcaabdd30657cbc63925f9c79fe98142;
    // package349B 7fa57a4045af73777cac35f9c3c6e1bf42c1191eab5920fcfe320c4e38828503.
    let raw = original_source("fn grouped_call_argument_while_return_uses_the_same_prefix_owner()");
    assert_eq!(raw.len(), 337);
    let source = format!("package app\n{raw}");
    assert_eq!(source.len(), 349);
    assert_eq!(
        &source[13..77],
        "fun consume(text: String, flag: Boolean): Unit { println(text) }"
    );
    for (layout, analyze) in [UnitSource::analyze_rooted, UnitSource::analyze]
        .into_iter()
        .enumerate()
    {
        let unit = analyze("app/main.ko", &source).expect("original legal Unit");
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(source.as_str())
        );
        let actors = [("consume", 13, 77), ("work", 78, 241), ("main", 242, 348)].map(
            |(name, start, end)| {
                let decl = unit.declaration(name, SymbolKind::Function);
                let span = unit.declaration_span(decl);
                assert_eq!(span.source_id(), unit.parsed().source_id());
                assert_eq!((span.start(), span.end()), (start, end));
                (name, decl, span)
            },
        );
        let (_, consume, consume_span) = actors[0];
        let (_, main, _) = actors[2];
        let typed = unit.types();
        let signature = typed
            .signatures()
            .declaration(consume)
            .unwrap()
            .callable()
            .unwrap();
        let [text, flag] = signature.parameters() else {
            panic!("exact original two formal signature")
        };
        let string = typed.types().builtin(BuiltinType::String).unwrap();
        let boolean = typed.types().builtin(BuiltinType::Boolean).unwrap();
        let unit_ty = typed.types().builtin(BuiltinType::Unit).unwrap();
        assert_eq!((text.mode(), text.ty()), (ParameterMode::Borrow, string));
        assert_eq!((flag.mode(), flag.ty()), (ParameterMode::Borrow, boolean));
        assert_eq!(signature.return_type(), unit_ty);
        let text_symbol = text.symbol().expect("actual text formal");
        assert_eq!(
            unit.ownership().binding_kind(text_symbol),
            Some(OwnershipBindingKind::Shared)
        );
        assert_ne!(text_symbol, flag.symbol().unwrap());
        source_facts(&unit, consume, consume_span);
        let expected = actors.map(|(name, _, span)| (name, span.start(), span.end()));
        route_gate_trace::observe_refine(&expected, || {
            let (lowered, routes) = observe(|| unit.lower_entry(main));
            let (program, entry) = lowered.expect("original actual ordinary SSA");
            verify_program(&program).expect("actual valid SSA");
            crate::llvm::render_verified_program(&program).expect("actual valid LLVM");
            let functions = || program.modules.iter().flat_map(|module| &module.functions);
            let actual = actors.map(|(name, decl, span)| {
                let [function] = functions()
                    .filter(|function| function.origin == Origin::Source(span))
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one exact emitted actor {name}/{span:?}")
                };
                if decl == main {
                    assert_eq!(function.id, entry);
                }
                let key = (function.name.clone(), span.start(), span.end());
                assert_eq!(
                    functions()
                        .filter(|row| (
                            row.name.as_str(),
                            row.origin.span().start(),
                            row.origin.span().end()
                        ) == (key.0.as_str(), key.1, key.2))
                        .count(),
                    1
                );
                let [route] = routes
                    .iter()
                    .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one completed actual route for {name}: {routes:?}")
                };
                assert_eq!(route, "refine", "actual original ordinary route for {name}");
                println!(
                    "D10-R14 grouped-consumer rooted={} {name} {span:?} actual-route={route}",
                    layout == 0
                );
                if decl == consume {
                    physical(&unit, function);
                    let module = program.module(function.id.module()).unwrap();
                    let print = unit
                        .sources()
                        .span(consume_span.source_id(), 62, 75)
                        .unwrap();
                    assert_eq!(unit.sources().slice(print), Ok("println(text)"));
                    assert!(r14_exact_print(module, function, print));
                    let mut wrong_origin = function.clone();
                    wrong_origin.instructions[0].origin = Origin::Source(consume_span);
                    assert!(!r14_exact_print(module, &wrong_origin, print));
                }
                (name, span, route)
            });
            route_gate_trace::verify(|name, start, end| {
                let [(_, span, route)] = actual
                    .iter()
                    .filter(|(actor, span, _)| {
                        (*actor, span.start(), span.end()) == (name, start, end)
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one exact observed actor {name}:{start}..{end}")
                };
                (*span, *route)
            });
        });
        // Adjacent legal programs remain outside this tightly bounded family.
        // They are checked as actual ordinary complete routes, not hard errors.
        for neighbor in [
            "package app\nfun consume(text: String, flag: Boolean): Unit { println(text); println(text); println(text) }",
            "package app\nfun consume(text: String, flag: Boolean, extra: Boolean): Unit { println(text) }",
        ] {
            let unit = analyze("app/main.ko", neighbor).expect("legal nearby source");
            unit.assert_frontend_clean();
            let decl = unit.declaration("consume", SymbolKind::Function);
            let span = unit.declaration_span(decl);
            let (lowered, routes) = observe(|| unit.lower_entry(decl));
            let (program, entry) = lowered.expect("legal nearby ordinary body");
            verify_program(&program).unwrap();
            crate::llvm::render_verified_program(&program).unwrap();
            let function = program
                .module(entry.module())
                .unwrap()
                .function(entry)
                .unwrap();
            assert_eq!(function.origin, Origin::Source(span));
            let key = (function.name.clone(), span.start(), span.end());
            assert_eq!(
                routes
                    .iter()
                    .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                    .collect::<Vec<_>>(),
                ["compatibility"],
                "unrelated legal neighbor must not acquire the exact R14 family"
            );
        }
    }
}

/// The original real consumer has precisely two distinct incoming Shared
/// loans in formal ABI order; `println` reuses the caller-owned loan. It
/// neither begins/ends a local loan, drops an owner nor observes Boolean.
fn r14_exact_print(
    module: &crate::ssa::model::Module,
    function: &crate::ssa::model::Function,
    print_span: lang_frontend::source::Span,
) -> bool {
    use crate::ssa::model::TerminatorKind;
    let ([block], [print]) = (function.blocks.as_slice(), function.instructions.as_slice()) else {
        return false;
    };
    let [EntityId::Loan(text), EntityId::Loan(flag)] = block.parameters.as_slice() else {
        return false;
    };
    text != flag
        && matches!(function.entity(EntityId::Loan(*text)).map(|row| row.ty), Some(EntityType::Loan{kind: LoanKind::Shared, target}) if module.type_kind(target)==Some(&SsaTypeKind::StringOwner))
        && matches!(function.entity(EntityId::Loan(*flag)).map(|row| row.ty), Some(EntityType::Loan{kind: LoanKind::Shared, target}) if module.type_kind(target)==Some(&SsaTypeKind::Boolean))
        && print.operation == (Operation::PrintString { value: *text })
        && print.block == block.id
        && block.instructions.as_slice() == [print.id]
        && print.origin == Origin::Source(print_span)
        && print.results.is_empty()
        && function.return_types.is_empty()
        && function.receiver.is_none()
        && function.borrow_return.is_none()
        && function.carrier_return.is_none()
        && matches!(block.terminator.as_ref().map(|term| &term.kind), Some(TerminatorKind::Return{values}) if values.is_empty())
}

/// The previously observed two-output adjacent consumer now has its own
/// strict oracle; the single-output original and wider controls stay separate.
#[test]
#[ignore = "D10-R14 two-output consumer: explicit actual ordinary route and physical verification"]
fn r14_two_incoming_shared_outputs_strict() {
    use crate::ssa::{refine::route_gate_trace, verify::verify_program};
    use lang_frontend::{
        name_resolution::UnitReferenceTarget,
        ownership_checking::{
            LoanKind as SourceLoanKind, OwnershipBindingKind, UnitCallArgumentOwnershipKind,
            UnitLoanTarget,
        },
        parser::{FunctionBody, FunctionForm, Item, Statement},
        type_checking::{CallableResultSource, ExpressionCategory},
    };

    // Exact former R14 two-output C neighbor, not a new native or ABI shape.
    let source = "package app\nfun consume(text: String, flag: Boolean): Unit { println(text); println(text) }";
    for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
        let unit = analyze("app/main.ko", source).expect("legal original two-output neighbor");
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(source)
        );
        let decl = unit.declaration("consume", SymbolKind::Function);
        let span = unit.declaration_span(decl);
        let names = unit.names().names();
        let record = &names.index().declarations()[decl.index()];
        assert_eq!(record.id(), decl);
        let source_unit = record.source_unit();
        assert_eq!(span.source_id(), unit.parsed().source_id());
        let typed = unit.types();
        let owned = unit.ownership();
        let string = typed.types().builtin(BuiltinType::String).unwrap();
        let boolean = typed.types().builtin(BuiltinType::Boolean).unwrap();
        let unit_ty = typed.types().builtin(BuiltinType::Unit).unwrap();
        let signature = typed
            .signatures()
            .declaration(decl)
            .unwrap()
            .callable()
            .unwrap();
        let [text, flag] = signature.parameters() else {
            panic!("two actual incoming formal loans");
        };
        assert_eq!((text.mode(), text.ty()), (ParameterMode::Borrow, string));
        assert_eq!((flag.mode(), flag.ty()), (ParameterMode::Borrow, boolean));
        assert_eq!(signature.return_type(), unit_ty);
        assert_eq!(signature.result_source(), CallableResultSource::Owned);
        assert!(signature.receiver().is_none());
        let text = text.symbol().unwrap();
        let flag = flag.symbol().unwrap();
        assert_ne!(text, flag);
        for symbol in [text, flag] {
            assert_eq!(symbol.source_unit(), source_unit);
            assert_eq!(
                owned.binding_kind(symbol),
                Some(OwnershipBindingKind::Shared)
            );
        }
        let ast = unit.parsed().ast();
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(body),
                    ..
                },
            ..
        } = ast.items().get(record.root()).unwrap().payload()
        else {
            panic!("real ordinary consumer block");
        };
        let Statement::Block { elements } = ast.statements().get(*body).unwrap().payload() else {
            panic!("exact source block");
        };
        let [first, second] = elements.as_slice() else {
            panic!("exact two source-ordered outputs");
        };
        let mut calls = Vec::new();
        let mut arguments = Vec::new();
        let mut print_spans = Vec::new();
        for statement in [first, second] {
            let Statement::Expression { expression } =
                ast.statements().get(*statement).unwrap().payload()
            else {
                panic!("direct expression statement");
            };
            let node = ast.expressions().get(*expression).unwrap();
            let Expression::Call {
                callee,
                arguments: operands,
                type_arguments,
                ..
            } = node.payload()
            else {
                panic!("one actual external print call");
            };
            let [operand] = operands.as_slice() else {
                panic!("one actual Shared text operand");
            };
            assert!(type_arguments.is_empty());
            assert!(operand.mode_marker.is_none() && operand.named_prefix.is_none());
            let arg_node = ast.expressions().get(operand.value).unwrap();
            let [reference] = names.references_at(source_unit, arg_node.span()) else {
                panic!("one actual argument root reference");
            };
            assert_eq!(reference.target(), &UnitReferenceTarget::Symbol(text));
            assert!(matches!(arg_node.payload(), Expression::Name));
            assert_eq!(unit.sources().slice(node.span()), Ok("println(text)"));
            let call = UnitExpressionId::new(source_unit, *expression);
            let arg = UnitExpressionId::new(source_unit, operand.value);
            calls.push(call);
            arguments.push(arg);
            print_spans.push(node.span());
            let d = typed.call(call).unwrap();
            let UnitCallTarget::External(target) = d.target() else {
                panic!("actual external target");
            };
            let [callee_reference] =
                names.references_at(source_unit, ast.expressions().get(*callee).unwrap().span())
            else {
                panic!("one actual callee reference");
            };
            assert!(match callee_reference.target() {
                UnitReferenceTarget::External(id) => *id == target,
                UnitReferenceTarget::ExternalOverloadSet(ids) =>
                    ids.iter().filter(|&&id| id == target).count() == 1,
                _ => false,
            });
            assert_eq!(d.expression(), call);
            assert!(d.prints_line() && !d.aborts() && d.receiver().is_none());
            assert_eq!(d.return_type(), unit_ty);
            assert_eq!(typed.expression_type(arg), Some(string));
            assert_eq!(
                typed.expression_category(arg),
                Some(ExpressionCategory::Place)
            );
            let [mapping] = d.arguments() else {
                panic!("one formal mapping");
            };
            assert_eq!(
                (
                    mapping.argument_index(),
                    mapping.parameter_index(),
                    mapping.mode()
                ),
                (0, 0, ParameterMode::Borrow)
            );
            assert_eq!(mapping.parameter_type(), string);
            assert_eq!(mapping.category(), ExpressionCategory::Place);
            assert!(!mapping.crosses_thread());
            assert!(owned.call_site_was_entered(call) && owned.call_argument_completed(arg));
            assert_eq!(owned.call_may_dispatch(call), Some(true));
            let [contract] = owned.call_argument_contracts_for(call).collect::<Vec<_>>()[..] else {
                panic!("one actual argument ownership contract");
            };
            assert_eq!(contract.argument(), arg);
            assert_eq!(contract.parameter_index(), 0);
            assert_eq!(contract.parameter_type(), string);
            assert_eq!(contract.kind(), UnitCallArgumentOwnershipKind::SharedLoan);
            assert_eq!(contract.category(), ExpressionCategory::Place);
            assert!(!contract.crosses_thread());
            assert_eq!(contract.call_span(), node.span());
            assert_eq!(contract.argument_span(), arg_node.span());
            assert_eq!(contract.loan_begin_span(), arg_node.span());
            let [loan] = owned
                .loans()
                .iter()
                .filter(|row| row.call() == call)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual Shared use per call");
            };
            assert_eq!(loan.argument(), arg);
            assert_eq!(loan.kind(), SourceLoanKind::Shared);
            assert!(
                matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root()==text)
            );
            assert_eq!(loan.begin_span(), arg_node.span());
            assert_eq!(loan.end_span(), node.span());
        }
        assert_ne!(calls[0], calls[1]);
        assert_ne!(arguments[0], arguments[1]);
        assert!(print_spans[0].end() < print_spans[1].start());
        assert_eq!(owned.loans().len(), 2);
        // This standalone source has no owner or local loan retirement at
        // all; both actual use facts refer to incoming caller custody.
        assert!(owned.drops().is_empty());
        assert!(owned.conditional_receiver_drops().is_empty());
        assert!(owned.direct_call_loan_ends().is_empty());
        assert!(owned.borrow_results().ends().is_empty());
        assert!(owned.value_deliveries().is_empty());

        let [a, b] = print_spans.as_slice() else {
            unreachable!()
        };
        let print_spans = [*a, *b];
        let expected = [("consume", span.start(), span.end())];
        route_gate_trace::observe_refine(&expected, || {
            let (lowered, routes) = observe(|| unit.lower_entry(decl));
            let (program, entry) = lowered.expect("actual ordinary two-output lowering");
            verify_program(&program).expect("actual ordinary SSA");
            crate::llvm::render_verified_program(&program).expect("actual ordinary LLVM");
            let module = program.module(entry.module()).unwrap();
            let function = module.function(entry).unwrap();
            assert_eq!(function.id(), entry);
            assert_eq!(function.origin, Origin::Source(span));
            let key = (function.name.clone(), span.start(), span.end());
            assert_eq!(
                routes
                    .iter()
                    .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                    .collect::<Vec<_>>(),
                ["refine"]
            );
            assert!(r14_exact_two_prints(module, function, print_spans));
            // The emitted same-typed prints may not interchange their
            // source origins, duplicate a use, or read the other formal.
            let mut reversed = function.clone();
            reversed.instructions[0].origin = Origin::Source(print_spans[1]);
            reversed.instructions[1].origin = Origin::Source(print_spans[0]);
            assert!(!r14_exact_two_prints(module, &reversed, print_spans));
            let mut duplicate = function.clone();
            duplicate.instructions[1].origin = Origin::Source(print_spans[0]);
            assert!(!r14_exact_two_prints(module, &duplicate, print_spans));
            let mut foreign = function.clone();
            let EntityId::Loan(flag) = foreign.blocks[0].parameters[1] else {
                unreachable!()
            };
            foreign.instructions[1].operation = Operation::PrintString { value: flag };
            assert!(!r14_exact_two_prints(module, &foreign, print_spans));
            route_gate_trace::verify(|name, start, end| {
                assert_eq!((name, start, end), expected[0]);
                (span, "refine")
            });
        });
    }
}

fn r14_exact_two_prints(
    module: &crate::ssa::model::Module,
    function: &crate::ssa::model::Function,
    spans: [lang_frontend::source::Span; 2],
) -> bool {
    use crate::ssa::model::TerminatorKind;
    let ([block], [first, second]) = (function.blocks.as_slice(), function.instructions.as_slice())
    else {
        return false;
    };
    let [EntityId::Loan(text), EntityId::Loan(flag)] = block.parameters.as_slice() else {
        return false;
    };
    text != flag
        && matches!(function.entity(EntityId::Loan(*text)).map(|row| row.ty), Some(EntityType::Loan{kind: LoanKind::Shared, target}) if module.type_kind(target)==Some(&SsaTypeKind::StringOwner))
        && matches!(function.entity(EntityId::Loan(*flag)).map(|row| row.ty), Some(EntityType::Loan{kind: LoanKind::Shared, target}) if module.type_kind(target)==Some(&SsaTypeKind::Boolean))
        && first.id != second.id
        && function.entry_block() == Some(block.id)
        && block.instructions.as_slice() == [first.id, second.id]
        && [first, second].into_iter().zip(spans).all(|(print, span)| {
            print.operation == (Operation::PrintString { value: *text })
                && print.block == block.id
                && print.origin == Origin::Source(span)
                && print.results.is_empty()
        })
        && function.return_types.is_empty()
        && function.receiver.is_none()
        && function.borrow_return.is_none()
        && function.carrier_return.is_none()
        && matches!(block.terminator.as_ref().map(|term| &term.kind), Some(TerminatorKind::Return{values}) if values.is_empty())
}

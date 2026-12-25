//! Actual ordinary route classification for the original shadowed-local debug witness.
//! The sibling routing test keeps an owned-live-prefix Compatibility negative.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::{model::Origin, verify::verify_program};
mod scalar_producers;

fn original_shadowed_loop() -> String {
    let tests = include_str!("../../refine_subset_tests/routing.rs");
    let original = tests
        .split_once("fn ordinary_shadowed_var_reassignment_updates_outer_debug_local()")
        .expect("original shadowed DebugLocal fixture")
        .1
        .split_once("let source = r#\"")
        .expect("original raw source")
        .1
        .split_once("\"#;")
        .expect("original raw fixture end")
        .0;
    // The existing routing helper supplies this package and lowers f, not main.
    format!("package p\n{original}")
}

#[test]
fn original_shadowed_var_loop_reports_actual_default_route_and_debug_updates() {
    let text = original_shadowed_loop();
    let outer_name = text.find("var current").unwrap() + "var ".len();
    let inner_name = text.find("val current").unwrap() + "val ".len();
    let assignment = text.find("current = a + 2").unwrap();
    let mut failures = Vec::new();
    let mut verified = 0;
    for rooted in [true, false] {
        let unit = if rooted {
            UnitSource::analyze_rooted("p/main.ko", &text)
        } else {
            UnitSource::analyze("p/main.ko", &text)
        }
        .expect("the original shadowed source remains legal");
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(text.as_str())
        );
        let declaration = unit.declaration("f", SymbolKind::Function);
        let span = unit.declaration_span(declaration);
        let (lowered, completed) = observe(|| unit.lower_entry(declaration));
        let (program, entry) = match lowered {
            Ok(value) => value,
            Err(error) => {
                println!(
                    "shadowed-loop\trooted={rooted}\tlowering-rejected={error:?}\tcompleted-partial={completed:?}"
                );
                failures.push((rooted, "lowering-rejected"));
                continue;
            }
        };
        if let Err(error) = verify_program(&program) {
            println!("shadowed-loop\trooted={rooted}\tssa-invalid={error:?}");
            failures.push((rooted, "ssa-invalid"));
            continue;
        }
        if let Err(error) = crate::llvm::render_verified_program(&program) {
            println!("shadowed-loop\trooted={rooted}\tllvm-invalid={error:?}");
            failures.push((rooted, "llvm-invalid"));
            continue;
        }
        let function = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        assert_eq!(function.origin, Origin::Source(span));
        let currents = function
            .debug_locals
            .iter()
            .filter(|local| local.name == "current")
            .collect::<Vec<_>>();
        assert_eq!(currents.len(), 2, "original two lexical locals");
        let local_at = |start| {
            let [local] = currents
                .iter()
                .copied()
                .filter(|local| {
                    let origin = local.origin.span();
                    origin.source_id() == span.source_id() && origin.start() == start
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one lexical debug declaration at {start}");
            };
            assert_eq!(unit.sources().slice(local.origin.span()), Ok("current"));
            local
        };
        let outer = local_at(outer_name);
        let inner = local_at(inner_name);
        assert_eq!(outer.updates.len(), 2, "outer declaration and reassignment");
        assert_eq!(inner.updates.len(), 1, "inner declaration only");
        assert_eq!(outer.updates[0].origin, outer.origin);
        assert_eq!(inner.updates[0].origin, inner.origin);
        let final_write = outer.updates[1].origin.span();
        assert_eq!(final_write.source_id(), span.source_id());
        assert_eq!(final_write.start(), assignment);
        assert_eq!(unit.sources().slice(final_write), Ok("current = a + 2"));
        let key = (function.name.clone(), span.start(), span.end());
        let records = completed
            .iter()
            .filter_map(|(&path, entries)| entries.contains(&key).then_some(path))
            .collect::<Vec<_>>();
        let route = match records.as_slice() {
            [] => "unclassified",
            [route] => *route,
            _ => panic!("ambiguous actual completed route: {records:?}"),
        };
        assert_eq!(route, "refine", "ordinary verified route must migrate");
        println!(
            "shadowed-loop\trooted={rooted}\tverified-route={route}\t{}\t{}\t{}",
            function.name,
            span.start(),
            span.end()
        );
        verified += 1;
    }
    assert!(
        failures.is_empty(),
        "original shadowed debug source regression: {failures:?}"
    );
    assert_eq!(verified, 2);
}

#[test]
fn original_shadowed_loop_with_live_held_owner_reports_actual_route_and_cleanup() {
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::{
            Columns, forward, incoming, parameter, result, transport,
        },
        model::{
            BinaryOperator, CheckedArithmeticOperator, ComparisonOperator, EntityId, EntityType,
            LoanKind as SsaLoanKind, Operation, ScalarConstant, SsaTypeKind, TerminatorKind,
        },
        refine_subset_tests::from_same_producer,
    };
    use lang_frontend::{
        name_resolution::{UnitReferenceTarget, UnitSymbolId},
        ownership_checking::{
            LoanKind, UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction,
            UnitIterationExitKind, UnitIterationSourceAccess, UnitLoanTarget,
        },
        parser::{BinaryOperator as AstBinaryOperator, Expression, Item, NameMarker, Statement},
        type_checking::{BuiltinType, ParameterMode, UnitExpressionId, UnitStatementId},
    };
    // Apply the exact two replacements from the old routing control to its
    // source-extracted original. Keep its package prefix and entry f.
    let text = original_shadowed_loop();
    assert_eq!(text.matches("var current = a + 1").count(), 1);
    assert_eq!(text.matches("current = a + 2\n").count(), 1);
    let text = text
        .replace(
            "var current = a + 1",
            "val held = \"outer\"\n    var current = a + 1",
        )
        .replace("current = a + 2\n", "println(held)\n    current = a + 2\n");

    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("p/main.ko", &text)
        } else {
            UnitSource::analyze("p/main.ko", &text)
        }
        .expect("the original live-sibling control remains legal");
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(text.as_str())
        );
        let declaration = unit.declaration("f", SymbolKind::Function);
        let span = unit.declaration_span(declaration);
        let source_unit =
            unit.names().names().index().declarations()[declaration.index()].source_unit();
        let names = unit.names().names().source_units()[source_unit.index()].resolution();
        let typed = unit.types();
        let owned = unit.ownership();
        let exact_symbol = |name, start| {
            let [row] = names
                .symbols()
                .iter()
                .filter(|row| {
                    row.name() == name
                        && row.span().source_id() == span.source_id()
                        && row.span().start() == start
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique authored symbol {name} at {start}");
            };
            (UnitSymbolId::new(source_unit, row.id()), row.span())
        };
        let (held, held_span) = exact_symbol("held", text.find("val held").unwrap() + "val ".len());
        let (outer, outer_span) =
            exact_symbol("current", text.find("var current").unwrap() + "var ".len());
        let (inner, inner_span) =
            exact_symbol("current", text.find("val current").unwrap() + "val ".len());
        let (scalar, scalar_span) = exact_symbol("a", text.find("a: Int").unwrap());
        let int = typed.types().builtin(BuiltinType::Int).unwrap();
        let signature = typed
            .signatures()
            .declaration(declaration)
            .unwrap()
            .callable()
            .unwrap();
        let [formal] = signature.parameters() else {
            panic!("one actual source formal")
        };
        assert_eq!(formal.symbol(), Some(scalar));
        assert_eq!(formal.mode(), ParameterMode::Borrow);
        assert_eq!(formal.ty(), int);
        assert_eq!(typed.symbol_type(scalar), Some(int));
        assert_eq!(unit.sources().slice(scalar_span), Ok("a"));
        assert_eq!(signature.return_type(), int);
        assert!(signature.receiver().is_none());
        assert_ne!(held, outer);
        assert_ne!(held, inner);
        assert_ne!(outer, inner);
        // Parameter binding descriptors do not describe ordinary val/var locals.
        // Formation history is not current owner authority: the exact Shared
        // print loan, named Drop, and physical identities below prove that.
        for symbol in [held, outer, inner] {
            assert!(
                owned.formed_owned_locals().contains(&symbol),
                "actual successful local initialization: {symbol:?}"
            );
        }
        assert_eq!(
            typed.symbol_type(held),
            typed.types().builtin(BuiltinType::String)
        );
        assert_eq!(
            typed.symbol_type(outer),
            typed.types().builtin(BuiltinType::Int)
        );
        assert_eq!(
            typed.symbol_type(inner),
            typed.types().builtin(BuiltinType::Int)
        );
        let ast = unit.parsed().ast();
        let exact = |start, spelling| {
            let [(id, node)] = ast
                .expressions()
                .iter()
                .filter(|(_, node)| {
                    node.span().source_id() == span.source_id()
                        && node.span().start() == start
                        && unit.sources().slice(node.span()) == Ok(spelling)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one source expression {spelling}")
            };
            (UnitExpressionId::new(source_unit, id), node.span())
        };
        let (owned_expr, owned_span) = exact(text.find("\"outer\"").unwrap(), "\"outer\"");
        let (provider, provider_span) =
            exact(text.find("arrayOf(\"loop\")").unwrap(), "arrayOf(\"loop\")");
        let (print, print_span) = exact(text.find("println(held)").unwrap(), "println(held)");
        let (argument, argument_span) = exact(
            text.find("println(held)").unwrap() + "println(".len(),
            "held",
        );
        let (write, write_span) = exact(text.find("current = a + 2").unwrap(), "current = a + 2");
        let (return_expr, return_span) =
            exact(text.find("return current").unwrap(), "return current");
        let Expression::Return {
            value: Some(return_value),
            ..
        } = ast
            .expressions()
            .get(return_expr.expression())
            .unwrap()
            .payload()
        else {
            panic!("authored scalar return")
        };
        let returned_span = ast.expressions().get(*return_value).unwrap().span();
        let [returned_ref] = unit
            .names()
            .names()
            .references_at(source_unit, returned_span)
        else {
            panic!("actual return lexical reference")
        };
        assert_eq!(returned_ref.target(), &UnitReferenceTarget::Symbol(outer));
        assert_eq!(
            typed.expression_type(UnitExpressionId::new(source_unit, *return_value)),
            Some(int)
        );
        let initializer_at = |name_span| {
            let [initializer] = ast
                .items()
                .iter()
                .filter_map(|(_, row)| match row.payload() {
                    Item::Variable {
                        name: NameMarker::Present(name),
                        initializer,
                        ..
                    } if *name == name_span => Some(*initializer),
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one authored local initializer")
            };
            UnitExpressionId::new(source_unit, initializer)
        };
        let authored_adds = [
            exact(text.find("a + 1").unwrap(), "a + 1"),
            exact(text.find("a + 10").unwrap(), "a + 10"),
            exact(text.find("a + 2").unwrap(), "a + 2"),
        ];
        assert_eq!(initializer_at(outer_span), authored_adds[0].0);
        assert_eq!(initializer_at(inner_span), authored_adds[1].0);

        let [reference] = unit
            .names()
            .names()
            .references_at(source_unit, argument_span)
        else {
            panic!("one source-qualified held reference");
        };
        assert_eq!(reference.target(), &UnitReferenceTarget::Symbol(held));
        assert!(typed.call(print).unwrap().prints_line());
        let [held_loan] = owned
            .loans()
            .iter()
            .filter(|row| row.call() == print && row.argument() == argument)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual held print loan")
        };
        assert_eq!(held_loan.kind(), LoanKind::Shared);
        assert!(
            matches!(held_loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == held)
        );
        let held_ends: Vec<_> = owned
            .direct_call_loan_ends()
            .iter()
            .filter(|row| row.loan() == held_loan)
            .collect();
        println!("live-held rooted={rooted} actual Shared call-end rows={held_ends:?}");
        let [held_end] = held_ends.as_slice() else {
            panic!("one actual independent held call-end receipt")
        };
        assert_eq!(held_end.point(), UnitDropPoint::CallReturn(print));
        assert_eq!(held_end.preceding_drops(), 0);
        assert_eq!(held_end.preceding_call_loan_ends(), 0);
        let assignment = typed.assignment(write).unwrap();
        assert!(assignment.falls_through());
        assert_eq!(assignment.value(), authored_adds[2].0);
        let target = ast
            .expressions()
            .get(assignment.target().expression())
            .unwrap()
            .span();
        let [target_reference] = unit.names().names().references_at(source_unit, target) else {
            panic!("actual post-loop assignment target");
        };
        assert_eq!(
            target_reference.target(),
            &UnitReferenceTarget::Symbol(outer)
        );

        let [plan] = owned
            .iterations()
            .iter()
            .filter(|plan| plan.source() == Some(&UnitLoanTarget::Temporary(provider)))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual temporary Array provider");
        };
        assert_eq!(plan.source_access(), UnitIterationSourceAccess::Temporary);
        let statement = plan.descriptor().statement();
        let [exit] = plan
            .exits()
            .iter()
            .filter(|exit| exit.kind() == UnitIterationExitKind::Exhaustion)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual exhausted provider")
        };
        let actions = exit.actions();
        let [finish] = actions
            .iter()
            .enumerate()
            .filter_map(|(index, action)| {
                (*action == UnitIterationCleanupAction::FinishProvider(statement)).then_some(index)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact provider finish")
        };
        let [end] = actions
            .iter()
            .enumerate()
            .filter_map(|(index, action)| {
                (*action == UnitIterationCleanupAction::EndSource(statement)).then_some(index)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact provider source end")
        };
        assert!(finish < end);
        let [provider_drop] = owned
            .drops()
            .iter()
            .filter(|row| row.target() == UnitDropTarget::Temporary(provider))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one source-qualified Array owner cleanup")
        };
        assert_eq!(provider_drop.point(), exit.point());
        assert_eq!(provider_drop.value_origin(), provider_span);
        let [held_drop] = owned
            .drops()
            .iter()
            .filter(|row| row.target() == UnitDropTarget::Named(held))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual held owner cleanup")
        };
        let [print_statement] = ast.statements().iter().filter_map(|(id, row)|
            matches!(row.payload(), Statement::Expression { expression } if *expression == print.expression())
                .then_some(UnitStatementId::new(source_unit, id))
        ).collect::<Vec<_>>()[..] else { panic!("one actual held print statement") };
        assert!(
            matches!(held_drop.point(),
            UnitDropPoint::CallReturn(id) if id == print)
                || held_drop.point() == UnitDropPoint::AfterStatement(print_statement)
                || held_drop.point() == UnitDropPoint::ControlTransfer(return_expr)
        );
        assert_ne!(held_drop.point(), provider_drop.point());
        assert!(
            matches!(held_drop.value_origin(), origin if origin == held_span || origin == owned_span)
        );
        assert!(!held_drop.is_conditional_temporary());
        println!(
            "live-held-fe rooted={rooted} held={held:?} source={owned_expr:?}/{owned_span:?} drop={held_drop:?} provider={provider_drop:?}"
        );

        assert_eq!(
            unit.sources().source_name(span.source_id()),
            Ok("p/main.ko")
        );
        assert_eq!(span.source_id(), unit.parsed().source_id());
        // Observe gates from exactly the existing ordinary lowering. Resolve
        // them against the same successfully verified function, not a replay.
        let (program, entry) = crate::ssa::refine::route_gate_trace::observe(
            &[("p/main.ko", span.start(), span.end())],
            || {
                let (lowered, completed) = observe(|| unit.lower_entry(declaration));
                let (program, entry) = lowered.expect("original ordinary Refine lowers");
                verify_program(&program).expect("actual default SSA verifies");
                crate::llvm::render_verified_program(&program)
                    .expect("actual structural LLVM verifies");
                let function = program
                    .module(entry.module())
                    .unwrap()
                    .function(entry)
                    .unwrap();
                assert_eq!(function.origin, Origin::Source(span));
                let key = (function.name.clone(), span.start(), span.end());
                let records: Vec<_> = completed
                    .iter()
                    .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                    .collect();
                let [route] = records.as_slice() else {
                    panic!("one actual ordinary completed route: {records:?}");
                };
                crate::ssa::refine::route_gate_trace::verify(|path, start, end| {
                    assert_eq!((path, start, end), ("p/main.ko", span.start(), span.end()));
                    (span, *route)
                });
                crate::ssa::refine::route_gate_trace::verify_factory(span, provider_span);
                assert_eq!(records, ["refine"], "actual ordinary completed route");
                (program, entry)
            },
        );
        let function = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        println!(
            "live-held rooted={rooted} actual debug locals={:?}",
            function.debug_locals
        );
        let find_local = |symbol, name_span| {
            // Ordinary Refine records an exact lexical origin and unique Slot
            // updates. DebugLocal::symbol is the Compatibility reassignment
            // lookup field, not a required Refine tag. Verify the authored
            // source identity independently before accepting the row.
            let name = unit
                .sources()
                .slice(name_span)
                .expect("authored local name");
            let [row] = function
                .debug_locals
                .iter()
                .filter(|row| row.origin == Origin::Source(name_span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique source debug local {symbol:?}/{name_span:?}")
            };
            assert_eq!(row.name, name);
            assert!(row.arg_index.is_none());
            assert!(row.symbol.is_none_or(|actual| actual == symbol));
            let initial = row.updates.first().expect("actual lexical Slot definition");
            assert_eq!(initial.origin, row.origin);
            assert_eq!(initial.entity, row.entity);
            assert!(function.entity(initial.entity).is_some());
            row
        };
        let held_local = find_local(held, held_span);
        let outer_local = find_local(outer, outer_span);
        let inner_local = find_local(inner, inner_span);
        assert_ne!(held_local.entity, outer_local.entity);
        assert_ne!(held_local.entity, inner_local.entity);
        assert_ne!(outer_local.entity, inner_local.entity);
        assert_eq!(outer_local.updates.len(), 2);
        assert_eq!(inner_local.updates.len(), 1);
        assert_eq!(outer_local.updates[1].origin, Origin::Source(write_span));
        assert_ne!(outer_local.updates[1].entity, inner_local.entity);
        let same = |actual, expected| from_same_producer(function, actual, expected);
        // Validate the physical producers independently of debug metadata.
        // The three authored additions have distinct source spans and literal
        // operands but the same real Int parameter root across loop transport.
        let module = program.module(entry.module()).unwrap();
        let is_int = |entity| {
            let actual = function
                .entity(entity)
                .expect("actual SSA debug/operand entity");
            matches!(actual.ty, EntityType::Value(ty) if module.type_kind(ty) == Some(&SsaTypeKind::Integer { bits: 32, signed: true }))
        };
        let input = scalar_producers::shared_int_input(module, function);
        let updates = [
            &outer_local.updates[0],
            &inner_local.updates[0],
            &outer_local.updates[1],
        ];
        scalar_producers::log_scalar_ir(rooted, function);
        let mut authenticated_reads = Vec::new();
        let mut sums = Vec::new();
        for (((expression, expression_span), literal), update) in
            authored_adds.into_iter().zip([1_i128, 10, 2]).zip(updates)
        {
            let Expression::Binary {
                left,
                operator: AstBinaryOperator::Add,
                right,
                ..
            } = ast
                .expressions()
                .get(expression.expression())
                .unwrap()
                .payload()
            else {
                panic!("exact authored checked addition")
            };
            let lhs = ast.expressions().get(*left).unwrap();
            let rhs = ast.expressions().get(*right).unwrap();
            assert!(matches!(lhs.payload(), Expression::Name));
            assert_eq!(unit.sources().slice(lhs.span()), Ok("a"));
            assert_eq!(
                unit.sources().slice(rhs.span()).unwrap(),
                literal.to_string()
            );
            let [referenced] = unit.names().names().references_at(source_unit, lhs.span()) else {
                panic!("one actual source-qualified input use")
            };
            assert_eq!(referenced.target(), &UnitReferenceTarget::Symbol(scalar));
            for operand in [
                expression,
                UnitExpressionId::new(source_unit, *left),
                UnitExpressionId::new(source_unit, *right),
            ] {
                assert_eq!(typed.expression_type(operand), Some(int));
            }
            let [add] = function
                .instructions
                .iter()
                .filter(|row| {
                    row.origin == Origin::Source(expression_span)
                        && matches!(
                            row.operation,
                            Operation::CheckedArithmetic {
                                operator: CheckedArithmeticOperator::Add,
                                ..
                            }
                        )
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual source Add {expression_span:?}")
            };
            let Operation::CheckedArithmetic {
                left: physical_left,
                right: physical_right,
                ..
            } = add.operation
            else {
                unreachable!()
            };
            let [constant] = function
                .instructions
                .iter()
                .filter(|row| {
                    row.origin == Origin::Source(rhs.span())
                        && row.operation == Operation::Constant(ScalarConstant::Integer(literal))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("exact authored literal producer {:?}", rhs.span())
            };
            let [literal_value @ EntityId::Value(_)] = constant.results.as_slice() else {
                panic!("actual literal")
            };
            let read = scalar_producers::exact_input_read(
                function,
                EntityId::Value(physical_left),
                input,
                lhs.span(),
                &authenticated_reads,
            );
            assert!(is_int(read));
            authenticated_reads.push(read);
            assert!(same(EntityId::Value(physical_right), *literal_value));
            assert!(
                is_int(EntityId::Value(physical_left)) && is_int(EntityId::Value(physical_right))
            );
            let [produced @ EntityId::Value(_), EntityId::Value(failure)] = add.results.as_slice()
            else {
                panic!("actual checked sum and failure")
            };
            assert!(is_int(*produced));
            let TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } = &function
                .block(add.block)
                .unwrap()
                .terminator
                .as_ref()
                .unwrap()
                .kind
            else {
                panic!("actual overflow split")
            };
            assert_eq!(condition, failure);
            assert_ne!(when_true.target, when_false.target);
            assert_eq!(
                function
                    .block(when_true.target)
                    .unwrap()
                    .terminator
                    .as_ref()
                    .unwrap()
                    .kind,
                TerminatorKind::Abort
            );
            let success = function.block(when_false.target).unwrap();
            assert_eq!(incoming(function, success.id), [(add.block, when_false)]);
            // A local Alias is emitted immediately at this normal successor.
            // If represented by a live block parameter, authenticate the exact
            // incoming column rather than allowing a same-type operand.
            assert_eq!(update.block, Some(success.id));
            if let Some(after) = update.after_instruction {
                assert!(success.instructions.contains(&after));
            }
            assert!(is_int(update.entity));
            assert!(same(update.entity, *produced));
            if update.entity != *produced {
                let (block, slot) =
                    parameter(function, update.entity).expect("actual Add successor column");
                assert_eq!(block, success.id);
                assert_eq!(when_false.arguments.get(slot), Some(produced));
            }
            assert!(!same(read, *produced));
            assert!(!same(*literal_value, *produced));
            sums.push(*produced);
        }
        assert_eq!(sums.len(), 3);
        assert_ne!(sums[0], sums[1]);
        assert_ne!(sums[0], sums[2]);
        assert_ne!(sums[1], sums[2]);
        let [actual_return] = function
            .blocks
            .iter()
            .filter_map(|block| {
                let term = block.terminator.as_ref()?;
                matches!(term.kind, TerminatorKind::Return { .. }).then_some(term)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual normal return")
        };
        assert_eq!(actual_return.origin, Origin::Source(return_span));
        let TerminatorKind::Return { values } = &actual_return.kind else {
            unreachable!()
        };
        let [returned] = values.as_slice() else {
            panic!("one actual returned Int")
        };
        let returned = EntityId::Value(*returned);
        assert!(is_int(returned));
        assert!(same(returned, sums[2]));
        assert!(same(outer_local.updates[1].entity, sums[2]));
        assert!(!same(returned, sums[0]) && !same(returned, sums[1]));
        println!(
            "live-held rooted={rooted} verified scalar input={input:?} sums={sums:?} return={returned:?}"
        );
        let [held_formation] = function.instructions.iter().filter(|row|
            row.origin == Origin::Source(owned_span) && matches!(&row.operation, Operation::StringLiteral { bytes, .. } if bytes == b"outer"))
            .collect::<Vec<_>>()[..] else { panic!("one exact owner literal") };
        let [held_owner @ EntityId::Value(_)] = held_formation.results.as_slice() else {
            panic!("actual String owner")
        };
        assert!(same(held_local.entity, *held_owner));
        let [construct] = function
            .instructions
            .iter()
            .filter(|row| {
                row.origin == Origin::Source(provider_span)
                    && matches!(row.operation, Operation::ContainerConstruct { .. })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored Array construction")
        };
        let [provider_owner @ EntityId::Value(_)] = construct.results.as_slice() else {
            panic!("actual Array owner")
        };
        assert_ne!(held_owner, provider_owner);
        let root_place = |expected| {
            let [row] = function.instructions.iter().filter(|row| matches!(row.operation, Operation::RootPlace { owner } if same(EntityId::Value(owner), expected)))
                .collect::<Vec<_>>()[..] else { panic!("one root place for {expected:?}") };
            let [EntityId::Place(place)] = row.results.as_slice() else {
                panic!("actual owned root place")
            };
            *place
        };
        let begin = |expected| {
            let place = root_place(expected);
            let [row] = function
                .instructions
                .iter()
                .filter(|row| {
                    row.operation
                        == Operation::BorrowBegin {
                            place,
                            kind: SsaLoanKind::Shared,
                        }
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual Shared root acquisition")
            };
            let [loan @ EntityId::Loan(_)] = row.results.as_slice() else {
                panic!("actual root loan")
            };
            (row, *loan)
        };
        let (_, provider_loan) = begin(*provider_owner);
        let (held_begin, held_loan) = begin(*held_owner);
        let [held_print] = function.instructions.iter().filter(|row| row.origin == Origin::Source(print_span)
            && matches!(row.operation, Operation::PrintString { value } if same(EntityId::Loan(value), held_loan)))
            .collect::<Vec<_>>()[..] else { panic!("one actual print of the exact held loan") };
        let cleanup = |entity| {
            let [row] = function
                .instructions
                .iter()
                .filter(|row| match row.operation {
                    Operation::BorrowEnd { loan } => same(EntityId::Loan(loan), entity),
                    Operation::Drop { owner } => same(EntityId::Value(owner), entity),
                    _ => false,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one cleanup of actual {entity:?}")
            };
            row
        };
        let (provider_end, provider_drop) = (cleanup(provider_loan), cleanup(*provider_owner));
        let (held_end, held_drop) = (cleanup(held_loan), cleanup(*held_owner));
        let [length] = function.instructions.iter().filter(|row| matches!(row.operation, Operation::ContainerLength { owner } if same(owner, provider_loan)))
            .collect::<Vec<_>>()[..] else { panic!("actual source length") };
        let [length_value @ EntityId::Value(_)] = length.results.as_slice() else {
            panic!("actual provider length value")
        };
        let [has_next] = function.instructions.iter().filter(|row| matches!(row.operation,
            Operation::Compare { operator: ComparisonOperator::LessThan, right, .. } if same(EntityId::Value(right), *length_value)))
            .collect::<Vec<_>>()[..] else { panic!("actual provider condition") };
        let [EntityId::Value(next)] = has_next.results.as_slice() else {
            panic!("actual next predicate")
        };
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &function
            .block(has_next.block)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap()
            .kind
        else {
            panic!("actual provider branch")
        };
        assert_eq!(condition, next);
        assert_ne!(when_true.target, when_false.target);

        // The left operand must be the actual transported cursor, rather
        // than an unrelated same-typed Int that happens to compare to length.
        let Operation::Compare {
            left: cursor,
            right: snapshot,
            ..
        } = has_next.operation
        else {
            unreachable!()
        };
        let cursor = EntityId::Value(cursor);
        let snapshot = EntityId::Value(snapshot);
        let header = has_next.block;
        let (cursor_header, cursor_slot) =
            parameter(function, cursor).expect("real header cursor parameter");
        let (snapshot_header, snapshot_slot) =
            parameter(function, snapshot).expect("real header length parameter");
        assert_eq!((cursor_header, snapshot_header), (header, header));
        assert_ne!(cursor_slot, snapshot_slot);
        assert_eq!(incoming(function, when_true.target), [(header, when_true)]);
        let body =
            forward(function, when_true, &[cursor]).expect("actual header-to-body cursor edge");
        let [body_cursor @ EntityId::Value(index)] = body.entities.as_slice() else {
            panic!("one actual body cursor column");
        };
        let [element] = function
            .instructions
            .iter()
            .filter(|row| matches!(row.operation, Operation::ContainerElementPlace { .. }))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual provider element projection")
        };
        assert_eq!(element.block, when_true.target);
        let Operation::ContainerElementPlace {
            owner,
            index: actual,
        } = element.operation
        else {
            unreachable!()
        };
        assert!(same(owner, provider_loan));
        assert_eq!(actual, *index, "element reads the exact compared cursor");

        // The preheader is the source-length block, not necessarily entry:
        // the original outer scalar's checked Add may precede the provider.
        let predecessors = incoming(function, header);
        let [(preheader, enter)] = predecessors
            .iter()
            .copied()
            .filter(|(block, _)| *block == length.block)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual provider preheader edge")
        };
        let [(latch, backedge)] = predecessors
            .iter()
            .copied()
            .filter(|(block, _)| *block != preheader)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact loop backedge")
        };
        assert_eq!(enter.arguments[snapshot_slot], *length_value);
        let zero =
            result(function, enter.arguments[cursor_slot]).expect("actual initial cursor producer");
        assert_eq!(zero.block, preheader);
        assert_eq!(zero.origin, length.origin);
        assert_eq!(
            zero.operation,
            Operation::Constant(ScalarConstant::Integer(0))
        );
        assert!(same(backedge.arguments[snapshot_slot], *length_value));
        let advance = result(function, backedge.arguments[cursor_slot])
            .expect("actual backedge cursor producer");
        assert_eq!(advance.block, latch);
        let Operation::Binary {
            operator: BinaryOperator::Add,
            left,
            right,
        } = advance.operation
        else {
            panic!("exact provider cursor increment");
        };
        let step = result(function, EntityId::Value(right)).expect("actual provider step producer");
        assert_eq!(step.block, preheader);
        assert_eq!(step.origin, length.origin);
        assert_eq!(
            step.operation,
            Operation::Constant(ScalarConstant::Integer(1))
        );
        let left = EntityId::Value(left);
        if left != *body_cursor {
            let (block, _) =
                parameter(function, left).expect("transported cursor after body control flow");
            assert!(
                transport(
                    function,
                    Columns {
                        block,
                        entities: vec![left]
                    },
                    &body,
                    None
                ),
                "every real incoming cursor column must derive from the exact body cursor"
            );
        }

        // Follow the actual exhaustion edge to the successful scalar return.
        // The only later conditional is checked arithmetic's fatal split;
        // require its true edge to Abort rather than assume branch polarity.
        let events = [
            provider_end.id,
            provider_drop.id,
            held_begin.id,
            held_print.id,
            held_end.id,
            held_drop.id,
        ];
        let mut actual = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        let mut current = when_false.target;
        loop {
            assert!(seen.insert(current), "exhaustion suffix must not cycle");
            let block = function.block(current).unwrap();
            actual.extend(
                block
                    .instructions
                    .iter()
                    .copied()
                    .filter(|id| events.contains(id)),
            );
            match &block.terminator.as_ref().unwrap().kind {
                TerminatorKind::Branch(edge) => current = edge.target,
                TerminatorKind::Conditional {
                    condition,
                    when_true,
                    when_false,
                } => {
                    assert!(block.instructions.iter().any(|id| {
                        let inst = function.instruction(*id).unwrap();
                        matches!(inst.operation, Operation::CheckedArithmetic { .. }) &&
                            matches!(inst.results.as_slice(), [_, EntityId::Value(failure)] if failure == condition)
                    }));
                    assert!(matches!(
                        function
                            .block(when_true.target)
                            .unwrap()
                            .terminator
                            .as_ref()
                            .unwrap()
                            .kind,
                        TerminatorKind::Abort
                    ));
                    current = when_false.target;
                }
                TerminatorKind::Return { .. } => break,
                other => panic!("unexpected exhaustion suffix {other:?}"),
            }
        }
        assert_eq!(
            actual, events,
            "provider cleanup before held print and unique retirement"
        );
        println!(
            "live-held rooted={rooted} refine actual-function={entry:?}/{span:?} events={actual:?}"
        );
    }
}

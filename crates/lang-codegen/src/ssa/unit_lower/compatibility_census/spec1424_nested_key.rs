//! D10-R07 actual first admission gate of the frozen SPEC-1424 nested_key
//! source. Prior same-object evidence observed read in Compatibility;
//! this regression now requires all three authored actors in Refine.
use super::r05_named_neighbors::full_residual::{physical, source_facts};
use super::{UnitSource, observe};
use crate::ssa::{
    model::{EntityId, Operation, Origin, TerminatorKind},
    refine::route_gate_trace,
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{LoanKind, OwnershipBindingKind, UnitDropPoint, UnitLoanTarget},
    parser::Expression,
    type_checking::{
        BuiltinType, ExpressionCategory, ParameterMode, UnitAggregateProjectionReceiver,
        UnitCallTarget, UnitExpressionId,
    },
};

const RAW: &str =
    include_str!("../../../../../lang-cli/src/frozen_project_routes/v1_spec1424/nested_key.ko.in");
const GROUPED: &str = include_str!(
    "../../../../../lang-cli/src/frozen_project_routes/v1_spec1424/nested_key_parenthesized.ko.in"
);

#[test]
#[ignore = "D10-R07 SPEC-1424 nested_key original strict exact ordinary Refine routes and physical field borrow"]
fn frozen_nested_key_reports_actual_read_route_and_field_loan() {
    // Exact previously observed original frozen 1acda bytes; no fixture edit.
    assert_eq!(RAW.len(), 240);
    let source = format!("package app\n{RAW}");
    assert_eq!(source.len(), 252);
    assert_eq!(
        &source[83..125],
        "fun read(p: Part): Unit = println(p.value)"
    );
    println!(
        "spec1424 nested_key raw SHA=5dd346ce58b21638b51f84398821bd608d173376724e5e34b7d02f41cbaef021 project SHA=27dd4a614f697fb7fb1c387897412258b4d3fdcd9ca33a3df4f18912ba7af62e source={source:?}"
    );
    strict_field_output(&source, false);
}

#[test]
#[ignore = "D10-R07 exact parenthesized nested_key strict ordinary Refine routes and physical field borrow"]
fn frozen_nested_key_parenthesized_reports_actual_read_route_and_field_loan() {
    assert_eq!(GROUPED.len(), 242);
    assert_eq!(RAW.matches("println(p.value)").count(), 1);
    assert_eq!(
        GROUPED,
        RAW.replace("println(p.value)", "println((p.value))")
    );
    let source = format!("package app\n{GROUPED}");
    assert_eq!(source.len(), 254);
    assert_eq!(
        &source[83..127],
        "fun read(p: Part): Unit = println((p.value))"
    );
    println!(
        "spec1424 grouped adjacent raw SHA=90121ea99d9348cb59d809161ed19085ca9f44b5103bcf226147b51dd33c572e project SHA=ac9c934833329a93d65677f653b46cb90563474081724d67099f984a63bfabfd source={source:?}"
    );
    strict_field_output(&source, true);
    // Group syntax in a Block is outside the narrow expression-body
    // publication path. Its real Shared token must not gain this End receipt.
    let adjacent = source.replace("= println((p.value))", "{ println((p.value)) }");
    assert_ne!(adjacent, source);
    for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
        let unit = analyze("app/main.ko", &adjacent).expect("legal grouped block control");
        unit.assert_frontend_clean();
        let owned = unit.ownership();
        let [loan] = owned
            .loans()
            .iter()
            .filter(|row| {
                unit.sources().slice(row.begin_span()) == Ok("(p.value)")
                    && unit.sources().slice(row.end_span()) == Ok("println((p.value))")
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one real grouped block token");
        };
        assert_eq!(loan.kind(), LoanKind::Shared);
        assert!(
            matches!(loan.target(), UnitLoanTarget::Place(place) if place.as_field_path().is_some_and(|fields| fields.len() == 1))
        );
        assert!(
            !owned
                .direct_call_loan_ends()
                .iter()
                .any(|row| row.loan().call() == loan.call())
        );
    }
}

fn strict_field_output(source: &str, grouped: bool) {
    for (layout, analyze) in [UnitSource::analyze_rooted, UnitSource::analyze]
        .into_iter()
        .enumerate()
    {
        let unit = analyze("app/main.ko", source).expect("frozen legal Unit source");
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(source)
        );
        let authored = if grouped {
            [("read", 83, 127), ("show", 128, 173), ("main", 175, 253)]
        } else {
            [("read", 83, 125), ("show", 126, 171), ("main", 173, 251)]
        };
        let actors = authored.map(|(name, start, end)| {
            let decl = unit.declaration(name, SymbolKind::Function);
            let span = unit.declaration_span(decl);
            assert_eq!(span.source_id(), unit.parsed().source_id());
            assert_eq!((span.start(), span.end()), (start, end));
            (name, decl, span)
        });
        let (_, read, scope) = actors[0];
        let (_, main, _) = actors[2];
        let names = unit.names().names();
        let record = &names.index().declarations()[read.index()];
        assert_eq!(record.id(), read);
        let source_unit = record.source_unit();
        let ast = unit.parsed().ast();
        let typed = unit.types();
        let owned = unit.ownership();
        let signature = typed
            .signatures()
            .declaration(read)
            .unwrap()
            .callable()
            .unwrap();
        let [formal] = signature.parameters() else {
            panic!("one actual read formal");
        };
        let root = formal.symbol().expect("actual source-qualified formal");
        assert_eq!(root.source_unit(), source_unit);
        assert_eq!(formal.mode(), ParameterMode::Borrow);
        assert_eq!(owned.binding_kind(root), Some(OwnershipBindingKind::Shared));
        assert_eq!(typed.is_resource_type(formal.ty()), Some(false));
        let string = typed.types().builtin(BuiltinType::String).unwrap();
        let unit_ty = typed.types().builtin(BuiltinType::Unit).unwrap();
        assert_eq!(signature.return_type(), unit_ty);
        let exact = |text: &str| {
            let [id] = ast
                .expressions()
                .iter()
                .filter_map(|(id, node)| {
                    let at = node.span();
                    (at.source_id() == scope.source_id()
                        && at.start() >= scope.start()
                        && at.end() <= scope.end()
                        && unit.sources().slice(at) == Ok(text))
                    .then_some(id)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one real authored expression {text}");
            };
            UnitExpressionId::new(source_unit, id)
        };
        let call = exact(if grouped {
            "println((p.value))"
        } else {
            "println(p.value)"
        });
        let argument = exact(if grouped { "(p.value)" } else { "p.value" });
        let leaf = exact("p.value");
        let receiver = exact("p");
        if grouped {
            assert!(
                matches!(ast.expressions().get(argument.expression()).unwrap().payload(), Expression::Group { expression } if *expression == leaf.expression())
            );
            let Expression::Call { arguments, .. } =
                ast.expressions().get(call.expression()).unwrap().payload()
            else {
                panic!("actual authored print call")
            };
            assert!(
                matches!(arguments.as_slice(), [actual] if actual.value == argument.expression())
            );
            assert_ne!(argument, leaf);
        }
        let descriptor = typed.call(call).expect("actual print descriptor");
        assert!(
            matches!(descriptor.target(), UnitCallTarget::External(_)) && descriptor.prints_line()
        );
        assert_eq!(descriptor.return_type(), unit_ty);
        let [mapping] = descriptor.arguments() else {
            panic!("one actual argument mapping");
        };
        assert_eq!(
            (
                mapping.argument_index(),
                mapping.parameter_index(),
                mapping.mode(),
                mapping.parameter_type()
            ),
            (0, 0, ParameterMode::Borrow, string)
        );
        let projection = typed
            .aggregate_projection(leaf)
            .expect("actual typed field projection");
        assert_eq!(projection.expression(), leaf);
        assert_eq!(
            projection.receiver(),
            UnitAggregateProjectionReceiver::Expression(receiver)
        );
        assert_eq!(projection.ty(), string);
        assert!(matches!(
            ast.expressions()
                .get(receiver.expression())
                .unwrap()
                .payload(),
            Expression::Name
        ));
        let receiver_span = ast.expressions().get(receiver.expression()).unwrap().span();
        let [reference] = names.references_at(source_unit, receiver_span) else {
            panic!("one actual receiver reference");
        };
        assert_eq!(reference.target(), &UnitReferenceTarget::Symbol(root));
        let field = projection.field();
        let field_symbol = &names.source_units()[field.source_unit().index()]
            .resolution()
            .symbols()[field.symbol().index()];
        assert_eq!(field_symbol.id(), field.symbol());
        assert_eq!(unit.sources().slice(field_symbol.span()), Ok("value"));
        if grouped {
            // The leaf is only the projection identity. The authored group
            // must remain the actual completed synchronous loan operand.
            assert!(typed.aggregate_projection(argument).is_none());
            for id in [argument, leaf] {
                assert_eq!(typed.expression_type(id), Some(string));
                assert_eq!(
                    typed.expression_category(id),
                    Some(ExpressionCategory::Place)
                );
                assert_eq!(typed.expression_falls_through(id), Some(true));
                assert!(
                    !owned
                        .drops()
                        .iter()
                        .any(|row| row.point() == UnitDropPoint::AfterExpression(id))
                );
            }
            assert!(owned.call_argument_completed(argument) && owned.call_site_was_entered(call));
            assert_eq!(owned.call_may_dispatch(call), Some(true));
            let [loan] = owned
                .loans()
                .iter()
                .filter(|row| row.call() == call)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual grouped call loan")
            };
            assert_eq!(loan.argument(), argument);
            assert_eq!(loan.kind(), LoanKind::Shared);
            assert!(
                matches!(loan.target(), UnitLoanTarget::Place(place) if place.root() == root && place.as_field_path() == Some(&[field][..]))
            );
            assert_eq!(
                loan.begin_span(),
                ast.expressions().get(argument.expression()).unwrap().span()
            );
            assert_eq!(
                loan.end_span(),
                ast.expressions().get(call.expression()).unwrap().span()
            );
            let [end] = owned
                .direct_call_loan_ends()
                .iter()
                .filter(|row| row.loan().call() == call)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual grouped call end")
            };
            assert_eq!(end.loan(), loan);
            assert_eq!(end.point(), UnitDropPoint::CallReturn(call));
            assert_eq!(
                (end.preceding_drops(), end.preceding_call_loan_ends()),
                (0, 0)
            );
        }
        // Log actual FE contracts, projection/loan/ends/drop and later
        // physical source identity. A missing loan or End remains evidence,
        // not an inferred synthetic receipt or a migration claim.
        source_facts(&unit, read, scope);
        println!(
            "spec1424 nested-key read actual root={root:?} field={field:?} receiver={receiver:?} arg={argument:?} call={call:?} loans={:?} ends={:?}",
            owned
                .loans()
                .iter()
                .filter(|row| row.call() == call)
                .collect::<Vec<_>>(),
            owned
                .direct_call_loan_ends()
                .iter()
                .filter(|row| row.loan().call() == call)
                .collect::<Vec<_>>()
        );
        let expected = actors.map(|(name, _, span)| (name, span.start(), span.end()));
        route_gate_trace::observe_refine(&expected, || {
            let (lowered, routes) = observe(|| unit.lower_entry(main));
            let (program, entry) = lowered.expect("whole frozen ordinary Unit actually emits");
            verify_program(&program).expect("actual valid SSA");
            crate::llvm::render_verified_program_with_entry(&program, entry)
                .expect("actual valid LLVM");
            let functions = || program.modules.iter().flat_map(|m| &m.functions);
            let actual = actors.map(|(name, decl, span)| {
                let [function] = functions()
                    .filter(|f| f.origin == Origin::Source(span))
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual source-qualified actor {name}");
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
                    panic!("one actual completed route for {name}: {routes:?}");
                };
                assert_eq!(route, "refine", "actual migrated source actor {name}");
                println!(
                    "D10-R07 spec1424 nested-key rooted={} {name} {span:?} actual-route={route}",
                    layout == 0
                );
                if decl == read {
                    physical(&unit, function);
                    let [block] = function.blocks.as_slice() else { panic!("one ordinary expression body block") };
                    assert_eq!(function.entry_block(), Some(block.id));
                    let [EntityId::Loan(incoming)] = block.parameters.as_slice() else { panic!("one imported Shared formal") };
                    let [field_id, print_id, end_id] = block.instructions.as_slice() else { panic!("one field borrow, output, and retirement") };
                    let field_row = function.instruction(*field_id).unwrap();
                    let print_row = function.instruction(*print_id).unwrap();
                    let end_row = function.instruction(*end_id).unwrap();
                    let [EntityId::Loan(child)] = field_row.results.as_slice() else { panic!("one actual child loan") };
                    assert_ne!(incoming, child);
                    assert_eq!(field_row.operation, Operation::SharedHeapFieldLoan { base: *incoming, field: 0 });
                    assert_eq!(field_row.origin, Origin::Source(ast.expressions().get(argument.expression()).unwrap().span()));
                    assert_eq!(print_row.operation, Operation::PrintString { value: *child });
                    assert_eq!(print_row.origin, Origin::Source(ast.expressions().get(call.expression()).unwrap().span()));
                    assert_eq!(end_row.operation, Operation::BorrowEnd { loan: *child });
                    assert_eq!(end_row.origin, Origin::Source(ast.expressions().get(call.expression()).unwrap().span()));
                    assert!(print_row.results.is_empty() && end_row.results.is_empty());
                    assert!(matches!(&block.terminator.as_ref().unwrap().kind, TerminatorKind::Return { values } if values.is_empty()));
                    assert_eq!(function.instructions.len(), 3, "no incoming formal End or unrelated operation");
                    route_gate_trace::assert_expression_field_output(span, true);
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
                    panic!("one exact observed actor {name}:{start}..{end}");
                };
                (*span, *route)
            });
        });
    }
}

#[test]
#[ignore = "D10-R07 adjacent source controls for the exact expression field-output gate"]
fn expression_field_output_adjacent_sources_do_not_use_the_new_lane() {
    let source = format!("package app\n{RAW}");
    let original = "fun read(p: Part): Unit = println(p.value)";
    // The Block lane is a distinct existing positive; only the expression
    // field-output nomination must remain unavailable for it. The exact
    // parenthesized expression is now the separate strict selector above.
    let replacement = "fun read(p: Part): Unit { println(p.value) }";
    let source = source.replace(original, replacement);
    for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
        let unit = analyze("app/main.ko", &source).expect("legal adjacent field-print source");
        unit.assert_frontend_clean();
        let read = unit.declaration("read", SymbolKind::Function);
        let span = unit.declaration_span(read);
        assert_eq!(unit.sources().slice(span), Ok(replacement));
        let main = unit.declaration("main", SymbolKind::Function);
        let ((program, entry), _) = route_gate_trace::observe_partial(&[span], || {
            let result = unit
                .lower_entry(main)
                .expect("previously legal adjacent lowering");
            route_gate_trace::assert_expression_field_output(span, false);
            result
        });
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
}

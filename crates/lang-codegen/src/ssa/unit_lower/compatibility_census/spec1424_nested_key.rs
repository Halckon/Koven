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
    ownership_checking::OwnershipBindingKind,
    parser::Expression,
    type_checking::{
        BuiltinType, ParameterMode, UnitAggregateProjectionReceiver, UnitCallTarget,
        UnitExpressionId,
    },
};

const RAW: &str =
    include_str!("../../../../../lang-cli/src/frozen_project_routes/v1_spec1424/nested_key.ko.in");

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
    for (layout, analyze) in [UnitSource::analyze_rooted, UnitSource::analyze]
        .into_iter()
        .enumerate()
    {
        let unit = analyze("app/main.ko", &source).expect("frozen legal Unit source");
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(source.as_str())
        );
        let actors = [("read", 83, 125), ("show", 126, 171), ("main", 173, 251)].map(
            |(name, start, end)| {
                let decl = unit.declaration(name, SymbolKind::Function);
                let span = unit.declaration_span(decl);
                assert_eq!(span.source_id(), unit.parsed().source_id());
                assert_eq!((span.start(), span.end()), (start, end));
                (name, decl, span)
            },
        );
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
        let call = exact("println(p.value)");
        let argument = exact("p.value");
        let receiver = exact("p");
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
            .aggregate_projection(argument)
            .expect("actual typed field projection");
        assert_eq!(projection.expression(), argument);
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
    for replacement in [
        "fun read(p: Part): Unit { println(p.value) }",
        "fun read(p: Part): Unit = println((p.value))",
    ] {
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
}

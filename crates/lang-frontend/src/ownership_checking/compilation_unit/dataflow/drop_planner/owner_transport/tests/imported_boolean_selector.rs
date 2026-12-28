//! Independent FE evidence for the old legal imported Borrow constructor selector.
//! No route, runtime or prepared-contract acceptance follows from this observation.
use super::super::super::call_loan_end::imported_selector_observation;
use super::*;
use crate::{
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{
        LoanKind, OwnershipBindingKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget,
    },
    parser::Expression,
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, ParameterMode, UnitCallTarget,
    },
};

const OLD_CONSTRUCTOR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-codegen/src/ssa/refine_subset_tests/temporary_sequential_for.rs"
));
const OLD_CONTROL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-codegen/src/ssa/refine_subset_tests/temporary_sequential_for/mixed_constructor_loop.rs"
));

fn original() -> String {
    let body = OLD_CONSTRUCTOR
        .split_once("const TERMINATING_CONSTRUCTOR_PREFIX: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    let old_test = OLD_CONTROL.split_once("fn borrowed_boolean_selector_ends_its_actual_root_loan_before_either_constructor_arm()").unwrap().1.split_once("fn check_constructor(").unwrap().0;
    assert!(old_test.contains("imported Borrow stays Compatibility"));
    assert!(old_test.contains("fun select(flag: Boolean): Boolean"));
    assert_eq!(body.matches("while (true) { return }").count(), 2);
    assert_eq!(body.matches("if (flag)").count(), 1);
    let computed = body
        .replacen("while (true) { return }", "loop { return }", 1)
        .replacen("while (true) { return }", "loop { break }", 1)
        .replace("if (flag)", "if (select(flag))");
    let original = format!(
        r#"{computed}
fun select(flag: Boolean): Boolean {{ println("selector"); return flag }}
"#
    );
    assert_eq!(original.len(), 454);
    // Exactly the already-staged Project control's packaged input. Only FE is
    // observed here, separately in both rooted and memory-document layouts.
    let packaged = format!("package app\n{original}\nfun main(): Unit {{ f(true); f(false) }}");
    assert_eq!(packaged.len(), 505);
    packaged
}

#[test]
fn original_imported_boolean_selector_observes_actual_raw_and_published_call_end() {
    let source = original();
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("app/main.ko", &source, rooted);
        let parts = fixture.prepublication_parts();
        let source_unit = fixture.source(0);
        let source_id = fixture.parsed[0].source_id();
        assert_eq!(fixture.sources.source_text(source_id), Ok(source.as_str()));
        let ast = fixture.parsed[0].ast().expressions();
        let call = UnitExpressionId::new(source_unit, fixture.expression(0, "select(flag)"));
        let prefix = UnitExpressionId::new(source_unit, fixture.expression(0, "firstArgument()"));
        let call_node = ast.get(call.expression()).unwrap();
        let Expression::Call {
            arguments,
            callee,
            type_arguments,
            ..
        } = call_node.payload()
        else {
            panic!("actual selector Call")
        };
        let [argument] = arguments.as_slice() else {
            panic!("one actual selector operand")
        };
        let argument = UnitExpressionId::new(source_unit, argument.value);
        assert!(type_arguments.is_empty());
        let root_node = ast.get(argument.expression()).unwrap();
        assert!(matches!(root_node.payload(), Expression::Name));
        assert!(matches!(
            ast.get(*callee).unwrap().payload(),
            Expression::Name
        ));
        let [root_ref] = fixture
            .names
            .names()
            .references_at(source_unit, root_node.span())
        else {
            panic!("one actual selector root reference")
        };
        let UnitReferenceTarget::Symbol(root) = root_ref.target() else {
            panic!("actual source-qualified selector argument root")
        };
        let typed = fixture.typed.types();
        let boolean = typed.types().builtin(BuiltinType::Boolean).unwrap();
        let names = fixture.names.names().index();
        let [worker] = names
            .declarations()
            .iter()
            .filter(|row| {
                row.source_unit() == source_unit
                    && row.kind() == SymbolKind::Function
                    && row.name() == "f"
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one real caller f")
        };
        let worker_signature = typed
            .signatures()
            .declaration(worker.id())
            .unwrap()
            .callable()
            .unwrap();
        let [incoming] = worker_signature.parameters() else {
            panic!("one declared caller formal")
        };
        assert_eq!(incoming.symbol(), Some(*root));
        assert_eq!(incoming.mode(), ParameterMode::Borrow);
        assert_eq!(incoming.ty(), boolean);
        assert_eq!(typed.symbol_type(*root), Some(boolean));
        let selector = typed.call(call).unwrap();
        let UnitCallTarget::Declaration(selected) = selector.target() else {
            panic!("real direct selector")
        };
        let selected_declaration = &names.declarations()[selected.index()];
        assert_eq!(selected_declaration.id(), selected);
        assert_eq!(selected_declaration.name(), "select");
        assert_eq!(selected_declaration.source_unit(), source_unit);
        let signature = typed
            .signatures()
            .declaration(selected)
            .unwrap()
            .callable()
            .unwrap();
        let [formal] = signature.parameters() else {
            panic!("one declared selector formal")
        };
        assert_eq!(formal.mode(), ParameterMode::Borrow);
        assert_eq!(formal.ty(), boolean);
        assert!(selector.receiver().is_none() && !selector.aborts());
        assert_eq!(selector.result_source(), CallableResultSource::Owned);
        assert_eq!(selector.return_type(), boolean);
        let [mapped] = selector.arguments() else {
            panic!("one actual selector mapping")
        };
        assert_eq!((mapped.argument_index(), mapped.parameter_index()), (0, 0));
        assert_eq!(mapped.mode(), ParameterMode::Borrow);
        assert_eq!(mapped.category(), ExpressionCategory::Place);
        assert_eq!(mapped.parameter_type(), boolean);
        assert!(!mapped.crosses_thread());
        assert_eq!(typed.expression_falls_through(call), Some(true));
        assert_eq!(typed.expression_falls_through(prefix), Some(true));

        with_fixture_checker(&fixture, &parts, false, |checker| {
            assert_eq!(checker.source_unit, source_unit);
            assert_eq!(
                checker.bindings.get(root).unwrap().kind(),
                OwnershipBindingKind::Shared
            );
            let (analyzed, rows) =
                imported_selector_observation::observe(source_id, call, || checker.run());
            let analyzed = analyzed.expect("one actual ordinary checker/planner traversal");
            let published = analyzed
                .direct_call_loan_ends
                .iter()
                .filter(|row| row.loan().call() == call)
                .collect::<Vec<_>>();
            // The completed checker owns the real loan facts from this same
            // traversal; the drop planner returns its separate cleanup rows.
            let loans = checker
                .loans
                .iter()
                .filter(|row| row.call() == call)
                .collect::<Vec<_>>();
            println!(
                "imported-selector rooted={rooted} source={source_id:?}/{source_unit:?} root={root:?} caller-formal={incoming:?} call={call:?} argument={argument:?} descriptor={selector:?} selector-formal={formal:?} prefix={prefix:?} prefix-dispatch={:?} entered={} dispatch={:?} argument-completed={} diagnostics={:?} deferred={:?} actual-loans={loans:?} raw={rows:?} published={published:?}",
                checker.call_dispatch.get(&prefix),
                checker.entered_calls.contains(&call),
                checker.call_dispatch.get(&call),
                checker.completed_arguments.contains(&argument),
                checker.diagnostics,
                analyzed.deferred
            );
            assert!(
                checker.diagnostics.is_empty() && analyzed.deferred.is_empty(),
                "original legal source remains ordinary frontend-admitted"
            );
            assert!(
                checker.entered_calls.contains(&prefix) && checker.entered_calls.contains(&call)
            );
            assert_eq!(checker.call_dispatch.get(&prefix), Some(&true));
            assert_eq!(checker.call_dispatch.get(&call), Some(&true));
            assert!(checker.completed_arguments.contains(&argument));
            assert!(
                !analyzed
                    .drops
                    .iter()
                    .any(|drop| drop.target() == UnitDropTarget::Named(*root)),
                "imported root must not gain owner retirement"
            );
            let [loan] = loans.as_slice() else {
                panic!("UNRESOLVED: expected one actual short selector loan, got {loans:?}");
            };
            assert_eq!(loan.kind(), LoanKind::Shared);
            assert_eq!(loan.argument(), argument);
            assert!(
                matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == *root)
            );
            assert_eq!(loan.begin_span(), root_node.span());
            assert_eq!(loan.parameter_span(), Some(formal.span()));
            // Actual raw tracker rows or their absence; end_span is not an End action.
            let [raw] = rows.as_slice() else {
                panic!("UNRESOLVED: expected one actual raw collector row, got {rows:?}");
            };
            assert_eq!(&raw.loan, *loan);
            assert_eq!(raw.point, UnitDropPoint::CallReturn(call));
            assert_eq!((raw.preceding_drops, raw.preceding_ends), (0, 0));
            println!(
                "imported-selector rooted={rooted} actual cleanup ordinal={} destination_selected={}",
                raw.ordinal, raw.destination_selected
            );
            assert!(
                !analyzed.drops.iter().any(|drop| drop.point() == raw.point),
                "actual selector return introduces no owner drop"
            );
            let [end] = published.as_slice() else {
                panic!("UNRESOLVED: expected one exact published selector row {published:?}");
            };
            assert!(raw.destination_selected);
            assert_eq!(end.loan(), *loan);
            assert_eq!(end.point(), raw.point);
            assert_eq!(
                (end.preceding_drops(), end.preceding_call_loan_ends()),
                (raw.preceding_drops, raw.preceding_ends)
            );
            println!(
                "imported-selector rooted={rooted} actual frontend receipt exists; no Refine or native claim"
            );
        });
    }
}

#[test]
fn imported_boolean_selector_does_not_authorize_non_selector_or_other_slot() {
    // Both remain ordinary legal direct calls. The first use is not the
    // actual If condition; the second mapping has two slots. Other existing
    // legitimate temporary-literal receipts are not rejected by this test.
    for (source, call_text, slot) in [
        (
            "package app\nfun select(x: Boolean): Boolean = x\nfun f(flag: Boolean): Boolean { val chosen = select(flag); return if (chosen) true else false }",
            "select(flag)",
            0,
        ),
        (
            "package app\nfun select(prefix: Boolean, x: Boolean): Boolean = x\nfun f(flag: Boolean): Boolean = if (select(true, flag)) true else false",
            "select(true, flag)",
            1,
        ),
    ] {
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("app/main.ko", source, rooted);
            let parts = fixture.prepublication_parts();
            let source_unit = fixture.source(0);
            let source_id = fixture.parsed[0].source_id();
            let call = UnitExpressionId::new(source_unit, fixture.expression(0, call_text));
            let ast = fixture.parsed[0].ast().expressions();
            let Expression::Call { arguments, .. } = ast.get(call.expression()).unwrap().payload()
            else {
                panic!("one actual control call");
            };
            let argument = UnitExpressionId::new(source_unit, arguments[slot].value);
            let root_node = ast.get(argument.expression()).unwrap();
            assert!(matches!(root_node.payload(), Expression::Name));
            let [reference] = fixture
                .names
                .names()
                .references_at(source_unit, root_node.span())
            else {
                panic!("actual imported operand reference");
            };
            let UnitReferenceTarget::Symbol(root) = reference.target() else {
                panic!("actual imported root");
            };
            let signature = fixture.typed.types().call(call).unwrap();
            let mapped = &signature.arguments()[slot];
            assert_eq!(
                (mapped.argument_index(), mapped.parameter_index()),
                (slot, slot)
            );
            assert_eq!(mapped.mode(), ParameterMode::Borrow);
            with_fixture_checker(&fixture, &parts, false, |checker| {
                let (analyzed, raw) =
                    imported_selector_observation::observe(source_id, call, || checker.run());
                let analyzed = analyzed.expect("ordinary negative control");
                assert!(checker.diagnostics.is_empty() && analyzed.deferred.is_empty());
                assert_eq!(
                    checker.bindings.get(root).unwrap().kind(),
                    OwnershipBindingKind::Shared
                );
                assert_eq!(checker.call_dispatch.get(&call), Some(&true));
                assert!(checker.completed_arguments.contains(&argument));
                let [loan] = checker
                    .loans
                    .iter()
                    .filter(|row| row.call() == call && row.argument() == argument)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual control operand loan");
                };
                assert_eq!(loan.kind(), LoanKind::Shared);
                assert!(
                    matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == *root)
                );
                let point = UnitDropPoint::CallReturn(call);
                assert!(
                    !raw.iter()
                        .any(|row| &row.loan == loan && row.point == point)
                );
                assert!(
                    !analyzed
                        .direct_call_loan_ends
                        .iter()
                        .any(|row| { row.loan() == loan && row.point() == point })
                );
                assert!(
                    !analyzed
                        .drops
                        .iter()
                        .any(|row| row.target() == UnitDropTarget::Named(*root))
                );
            });
        }
    }
}

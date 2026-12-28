//! Actual evidence for the historical legal immediate owned factory callee.
//! Diagnostic only: the current UnsupportedNode is not a feature acceptance.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::{LoweringErrorKind, refine::route_gate_trace, verify::verify_program};
use lang_frontend::{
    ownership_checking::{
        ClosureCaptureMode, UnitClosureCaptureSource, UnitDropTarget, UnitLoweringFacts,
        UnitValueDeliveryKind, UnitValueDeliverySource,
    },
    parser::Expression,
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, ParameterMode, UnitCallTarget,
        UnitConstructionTarget, UnitExpressionId, UnitTypeKind,
    },
};

fn original_source() -> String {
    let old = include_str!("../../refine_closure_tests/callable_control.rs");
    let body = old
        .split_once("fn temporary_factory_callee_without_cleanup_is_rejected() {")
        .expect("historical exact source test")
        .1
        .split_once("let source = r#\"")
        .expect("original raw literal")
        .1
        .split_once("\"#;")
        .expect("closing raw literal")
        .0;
    // The historical try_lower() adds exactly this package prefix.
    format!("package p\n{body}")
}

#[test]
#[ignore = "actual immediate factory callee diagnosis; not native or migration acceptance"]
fn original_temporary_factory_callee_reports_actual_cleanup_and_route() {
    let source = original_source();
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("p/main.ko", &source)
        } else {
            UnitSource::analyze("p/main.ko", &source)
        }
        .expect("historical legal source admits its actual frontend analysis");
        unit.assert_frontend_clean();
        let _ = unit.basic_types();
        let main = unit.declaration("main", SymbolKind::Function);
        let make = unit.declaration("make", SymbolKind::Function);
        let data = unit.declaration("Data", SymbolKind::Classifier);
        let main_span = unit.declaration_span(main);
        let make_span = unit.declaration_span(make);
        assert_eq!(
            unit.sources().source_text(main_span.source_id()),
            Ok(source.as_str())
        );
        let names = unit.names().names().index();
        let source_unit = names.declarations()[main.index()].source_unit();
        assert_eq!(
            names.declarations()[make.index()].source_unit(),
            source_unit
        );
        let ast = unit.parsed().ast().expressions();
        let find = |within: lang_frontend::source::Span, text: &str| {
            let [id] = ast
                .iter()
                .filter(|(_, node)| {
                    let span = node.span();
                    span.source_id() == within.source_id()
                        && span.start() >= within.start()
                        && span.end() <= within.end()
                        && unit.sources().slice(span) == Ok(text)
                })
                .map(|(id, _)| id)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one original source expression {text}");
            };
            UnitExpressionId::new(source_unit, id)
        };
        let invoke = find(main_span, "make(Data(10))(4)");
        let factory = find(main_span, "make(Data(10))");
        let input = find(main_span, "Data(10)");
        let four = find(main_span, "4");
        let formation = find(make_span, "move { n -> n + d.v }");
        // Do not assume that finding source text proves the nested callee relation.
        let Expression::Call {
            callee, arguments, ..
        } = ast.get(invoke.expression()).unwrap().payload()
        else {
            panic!("actual outer Call")
        };
        assert_eq!(*callee, factory.expression());
        let [argument] = arguments.as_slice() else {
            panic!("one outer argument")
        };
        assert_eq!(argument.value, four.expression());
        let Expression::Call { arguments, .. } = ast.get(factory.expression()).unwrap().payload()
        else {
            panic!("actual inner factory Call")
        };
        let [argument] = arguments.as_slice() else {
            panic!("one factory argument")
        };
        assert_eq!(argument.value, input.expression());

        let typed = unit.types();
        let outer = typed.call(invoke).expect("actual outer descriptor");
        let inner = typed
            .call(factory)
            .expect("actual named factory descriptor");
        assert_eq!(outer.target(), UnitCallTarget::FunctionValue);
        assert_eq!(inner.target(), UnitCallTarget::Declaration(make));
        assert!(outer.receiver().is_none() && inner.receiver().is_none());
        assert_eq!(inner.result_source(), CallableResultSource::Owned);
        assert_eq!(
            typed.expression_category(factory),
            Some(ExpressionCategory::Temporary)
        );
        assert_eq!(typed.expression_type(factory), Some(inner.return_type()));
        let int = typed.types().builtin(BuiltinType::Int).unwrap();
        let Some(UnitTypeKind::Function {
            parameters,
            return_type,
            ..
        }) = typed.types().get(inner.return_type())
        else {
            panic!("actual returned callable type")
        };
        let [formal] = parameters.as_slice() else {
            panic!("one actual indirect formal")
        };
        assert_eq!(formal.ty(), int);
        assert_eq!(formal.mode(), ParameterMode::Borrow);
        assert_eq!(*return_type, int);
        let constructor = typed
            .construction(input)
            .expect("actual Data construction descriptor");
        assert_eq!(constructor.target(), UnitConstructionTarget::Nominal(data));
        assert_eq!(
            typed.expression_type(input),
            Some(constructor.result_type())
        );
        assert_eq!(outer.return_type(), int);
        assert_eq!(outer.result_source(), CallableResultSource::Owned);
        assert_eq!(typed.expression_type(four), Some(int));
        let [actual] = inner.arguments() else {
            panic!("one actual factory mapping")
        };
        assert_eq!(actual.argument_index(), 0);
        assert_eq!(actual.parameter_index(), 0);
        assert_eq!(actual.mode(), ParameterMode::Value);
        assert_eq!(actual.category(), ExpressionCategory::Temporary);
        assert_eq!(typed.expression_type(input), Some(actual.parameter_type()));
        let [actual] = outer.arguments() else {
            panic!("one actual indirect argument mapping")
        };
        assert_eq!(actual.argument_index(), 0);
        assert_eq!(actual.parameter_index(), 0);
        assert_eq!(actual.parameter_type(), int);
        assert_eq!(actual.mode(), ParameterMode::Borrow);
        assert_eq!(actual.category(), ExpressionCategory::Temporary);

        let owned = unit.ownership();
        let signature = typed
            .signatures()
            .declaration(make)
            .unwrap()
            .callable()
            .unwrap();
        let [parameter] = signature.parameters() else {
            panic!("one actual factory formal")
        };
        assert_eq!(parameter.name(), Some("d"));
        assert_eq!(parameter.mode(), ParameterMode::Value);
        assert_eq!(signature.return_type(), inner.return_type());
        assert_eq!(typed.expression_type(input), Some(parameter.ty()));
        let captures = owned
            .captures()
            .iter()
            .filter(|row| row.lambda() == formation)
            .collect::<Vec<_>>();
        let [capture] = captures.as_slice() else {
            panic!("one actual captured factory root")
        };
        assert_eq!(
            capture.source(),
            UnitClosureCaptureSource::Symbol(parameter.symbol().unwrap())
        );
        assert_eq!(capture.mode(), ClosureCaptureMode::Owned);
        assert_eq!(capture.ty(), parameter.ty());
        assert_eq!(unit.sources().slice(capture.reference_span()), Ok("d"));
        let delivery = owned
            .value_deliveries()
            .iter()
            .filter(|row| row.call() == factory && row.argument() == input)
            .collect::<Vec<_>>();
        println!("direct-factory-callee rooted={rooted} actual-constructor-delivery={delivery:?}");
        let [delivery] = delivery.as_slice() else {
            panic!("one actual temporary delivery")
        };
        assert_eq!(
            delivery.source(),
            &UnitValueDeliverySource::Temporary(input)
        );
        assert_eq!(delivery.kind(), UnitValueDeliveryKind::Temporary);
        assert_eq!(delivery.span(), ast.get(input.expression()).unwrap().span());
        let drops = owned
            .drops()
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                let span = row.value_origin();
                span.source_id() == main_span.source_id()
                    && span.start() >= main_span.start()
                    && span.end() <= main_span.end()
            })
            .collect::<Vec<_>>();
        let callee_drops = owned
            .drops()
            .iter()
            .enumerate()
            .filter(|(_, row)| row.target() == UnitDropTarget::Temporary(factory))
            .collect::<Vec<_>>();
        println!(
            "direct-factory-callee rooted={rooted} factory={factory:?} invoke={invoke:?} actual-capture={capture:?} callee-origin={:?} computed-receipt={:?} named-receipt={:?} actual-drops={drops:?} actual-callee-drops={callee_drops:?} outer-loans={:?}",
            owned.callable_origin(factory),
            owned.computed_callee_cleanup(invoke),
            owned.named_callable_cleanup(invoke),
            owned.loans_ending_at(invoke).collect::<Vec<_>>()
        );
        println!(
            "direct-factory-callee rooted={rooted} factory-entered={} factory-dispatch={:?} outer-entered={} outer-dispatch={:?} outer-arg-completed={} actual-deferred={:?}",
            owned.call_site_was_entered(factory),
            owned.call_may_dispatch(factory),
            owned.call_site_was_entered(invoke),
            owned.call_may_dispatch(invoke),
            owned.call_argument_completed(four),
            owned.deferred()
        );
        for (_, row) in &callee_drops {
            assert_eq!(
                row.value_origin(),
                ast.get(factory.expression()).unwrap().span()
            );
        }
        // Empty rows are evidence of absence only; no cleanup is manufactured and
        // no loan's end span is treated as an actual retirement action.
        let ((lowered, completed), visited) =
            route_gate_trace::observe_partial(&[main_span], || observe(|| unit.lower_entry(main)));
        println!(
            "direct-factory-callee rooted={rooted} actual-main-stage-visited={visited} actual-completed={completed:?}"
        );
        match lowered {
            Err(error) => {
                println!(
                    "direct-factory-callee rooted={rooted} UNRESOLVED actual-error={error:?} source={:?}",
                    error.span.map(|span| unit.sources().slice(span))
                );
                assert_eq!(
                    error.kind,
                    LoweringErrorKind::UnsupportedNode,
                    "unexpected failure stage"
                );
                let span = error.span.expect("actual source-qualified rejection");
                assert_eq!(span.source_id(), main_span.source_id());
                // Report the *actual* first rejection; the historical test only
                // fixed the kind, not the exact source span or first gate.
                assert!(
                    [main_span, make_span].iter().any(|owner| {
                        span.start() >= owner.start() && span.end() <= owner.end()
                    }),
                    "rejection outside the two authored callables: {span:?}"
                );
            }
            Ok((program, entry)) => {
                verify_program(&program).unwrap();
                crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
                let main = program
                    .module(entry.module())
                    .unwrap()
                    .function(entry)
                    .unwrap();
                assert_eq!(main.origin.span(), main_span);
                let routes = completed
                    .iter()
                    .filter_map(|(route, rows)| {
                        rows.contains(&(main.name.clone(), main_span.start(), main_span.end()))
                            .then_some(*route)
                    })
                    .collect::<Vec<_>>();
                assert!(routes.len() <= 1, "ambiguous actual main route {routes:?}");
                println!(
                    "direct-factory-callee rooted={rooted} actual-SSA-LLVM-verified main-route={routes:?}; no native or migration claim"
                );
            }
        }
    }
}

mod physical;

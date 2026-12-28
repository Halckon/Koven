//! Localize the original named selected Map callback without re-running gates.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::{LoweringErrorKind, refine::route_gate_trace, verify::verify_program};
use lang_frontend::{
    name_resolution::{UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{LoanKind, UnitLoweringFacts},
    parser::{Expression, FunctionBody, FunctionForm, Item, NameMarker, Statement, VariableKind},
    type_checking::{BuiltinType, ParameterMode, UnitExpressionId, UnitStatementId},
};

fn original_source() -> &'static str {
    include_str!("../../../../../lang-cli/tests/native_cli/runtime_constructor.rs")
        .split_once("const PREBOUND_MAP_CHOICE: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0
}

#[test]
#[ignore = "actual qualified CB gate diagnostic, not native acceptance"]
fn original_prebound_map_choice_observes_actual_gate() {
    let source = original_source();
    let mut unobserved = Vec::new();
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("cb-prebound-map.ko", source).unwrap()
        } else {
            UnitSource::analyze("cb-prebound-map.ko", source).unwrap()
        };
        unit.assert_frontend_clean();
        let visit = unit.declaration("visit", SymbolKind::Function);
        let entry = unit.declaration("main", SymbolKind::Function);
        let span = unit.declaration_span(visit);
        let declaration = &unit.names().names().index().declarations()[visit.index()];
        assert_eq!(declaration.id(), visit);
        let source_unit = declaration.source_unit();
        assert_eq!(unit.sources().source_text(span.source_id()), Ok(source));
        let ast = unit.parsed().ast().expressions();
        let within = |actual: lang_frontend::source::Span| {
            actual.source_id() == span.source_id()
                && actual.start() >= span.start()
                && actual.end() <= span.end()
        };
        let reference = |expression: lang_frontend::type_checking::UnitExpressionId| {
            let node = ast.get(expression.expression()).unwrap();
            let [symbol] = unit
                .names()
                .names()
                .references_at(source_unit, node.span())
                .iter()
                .filter_map(|r| match r.target() {
                    UnitReferenceTarget::Symbol(symbol) => Some(*symbol),
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual reference {expression:?}");
            };
            symbol
        };
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(body),
                    ..
                },
            ..
        } = unit
            .parsed()
            .ast()
            .items()
            .get(declaration.root())
            .unwrap()
            .payload()
        else {
            panic!("actual authored visit block");
        };
        let scope = UnitStatementId::new(source_unit, *body);
        let typed = unit.types();
        let owned = unit.ownership();
        assert!(
            owned.deferred().is_empty(),
            "actual deferred {:?}",
            owned.deferred()
        );
        let mut maps = typed
            .map_with_values()
            .iter()
            .filter(|d| {
                d.expression().source_unit() == source_unit
                    && within(ast.get(d.expression().expression()).unwrap().span())
            })
            .collect::<Vec<_>>();
        maps.sort_by_key(|d| ast.get(d.expression().expression()).unwrap().span().start());
        assert_eq!(maps.len(), 3);
        let selected = reference(maps[0].action());
        let table = reference(maps[0].receiver());
        assert_ne!(selected, table);
        let mut observed_spans = vec![span];
        let [(selected_if, condition, arms)] = ast
            .iter()
            .filter_map(|(id, node)| match node.payload() {
                Expression::If {
                    condition,
                    then_branch,
                    else_branch: Some(other),
                    ..
                } if within(node.span())
                    && unit.sources().slice(node.span()) == Ok("if (flag) onLeft else onRight") =>
                {
                    Some((id, *condition, [*then_branch, *other]))
                }
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual selected callback split");
        };
        println!(
            "cb-prebound rooted={rooted} unit={source_unit:?} visit={span:?} selected={selected:?} table={table:?} split={selected_if:?} condition={condition:?} arms={arms:?}"
        );
        // The chosen Name at all three call sites must be the actual
        // authored selected val whose initializer is this exact split.
        let syntax = unit.parsed().ast();
        let Statement::Block { elements } = syntax.statements().get(*body).unwrap().payload()
        else {
            panic!("actual visit body");
        };
        let [marker] = elements
            .iter()
            .filter_map(|statement| {
                let Statement::LocalVariable { declaration } =
                    syntax.statements().get(*statement).ok()?.payload()
                else {
                    return None;
                };
                let Item::Variable {
                    name: NameMarker::Present(marker),
                    kind: VariableKind::Val,
                    initializer,
                    ..
                } = syntax.items().get(*declaration).ok()?.payload()
                else {
                    return None;
                };
                (*initializer == selected_if && unit.sources().slice(*marker) == Ok("selected"))
                    .then_some(*marker)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual selected val initializer");
        };
        let resolution = unit.names().names().source_units()[source_unit.index()].resolution();
        let [symbol] = resolution
            .symbols()
            .iter()
            .filter(|row| {
                row.span() == marker
                    && row.name() == "selected"
                    && row.kind() == SymbolKind::Variable
                    && !row.is_synthetic()
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual selected declaration symbol");
        };
        assert_eq!(selected, UnitSymbolId::new(source_unit, symbol.id()));
        let signature = typed
            .signatures()
            .declaration(visit)
            .unwrap()
            .callable()
            .unwrap();
        let [_, _, _, flag] = signature.parameters() else {
            panic!("actual visit formals");
        };
        assert_eq!(flag.name(), Some("flag"));
        assert_eq!(flag.mode(), ParameterMode::Borrow);
        let boolean = typed.types().builtin(BuiltinType::Boolean).unwrap();
        assert_eq!(flag.ty(), boolean);
        let condition = UnitExpressionId::new(source_unit, condition);
        assert_eq!(typed.expression_type(condition), Some(boolean));
        assert_eq!(reference(condition), flag.symbol().unwrap());
        assert_eq!(
            unit.sources()
                .slice(ast.get(condition.expression()).unwrap().span()),
            Ok("flag")
        );
        let arm_symbols = arms.map(|arm| {
            // Original unbraced if arms are expression statements, not
            // brace-delimited ControlBody wrappers.
            let Statement::Expression { expression } =
                syntax.statements().get(arm).unwrap().payload()
            else {
                panic!("actual selected unbraced branch tail");
            };
            assert!(matches!(
                ast.get(*expression).unwrap().payload(),
                Expression::Name
            ));
            reference(UnitExpressionId::new(source_unit, *expression))
        });
        assert_ne!(arm_symbols[0], arm_symbols[1]);
        let captures = owned
            .captures()
            .iter()
            .filter(|row| row.lambda().source_unit() == source_unit && within(row.reference_span()))
            .collect::<Vec<_>>();
        println!(
            "cb-prebound rooted={rooted} arms={arm_symbols:?} scope={scope:?} captures={captures:?} retained={:?} conditional={:?}",
            owned.retained_alias_cleanup(scope),
            owned.conditional_alias_cleanup(scope)
        );
        for (ordinal, descriptor) in maps.iter().enumerate() {
            let call = descriptor.expression();
            let action = descriptor.action();
            let receiver = descriptor.receiver();
            assert_eq!(reference(action), selected);
            assert_eq!(reference(receiver), table);
            assert_eq!(action.source_unit(), source_unit);
            assert!(matches!(
                ast.get(action.expression()).unwrap().payload(),
                Expression::Name
            ));
            let actual = ast.get(call.expression()).unwrap().span();
            let action_span = ast.get(action.expression()).unwrap().span();
            let key_span = ast.get(descriptor.key().expression()).unwrap().span();
            assert_eq!(
                unit.sources().slice(actual).unwrap(),
                format!("table.withValue({ordinal}, selected)")
            );
            assert_eq!(unit.sources().slice(action_span), Ok("selected"));
            assert_eq!(unit.sources().slice(key_span).unwrap(), ordinal.to_string());
            let loans = owned.loans_ending_at(call).collect::<Vec<_>>();
            let action_loans = loans
                .iter()
                .copied()
                .filter(|row| row.argument() == action)
                .collect::<Vec<_>>();
            assert!(
                action_loans.len() <= 1,
                "one-or-absent actual callback loan {loans:?}"
            );
            if let Some(action_loan) = action_loans.first() {
                assert_eq!(action_loan.call(), call);
                assert_eq!(action_loan.kind(), LoanKind::Shared);
            }
            observed_spans.push(actual);
            println!(
                "cb-prebound rooted={rooted} call={call:?} span={actual:?} action={action:?}/{action_span:?} checked-loans={loans:?} action-loans={action_loans:?} actual-origin={:?} map-choice={:?}",
                owned.callable_origin(action),
                owned.map_callback_choice(call)
            );
        }
        let ((lowered, completed), observed) =
            route_gate_trace::observe_partial(&observed_spans, || {
                observe(|| unit.lower_entry(entry))
            });
        println!("cb-prebound rooted={rooted} actual-completed={completed:?}");
        if !observed {
            unobserved.push(format!(
                "rooted={rooted}: no authentic visit-entry or Map callback stage observed"
            ));
        }
        match lowered {
            Err(error) => {
                assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode, "{error:?}");
                let rejected = error.span.expect("actual rejected source span");
                assert_eq!(rejected.source_id(), span.source_id());
                println!(
                    "cb-prebound rooted={rooted} actual-rejection={error:?} source={:?}",
                    unit.sources().slice(rejected)
                );
            }
            Ok((program, actual_entry)) => {
                verify_program(&program).unwrap();
                crate::llvm::render_verified_program_with_entry(&program, actual_entry).unwrap();
                println!(
                    "cb-prebound rooted={rooted} actual-ssa-llvm-verified entry={actual_entry:?}"
                );
            }
        }
    }
    assert!(
        unobserved.is_empty(),
        "actual first-gate diagnosis incomplete: {unobserved:#?}"
    );
}

mod physical;

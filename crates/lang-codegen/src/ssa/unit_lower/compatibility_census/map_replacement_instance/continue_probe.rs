//! Exact historical Continue, Return and reverse Break witnesses.
//! All must verify their bounded ordinary Refine routes, without retiring the
//! general dynamic-instance Single oracle.
use super::{
    LoanKind, SymbolKind, UnitClosureCaptureSource, UnitSource, observe,
    original_source_for_component,
};
use crate::ssa::{model::Origin, verify::verify_program};
use lang_frontend::{
    name_resolution::{UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, UnitDropPoint, UnitDropTarget,
        UnitIterationCleanupAction, UnitIterationExitKind, UnitIterationSourceAccess,
    },
    parser::{Expression, Item, NameMarker, Statement},
    type_checking::{UnitExpressionId, UnitStatementId},
};

#[test]
fn original_map_replacement_continue_reports_actual_instance_boundary() {
    observe_value_transfer("value", "continue");
}

#[test]
fn original_map_replacement_return_reports_actual_instance_boundary() {
    observe_value_transfer("value", "return");
}

#[test]
fn original_map_replacement_reverse_continue_reports_actual_instance_boundary() {
    observe_value_transfer("key", "continue");
}

#[test]
fn original_map_replacement_reverse_return_reports_actual_instance_boundary() {
    observe_value_transfer("key", "return");
}

#[test]
fn original_map_replacement_reverse_break_reports_actual_instance_boundary() {
    observe_value_transfer("key", "break");
}

fn observe_value_transfer(component: &str, transfer: &str) {
    let returns = transfer == "return";
    let breaks = transfer == "break";
    let finishes = returns || breaks;
    let reverse = component == "key";
    let source = original_source_for_component(component, transfer);
    let mut observed = 0;
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("safety-rebuild.ko", &source)
        } else {
            UnitSource::analyze("safety-rebuild.ko", &source)
        }
        .expect("the exact original replacement source is legal in the Unit FE matrix");
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(source.as_str())
        );
        let owned = unit.ownership();
        let ast = unit.parsed().ast();
        let [plan] = owned.map_iterations() else {
            panic!("one actual Map provider")
        };
        assert_eq!(plan.source_access(), UnitIterationSourceAccess::Shared);
        let statement = plan.descriptor().statement();
        let [key, value] = plan.bindings().each_ref().map(|binding| binding.symbol());
        let span = |id: UnitExpressionId| ast.expressions().get(id.expression()).unwrap().span();
        let expression = |text: &str| {
            let ids: Vec<_> = ast
                .expressions()
                .iter()
                .filter_map(|(id, node)| {
                    (unit.sources().slice(node.span()) == Ok(text))
                        .then_some(UnitExpressionId::new(statement.source_unit(), id))
                })
                .collect();
            let [id] = ids.as_slice() else {
                panic!("one authored expression: {text}")
            };
            *id
        };
        let (old, new, old_root, new_root) = if reverse {
            (
                expression("{ read(value) }"),
                expression("{ read(key) }"),
                value,
                key,
            )
        } else {
            (
                expression("{ read(key) }"),
                expression("{ read(value) }"),
                key,
                value,
            )
        };
        for (lambda, root) in [(old, old_root), (new, new_root)] {
            let rows: Vec<_> = owned
                .captures()
                .iter()
                .filter(|row| row.lambda() == lambda)
                .collect();
            let [row] = rows.as_slice() else {
                panic!("one source-qualified capture")
            };
            assert_eq!(row.source(), UnitClosureCaptureSource::Symbol(root));
            assert_eq!(row.borrow_kind(), Some(LoanKind::Shared));
            assert_eq!(row.mode(), ClosureCaptureMode::Shared);
            assert_eq!(row.effect(), ClosureCaptureEffect::Borrow);
        }
        assert_ne!(old, new);
        assert_ne!(key, value);
        let jump = expression(transfer);
        let kind = if returns {
            let Expression::Return { value: None, .. } =
                ast.expressions().get(jump.expression()).unwrap().payload()
            else {
                panic!("actual bare Return")
            };
            assert_eq!(unit.types().expression_falls_through(jump), Some(false));
            UnitIterationExitKind::Return(jump)
        } else if breaks {
            assert!(matches!(
                ast.expressions().get(jump.expression()).unwrap().payload(),
                Expression::Break { .. }
            ));
            assert_eq!(unit.types().expression_falls_through(jump), Some(false));
            UnitIterationExitKind::Break(jump)
        } else {
            UnitIterationExitKind::Continue(jump)
        };
        let [exit] = plan
            .exits()
            .iter()
            .filter(|exit| exit.kind() == kind)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one real authored transfer receipt")
        };
        assert_eq!(exit.point(), UnitDropPoint::ControlTransfer(jump));
        let declarations: Vec<_> = ast
            .statements()
            .iter()
            .filter_map(|(id, node)| {
                unit.sources()
                    .slice(node.span())
                    .ok()
                    .filter(|text| text.starts_with("var saved:"))
                    .map(|_| UnitStatementId::new(statement.source_unit(), id))
            })
            .collect();
        let [declaration] = declarations.as_slice() else {
            panic!("one saved declaration")
        };
        // Authenticate the local independently from ownership/drop facts: the
        // actual parsed declaration marker and authored call reference agree.
        let Statement::LocalVariable { declaration: item } = ast
            .statements()
            .get(declaration.statement())
            .unwrap()
            .payload()
        else {
            panic!("authored local variable")
        };
        let Item::Variable {
            name: NameMarker::Present(marker),
            ..
        } = ast.items().get(*item).unwrap().payload()
        else {
            panic!("authored saved local marker")
        };
        let names = unit.names().names();
        let resolution = names.source_units()[statement.source_unit().index()].resolution();
        let symbols: Vec<_> = resolution
            .symbols()
            .iter()
            .filter(|symbol| {
                symbol.span() == *marker
                    && symbol.name() == "saved"
                    && symbol.kind() == SymbolKind::Variable
                    && !symbol.is_synthetic()
            })
            .collect();
        let [symbol] = symbols.as_slice() else {
            panic!("one actual saved declaration symbol")
        };
        let saved_symbol = UnitSymbolId::new(statement.source_unit(), symbol.id());
        let call = expression("saved()");
        let Expression::Call { callee, .. } =
            ast.expressions().get(call.expression()).unwrap().payload()
        else {
            panic!("actual saved invocation")
        };
        let callee_span = ast.expressions().get(*callee).unwrap().span();
        let refs: Vec<_> = names
            .references()
            .iter()
            .filter(|reference| reference.span() == callee_span)
            .collect();
        let [reference] = refs.as_slice() else {
            panic!("one actual callee reference")
        };
        assert_eq!(
            reference.target(),
            &UnitReferenceTarget::Symbol(saved_symbol)
        );
        let old_point = UnitDropPoint::AfterStatement(*declaration);
        let call_point = UnitDropPoint::CallReturn(call);
        let saved: Vec<_> = owned
            .drops()
            .iter()
            .filter_map(|drop| {
                if drop.point() == old_point
                    && let UnitDropTarget::Named(symbol) = drop.target()
                {
                    Some(symbol)
                } else {
                    None
                }
            })
            .collect();
        let [saved] = saved.as_slice() else {
            panic!("one retired old slot")
        };
        assert_eq!(
            *saved, saved_symbol,
            "drop must retire the authored saved symbol"
        );
        let points: Vec<_> = owned
            .drops()
            .iter()
            .filter(|drop| drop.target() == UnitDropTarget::Named(*saved))
            .map(|drop| drop.point())
            .collect();
        assert_eq!(points.len(), 3);
        for point in [old_point, exit.point(), call_point] {
            assert_eq!(points.iter().filter(|&&actual| actual == point).count(), 1);
        }
        let actions = exit.actions();
        let relevant: Vec<_> = actions
            .iter()
            .filter_map(|action| match action {
                UnitIterationCleanupAction::EndCaptureLoan { closure, source }
                    if *closure == new =>
                {
                    assert_eq!(*source, UnitClosureCaptureSource::Symbol(new_root));
                    Some("new capture")
                }
                UnitIterationCleanupAction::Drop(drop)
                    if drop.target() == UnitDropTarget::Named(*saved)
                        && drop.point() == exit.point() =>
                {
                    Some("new environment")
                }
                UnitIterationCleanupAction::EndBinding {
                    symbol,
                    statement: provider,
                } if *provider == statement && *symbol == value => Some("value"),
                UnitIterationCleanupAction::EndBinding {
                    symbol,
                    statement: provider,
                } if *provider == statement && *symbol == key => Some("key"),
                UnitIterationCleanupAction::EndCaptureLoan { closure, .. } if *closure == old => {
                    panic!("old retired generation must not end again")
                }
                UnitIterationCleanupAction::FinishProvider(provider)
                    if *provider == statement && finishes =>
                {
                    Some("finish provider")
                }
                UnitIterationCleanupAction::EndSource(provider)
                    if *provider == statement && finishes =>
                {
                    Some("source")
                }
                UnitIterationCleanupAction::FinishProvider(provider)
                | UnitIterationCleanupAction::EndSource(provider)
                | UnitIterationCleanupAction::EndElement(provider)
                    if *provider == statement =>
                {
                    panic!("Continue retains provider; Map uses component ends")
                }
                _ => None,
            })
            .collect();
        if finishes {
            assert_eq!(
                relevant,
                [
                    "new capture",
                    "new environment",
                    "value",
                    "key",
                    "finish provider",
                    "source"
                ]
            );
        } else {
            assert_eq!(relevant, ["new capture", "new environment", "value", "key"]);
        }
        println!(
            "map {component}/{transfer} FE rooted={rooted} exit={exit:?} old={old:?}/{old_root:?} new={new:?}/{new_root:?} points={points:?}"
        );

        let declaration = unit.declaration("run", SymbolKind::Function);
        let (result, routes) = observe(|| unit.lower_entry(declaration));
        match result {
            Err(error) => {
                println!(
                    "map {component}/{transfer} rooted={rooted} lowering-rejected kind={:?} span={:?} partial={routes:?}; route=unavailable physical-exits=unavailable dynamic-instance=unproven",
                    error.kind, error.span
                );
                panic!("authenticated {component}/{transfer} route must lower: {error:?}");
            }
            Ok((program, entry)) => {
                verify_program(&program).expect("ordinary Unit must verify");
                crate::llvm::render_verified_program(&program).expect("verified ordinary LLVM");
                let module = program.module(entry.module()).unwrap();
                let function = module.function(entry).unwrap();
                assert_eq!(
                    function.origin,
                    Origin::Source(unit.declaration_span(declaration))
                );
                let origin = function.origin.span();
                let key = (function.name.clone(), origin.start(), origin.end());
                let actual: Vec<_> = routes
                    .iter()
                    .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                    .collect();
                println!(
                    "map {component}/{transfer} rooted={rooted} verified route={actual:?} dynamic-instance=unproven"
                );
                assert_eq!(actual, ["refine"], "actual ordinary route must migrate");
                if breaks {
                    assert!(reverse, "forward Break retains its original strict test");
                    use lang_frontend::{
                        ownership_checking::OwnershipBindingKind,
                        type_checking::{BuiltinType, ParameterMode},
                    };
                    let signature = unit
                        .types()
                        .signatures()
                        .declaration(declaration)
                        .unwrap()
                        .callable()
                        .unwrap();
                    let [_, flag] = signature.parameters() else {
                        panic!("original two formals")
                    };
                    let flag_symbol = flag.symbol().expect("actual flag symbol");
                    let boolean = unit.types().types().builtin(BuiltinType::Boolean).unwrap();
                    assert_eq!(flag.ty(), boolean);
                    assert_eq!(flag.mode(), ParameterMode::Borrow);
                    assert_eq!(
                        owned.binding_kind(flag_symbol),
                        Some(OwnershipBindingKind::Shared)
                    );
                    let selector = expression("if (flag) { break }");
                    let Expression::If { condition, .. } = ast
                        .expressions()
                        .get(selector.expression())
                        .unwrap()
                        .payload()
                    else {
                        panic!("authored Break conditional")
                    };
                    let condition_node = ast.expressions().get(*condition).unwrap();
                    let condition_span = condition_node.span();
                    assert!(matches!(condition_node.payload(), Expression::Name));
                    assert_eq!(unit.sources().slice(condition_span), Ok("flag"));
                    let [reference] =
                        names.references_at(flag_symbol.source_unit(), condition_span)
                    else {
                        panic!("actual flag reference")
                    };
                    assert_eq!(
                        reference.target(),
                        &UnitReferenceTarget::Symbol(flag_symbol)
                    );
                    assert_eq!(
                        unit.types().expression_type(UnitExpressionId::new(
                            flag_symbol.source_unit(),
                            *condition
                        )),
                        Some(boolean)
                    );
                    super::physical_rebind::assert_reverse_break_replacement(
                        module,
                        function,
                        [span(old), span(new)],
                        span(selector),
                        condition_span,
                    );
                } else if reverse && returns {
                    super::physical_rebind::assert_reverse_return_replacement(
                        module,
                        function,
                        [span(old), span(new)],
                        span(jump),
                    );
                } else if reverse {
                    super::physical_rebind::assert_reverse_continue_replacement(
                        module,
                        function,
                        [span(old), span(new)],
                    );
                } else if returns {
                    super::physical_rebind::assert_return_replacement(
                        module,
                        function,
                        [span(old), span(new)],
                        span(jump),
                    );
                } else {
                    super::physical_rebind::assert_continue_replacement(
                        module,
                        function,
                        [span(old), span(new)],
                    );
                }
            }
        }
        observed += 1;
    }
    assert_eq!(
        observed, 2,
        "both layouts observed; bounded transfers verified; dynamic-instance remains unproven"
    );
}

/// A prior real use changes the old retirement point. Neither control
/// transfer can make that different lifetime appear to end at declaration.
#[test]
fn map_continue_rebind_with_prior_callable_use_is_not_the_retired_slot() {
    assert_prior_use_outside_retired_slot("value", "continue");
}

#[test]
fn map_return_rebind_with_prior_callable_use_is_not_the_retired_slot() {
    assert_prior_use_outside_retired_slot("value", "return");
}

#[test]
fn map_reverse_continue_rebind_with_prior_callable_use_is_not_the_retired_slot() {
    assert_prior_use_outside_retired_slot("key", "continue");
}

#[test]
fn map_reverse_return_rebind_with_prior_callable_use_is_not_the_retired_slot() {
    assert_prior_use_outside_retired_slot("key", "return");
}

#[test]
fn map_reverse_break_rebind_with_prior_callable_use_is_not_the_retired_slot() {
    assert_prior_use_outside_retired_slot("key", "break");
}

fn assert_prior_use_outside_retired_slot(component: &str, transfer: &str) {
    use crate::ssa::lowering_support::LoweringErrorKind;
    let original = original_source_for_component(component, transfer);
    assert_eq!(original.matches("}; saved = (").count(), 1);
    let source = original.replacen("}; saved = (", "}; saved(); saved = (", 1);
    for rooted in [false, true] {
        let name = if component == "value" {
            format!("map-{transfer}-prior-use.ko")
        } else {
            format!("map-reverse-{transfer}-prior-use.ko")
        };
        let unit = if rooted {
            UnitSource::analyze_rooted(&name, &source)
        } else {
            UnitSource::analyze(&name, &source)
        }
        .expect("prior callable use is legal in frontend");
        unit.assert_frontend_clean();
        let owned = unit.ownership();
        let [plan] = owned.map_iterations() else {
            panic!("one actual Map provider")
        };
        let scope = plan.descriptor().statement().source_unit();
        let ast = unit.parsed().ast();
        let provider = ast
            .statements()
            .get(plan.descriptor().statement().statement())
            .unwrap();
        let Statement::For { body, .. } = provider.payload() else {
            panic!("actual for")
        };
        let Statement::Block { elements } = ast.statements().get(*body).unwrap().payload() else {
            panic!("actual body")
        };
        let [declaration, prior, _, _, _] = elements.as_slice() else {
            panic!("only prior use added")
        };
        let Statement::Expression { expression: prior } =
            ast.statements().get(*prior).unwrap().payload()
        else {
            panic!("actual prior invocation")
        };
        let Expression::Call { callee, .. } = ast.expressions().get(*prior).unwrap().payload()
        else {
            panic!("prior call")
        };
        let callee_span = ast.expressions().get(*callee).unwrap().span();
        let refs: Vec<_> = unit
            .names()
            .names()
            .references()
            .iter()
            .filter(|reference| reference.span() == callee_span)
            .collect();
        let [reference] = refs.as_slice() else {
            panic!("one actual prior callee")
        };
        let UnitReferenceTarget::Symbol(saved) = reference.target() else {
            panic!("saved symbol")
        };
        let original_point =
            UnitDropPoint::AfterStatement(UnitStatementId::new(scope, *declaration));
        let prior_point = UnitDropPoint::CallReturn(UnitExpressionId::new(scope, *prior));
        let named = |point| {
            owned
                .drops()
                .iter()
                .filter(|drop| {
                    drop.point() == point && drop.target() == UnitDropTarget::Named(*saved)
                })
                .count()
        };
        assert_eq!(named(original_point), 0);
        assert_eq!(named(prior_point), 1);
        let caller = unit.declaration("run", SymbolKind::Function);
        let (result, routes) = observe(|| unit.lower_entry(caller));
        match result {
            Err(error) => assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode, "{error:?}"),
            Ok((program, entry)) => {
                verify_program(&program).unwrap();
                crate::llvm::render_verified_program(&program).unwrap();
                let function = program
                    .module(entry.module())
                    .unwrap()
                    .function(entry)
                    .unwrap();
                let span = function.origin.span();
                let key = (function.name.clone(), span.start(), span.end());
                assert!(
                    !routes
                        .get("refine")
                        .is_some_and(|entries| entries.contains(&key)),
                    "prior-use {component}/{transfer} must not gain the bounded Refine route"
                );
            }
        }
    }
}

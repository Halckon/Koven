//! Ordinary-route diagnosis of one historical dynamic Map replacement witness.
use super::{UnitSource, observe};
use crate::{
    native_tests::boxed_enum_tests::unit_source::SourceRejectionKind,
    ssa::{model::Origin, verify::verify_program},
};
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{LoanKind, UnitClosureCaptureSource},
};

fn original_source() -> String {
    original_source_for("break")
}

fn original_source_for(transfer: &str) -> String {
    original_source_for_component("value", transfer)
}

fn original_source_for_component(component: &str, transfer: &str) -> String {
    let previous = match component {
        "key" => "value",
        "value" => "key",
        _ => panic!("original component"),
    };
    assert!(matches!(transfer, "break" | "continue" | "return"));
    // Consume the actual shared legacy source generator and prelude, not an
    // altered read/print program or a new cleanup-order fixture.
    let support = include_str!("../../../../../lang-frontend/tests/support/closure_safety.rs");
    let prelude = support
        .split_once("const PRELUDE: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    let generator =
        include_str!("../../../../../lang-frontend/tests/support/map_replacement_shared.rs");
    let template = generator
        .split_once("pub(super) fn replacement_body(")
        .unwrap()
        .1
        .split_once("format!(\n        \"")
        .unwrap()
        .1
        .split_once("\"\n")
        .unwrap()
        .0;
    let body = template
        .replace("{previous}", previous)
        .replace("{component}", component)
        .replace("{transfer}", transfer)
        .replace("{{", "{")
        .replace("}}", "}");
    assert_eq!(
        body,
        format!(
            "fun run(source: Map<String,String>, flag: Boolean): Unit {{ for ((key,value) in source) {{ var saved: () -> Unit = {{ read({previous}) }}; saved = ({{ read({component}) }}); if (flag) {{ {transfer} }}; saved() }} }}"
        )
    );
    format!("{prelude}{body}\n")
}

fn authored_flag_condition(
    unit: &UnitSource,
    entry: lang_frontend::name_resolution::DeclarationId,
    transfer: &str,
) -> (lang_frontend::source::Span, lang_frontend::source::Span) {
    // Resolve the authored if-condition against the actual second formal,
    // rather than using whichever Boolean happens to select a cleanup edge.
    use lang_frontend::{
        name_resolution::UnitReferenceTarget,
        ownership_checking::OwnershipBindingKind,
        parser::Expression,
        type_checking::{BuiltinType, ParameterMode, UnitExpressionId},
    };
    let origin = Origin::Source(unit.declaration_span(entry));
    let owned = unit.ownership();
    let signature = unit
        .types()
        .signatures()
        .declaration(entry)
        .unwrap()
        .callable()
        .unwrap();
    let [_, flag] = signature.parameters() else {
        panic!("the two original formals");
    };
    let flag_symbol = flag.symbol().expect("the source flag formal");
    assert_eq!(
        flag_symbol.source_unit(),
        unit.names().names().index().declarations()[entry.index()].source_unit()
    );
    let boolean = unit.types().types().builtin(BuiltinType::Boolean).unwrap();
    assert_eq!(flag.ty(), boolean);
    assert_eq!(flag.mode(), ParameterMode::Borrow);
    assert_eq!(
        owned.binding_kind(flag_symbol),
        Some(OwnershipBindingKind::Shared)
    );
    let ast = unit.parsed().ast().expressions();
    let [(if_span, condition)] = ast
        .iter()
        .filter_map(|(_, node)| match node.payload() {
            Expression::If { condition, .. }
                if node.span().source_id() == origin.span().source_id()
                    && node.span().start() >= origin.span().start()
                    && node.span().end() <= origin.span().end() =>
            {
                Some((node.span(), *condition))
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored if-condition");
    };
    let node = ast.get(condition).unwrap();
    let condition_span = node.span();
    assert_eq!(
        unit.sources().slice(if_span).unwrap(),
        format!("if (flag) {{ {transfer} }}")
    );
    assert!(matches!(node.payload(), Expression::Name));
    assert_eq!(unit.sources().slice(condition_span), Ok("flag"));
    let [reference] = unit
        .names()
        .names()
        .references_at(flag_symbol.source_unit(), condition_span)
    else {
        panic!("one actual flag reference");
    };
    assert_eq!(
        reference.target(),
        &UnitReferenceTarget::Symbol(flag_symbol)
    );
    assert_eq!(
        unit.types()
            .expression_type(UnitExpressionId::new(flag_symbol.source_unit(), condition)),
        Some(boolean)
    );
    (if_span, condition_span)
}

#[test]
fn original_map_replacement_break_reports_actual_instance_boundary() {
    let text = original_source();
    for (layout, analyzed) in [
        ("memory", UnitSource::analyze("safety-rebuild.ko", &text)),
        (
            "rooted",
            UnitSource::analyze_rooted("safety-rebuild.ko", &text),
        ),
    ] {
        let unit = match analyzed {
            Ok(unit) => unit,
            Err(error) => {
                match error.kind {
                    SourceRejectionKind::Diagnostics => println!(
                        "map-replacement-instance\t{layout}\tfrontend-rejected\t{:?}\troute=unavailable\tdynamic-instance=unavailable",
                        error.report.diagnostics
                    ),
                    SourceRejectionKind::IncompleteBasicOwnership(recovery) => {
                        println!(
                            "map-replacement-instance\t{layout}\townership-deferred\t{:?}\tmap-iterations={:?}\troute=unavailable\tdynamic-instance=unavailable",
                            recovery.owned.deferred(),
                            recovery.owned.map_iterations()
                        );
                    }
                }
                panic!("original legal Map replacement must admit ordinary Unit frontend");
            }
        };
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(text.as_str())
        );
        let owned = unit.ownership();
        let span_of = |id: lang_frontend::type_checking::UnitExpressionId| {
            unit.parsed()
                .ast()
                .expressions()
                .get(id.expression())
                .unwrap()
                .span()
        };
        let [old, new] = ["key", "value"].map(|component| {
            let matches = owned
                .captures()
                .iter()
                .filter(|capture| unit.sources().slice(capture.reference_span()) == Ok(component))
                .collect::<Vec<_>>();
            let [capture] = matches.as_slice() else {
                panic!("unique original capture {component}: {matches:?}");
            };
            assert_eq!(capture.borrow_kind(), Some(LoanKind::Shared));
            let UnitClosureCaptureSource::Symbol(symbol) = capture.source() else {
                panic!("actual captured loop binding");
            };
            assert_eq!(capture.lambda().source_unit(), symbol.source_unit());
            assert_eq!(
                unit.sources().slice(span_of(capture.lambda())).unwrap(),
                format!("{{ read({component}) }}")
            );
            (capture.lambda(), symbol)
        });
        assert_ne!(old.0, new.0);
        assert_ne!(old.1, new.1);
        println!(
            "map-replacement-source\t{layout}\told={old:?}\tnew={new:?}\tcaptures={:?}",
            owned.captures()
        );
        println!(
            "map-replacement-iteration\t{layout}\t{:?}",
            owned.map_iterations()
        );
        let [iteration] = owned.map_iterations() else {
            panic!(
                "one original Map provider: {:?}; deferred={:?}",
                owned.map_iterations(),
                owned.deferred()
            );
        };
        assert_eq!(
            iteration.bindings().map(|binding| binding.symbol()),
            [old.1, new.1]
        );
        println!("map-replacement-deferred\t{layout}\t{:?}", owned.deferred());
        let entry = unit.declaration("run", SymbolKind::Function);
        let origin = Origin::Source(unit.declaration_span(entry));
        let condition = authored_flag_condition(&unit, entry, "break");

        let (lowered, routes) = observe(|| unit.lower_entry(entry));
        let (program, function_id) = match lowered {
            Ok(value) => value,
            Err(error) => {
                println!(
                    "map-replacement-instance\t{layout}\tlowering-rejected\t{:?}\tspan={:?}\tpartial-routes={routes:?}\tdynamic-instance=unavailable",
                    error.kind, error.span
                );
                panic!("original Map replacement must lower through ordinary Unit");
            }
        };
        verify_program(&program).expect("actual ordinary Unit program must verify");
        let module = program.module(function_id.module()).unwrap();
        let function = module.function(function_id).unwrap();
        assert_eq!(function.origin, origin);
        assert_eq!(
            module
                .functions
                .iter()
                .filter(|f| f.origin == origin)
                .count(),
            1
        );
        let span = origin.span();
        let key = (function.name.clone(), span.start(), span.end());
        let completed: Vec<_> = routes
            .iter()
            .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
            .collect();
        let route = match completed.as_slice() {
            [] => "unclassified",
            [route] => *route,
            _ => panic!("conflicting actual entry route evidence: {completed:?}"),
        };
        assert_eq!(route, "refine", "actual unchanged Map replacement route");
        crate::llvm::render_verified_program(&program).expect("actual Refine LLVM");
        physical_rebind::assert_replacement(
            module,
            function,
            [span_of(old.0), span_of(new.0)],
            physical_rebind::Transfer::Break,
            false,
            condition,
        );
        println!(
            "map-replacement-instance\t{layout}\t{route}\t{function_id:?}\t{span:?}\tdynamic-instance=unproven"
        );
        // Actual local typed model, no forced traversal or reconstructed old slot ID.
        // Print types and identity of the entry and source-associated generated
        // functions; distinguish an absent closure construct from an unobserved route.
        for emitted in module.functions.iter().filter(|f| {
            let source = f.origin.span();
            source.source_id() == span.source_id()
                && source.start() >= span.start()
                && source.end() <= span.end()
        }) {
            println!(
                "map-replacement-function\t{}\t{:?}\tentry={:?}",
                emitted.name,
                emitted.origin,
                emitted.entry_block()
            );
            let report_entity = |id| {
                let data = emitted.entity(id);
                let kind = data.and_then(|data| {
                    let ty = data.ty.semantic_type();
                    program.module(ty.module())?.types.get(ty.index())
                });
                println!("map-replacement-entity\t{id:?}\tdata={data:?}\tkind={kind:?}");
            };
            for block in &emitted.blocks {
                println!("map-replacement-block\t{block:?}");
                for &parameter in &block.parameters {
                    report_entity(parameter);
                }
            }
            for instruction in &emitted.instructions {
                println!("map-replacement-inst\t{instruction:?}");
                for &result in &instruction.results {
                    report_entity(result);
                }
            }
        }
        // The actual physical SSA witness is restricted to this original key-to-value
        // Break case. The historical Single dynamic address oracle and other five
        // cases are retained independently.
    }
}

mod admission_controls;
mod continue_probe;
mod physical_rebind;

/// A directly used old environment cannot be retired at its declaration.
/// The new bounded fresh-slot authorization must not claim this different
/// reference/cleanup contract.
#[test]
fn map_rebind_with_prior_callable_use_is_not_the_bounded_retired_slot() {
    use lang_frontend::{
        ownership_checking::{UnitDropPoint, UnitDropTarget},
        parser::Statement,
        type_checking::{UnitCallTarget, UnitExpressionId, UnitStatementId},
    };
    let source = original_source().replacen("}; saved = (", "}; saved(); saved = (", 1);
    assert_ne!(source, original_source());
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("safety-rebuild-prior-use.ko", &source)
        } else {
            UnitSource::analyze("safety-rebuild-prior-use.ko", &source)
        }
        .expect("the prior callable use is an ordinary legal source");
        unit.assert_frontend_clean();
        let owned = unit.ownership();
        let typed = unit.types();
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
            panic!("actual Map for")
        };
        let Statement::Block { elements } = ast.statements().get(*body).unwrap().payload() else {
            panic!("actual loop body")
        };
        let [declaration, prior, _, _, terminal] = elements.as_slice() else {
            panic!("additional direct use only")
        };
        let original = UnitDropPoint::AfterStatement(UnitStatementId::new(scope, *declaration));
        let mut calls = Vec::new();
        for statement in [prior, terminal] {
            let Statement::Expression { expression } =
                ast.statements().get(*statement).unwrap().payload()
            else {
                panic!("actual direct invocation")
            };
            let call = UnitExpressionId::new(scope, *expression);
            assert_eq!(
                typed.call(call).unwrap().target(),
                UnitCallTarget::FunctionValue
            );
            calls.push(call);
        }
        assert_ne!(calls[0], calls[1]);
        let prior_drop = UnitDropPoint::CallReturn(calls[0]);
        let saved: Vec<_> = owned
            .drops()
            .iter()
            .filter_map(|drop| {
                if drop.point() == prior_drop
                    && let UnitDropTarget::Named(symbol) = drop.target()
                {
                    Some(symbol)
                } else {
                    None
                }
            })
            .collect();
        let [saved] = saved.as_slice() else {
            panic!("old environment actually retires after prior invocation: {saved:?}")
        };
        assert!(
            !owned
                .drops()
                .iter()
                .any(|drop| drop.target() == UnitDropTarget::Named(*saved)
                    && drop.point() == original)
        );
        // Exact source has five body elements and the old owner retires after
        // its real call, not the declaration; it cannot satisfy either anchor.
        let work = unit.declaration("run", SymbolKind::Function);
        let (result, routes) = observe(|| unit.lower_entry(work));
        match result {
            Ok((program, entry)) => {
                verify_program(&program).expect("successful route must verify");
                let function = program
                    .module(entry.module())
                    .unwrap()
                    .function(entry)
                    .unwrap();
                assert_eq!(function.origin, Origin::Source(unit.declaration_span(work)));
                let span = function.origin.span();
                let key = (function.name.clone(), span.start(), span.end());
                let actual: Vec<_> = routes
                    .iter()
                    .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                    .collect();
                assert!(actual.len() <= 1);
                println!(
                    "map prior use rooted={rooted} actual={actual:?}; bounded old-declaration anchor is unavailable"
                );
            }
            Err(error) => println!(
                "map prior use rooted={rooted} SSA-lowering={error:?}; route unavailable partial={routes:?}"
            ),
        }
    }
}

//! Recovery diagnosis of the first original C1 nullable conditional owner shape.
use super::{SymbolKind, UnitSource, observe};
use crate::native_tests::boxed_enum_tests::unit_source::SourceRejectionKind;
use lang_frontend::{
    name_resolution::{SourceUnitInput, UnitReferenceTarget},
    ownership_checking::{
        OwnershipBindingKind, OwnershipDeferredReason, UnitDropTarget, UnitValueDeliveryKind,
        prepared_resource_refine_view,
    },
    parser::{Expression, FunctionBody, FunctionForm, Item, Statement},
    type_checking::{
        ParameterMode, UnitCallTarget, UnitExpressionId, UnitStatementId, UnitTypeKind,
    },
};

fn original_source() -> String {
    let test = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/conditional_ownership_cli.rs"
    ));
    let test = test
        .split_once("fn asymmetric_consumption_beyond_the_null_edge_stays_deferred() {")
        .unwrap()
        .1;
    // Reuse the original Rust string literals, including its empty main. The
    // only escapes in these particular literals are escaped quotes, newline,
    // and the Rust line continuation, not general Rust source evaluation.
    let prelude = test
        .split_once("let prelude = \"")
        .unwrap()
        .1
        .split_once("\";\n    for body in [")
        .unwrap()
        .0
        .replace("\\\n                   ", "")
        .replace("\\n", "\n")
        .replace("\\\"", "\"");
    let body = test
        .split_once("for body in [\n        \"")
        .unwrap()
        .1
        .split_once("\",\n")
        .unwrap()
        .0
        .replace("\\\"", "\"");
    assert_eq!(
        prelude,
        "class R(val n: Int) { deinit() { println(\"drop ${this.n}\") } }\nfun eat(own r: R): Unit { println(\"${r.n}\") }\n"
    );
    assert_eq!(
        body,
        "fun f(own o: R?, c: Boolean): Unit { if (o != null) { if (c) eat(o); println(\"mid\") } }"
    );
    assert!(test.contains(r#"format!("{prelude}{body}\nfun main(): Unit {{}}\n")"#));
    format!("{prelude}{body}\nfun main(): Unit {{}}\n")
}

#[test]
#[ignore = "observe original conditional nullable resource recovery, not feature or native acceptance"]
fn original_c1_nested_nullable_partial_move_observes_resource_gate() {
    let source = original_source();
    let path = "c1-nested-nullable.ko";
    for rooted in [false, true] {
        let analyzed = if rooted {
            UnitSource::analyze_rooted(path, &source)
        } else {
            UnitSource::analyze(path, &source)
        };
        let rejection = match analyzed {
            Ok(unit) => {
                unit.assert_frontend_clean();
                let f = unit.declaration("f", SymbolKind::Function);
                let (lowered, completed) = observe(|| unit.lower_entry(f));
                println!("c1/rooted={rooted} ordinary-admitted actual-route={completed:?}");
                match lowered {
                    Ok((program, _)) => {
                        crate::ssa::verify::verify_program(&program).unwrap();
                        println!("c1/rooted={rooted} actual SSA verified (not native)");
                    }
                    Err(error) => {
                        println!("c1/rooted={rooted} actual-lowering-rejection={error:?}")
                    }
                }
                panic!(
                    "original negative recovery boundary has changed; re-evaluate the existing oracle"
                );
            }
            Err(rejection) => rejection,
        };
        assert!(
            rejection.report.diagnostics.is_empty(),
            "{:?}",
            rejection.report
        );
        let SourceRejectionKind::IncompleteBasicOwnership(recovery) = rejection.kind else {
            panic!(
                "expected actual raw ownership product: {:?}",
                rejection.report
            );
        };
        let parsed = &recovery.parsed;
        let source_id = parsed.source_id();
        assert_eq!(
            rejection.sources.source_text(source_id),
            Ok(source.as_str())
        );
        let inputs = [if rooted {
            SourceUnitInput::new("codegen-guarded-root", path, source_id, parsed)
        } else {
            SourceUnitInput::memory_document(source_id, parsed)
        }];
        let names = recovery.names.names();
        let ids = names.index().declarations();
        let declaration = |name| {
            let [row] = ids
                .iter()
                .filter(|row| {
                    row.kind() == SymbolKind::Function
                        && parsed.roots().contains(&row.root())
                        && rejection.sources.slice(row.name_span()) == Ok(name)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique original source declaration {name}");
            };
            row
        };
        let f = declaration("f");
        let sink = declaration("eat");
        let unit = f.source_unit();
        assert_eq!(sink.source_unit(), unit);
        let ast = parsed.ast();
        let item = ast.items().get(f.root()).unwrap();
        let span = item.span();
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(body),
                    ..
                },
            ..
        } = item.payload()
        else {
            panic!("actual lexical function body");
        };
        let finish = UnitStatementId::new(unit, *body);
        let exact = |text| {
            let [id] = ast
                .expressions()
                .iter()
                .filter_map(|(id, node)| {
                    let found = node.span();
                    (found.source_id() == source_id
                        && found.start() >= span.start()
                        && found.end() <= span.end()
                        && rejection.sources.slice(found) == Ok(text))
                    .then_some(id)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact expression {text}");
            };
            UnitExpressionId::new(unit, id)
        };
        let typed = recovery.typed.types();
        let owned = &recovery.owned;
        assert!(typed.is_compatible_with(
            &rejection.sources,
            &inputs,
            &recovery.names,
            &recovery.environment
        ));
        assert!(owned.is_compatible_with(&recovery.typed));
        assert!(owned.diagnostics().is_empty());
        let signature = typed
            .signatures()
            .declaration(f.id())
            .unwrap()
            .callable()
            .unwrap();
        let [nullable, flag] = signature.parameters() else {
            panic!("two original formals");
        };
        let root = nullable.symbol().unwrap();
        let guard = flag.symbol().unwrap();
        assert_ne!(root, guard);
        assert_eq!(nullable.mode(), ParameterMode::Value);
        assert_eq!(owned.binding_kind(root), Some(OwnershipBindingKind::Owned));
        let Some(UnitTypeKind::Nullable(inner)) = typed.types().get(nullable.ty()) else {
            panic!("actual nullable owner");
        };
        let sink_signature = typed
            .signatures()
            .declaration(sink.id())
            .unwrap()
            .callable()
            .unwrap();
        let [formal] = sink_signature.parameters() else {
            panic!("one sink formal");
        };
        assert_eq!((formal.ty(), formal.mode()), (*inner, ParameterMode::Value));
        let outer = exact("if (o != null) { if (c) eat(o); println(\"mid\") }");
        let nested = exact("if (c) eat(o)");
        let condition = exact("o != null");
        let c = exact("c");
        let eat = exact("eat(o)");
        let mid = exact("println(\"mid\")");
        let expression = |id: UnitExpressionId| ast.expressions().get(id.expression()).unwrap();
        let span_of = |id| expression(id).span();
        let reference = |id| {
            let [symbol] = names
                .references_at(unit, span_of(id))
                .iter()
                .filter_map(|r| match r.target() {
                    UnitReferenceTarget::Symbol(symbol) => Some(*symbol),
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one independent source reference");
            };
            symbol
        };
        assert_eq!(reference(c), guard);
        let compare = typed.null_comparison(condition).unwrap();
        assert_eq!(
            (compare.symbol(), compare.nullable_type()),
            (root, nullable.ty())
        );
        assert!(compare.non_null_when_true());
        let Expression::If {
            condition: operand,
            then_branch: outer_body,
            else_branch: None,
            ..
        } = expression(outer).payload()
        else {
            panic!("actual outer null guard");
        };
        assert_eq!(*operand, condition.expression());
        let Expression::If {
            condition: operand,
            then_branch: inner_body,
            else_branch: None,
            ..
        } = expression(nested).payload()
        else {
            panic!("actual inner guard");
        };
        assert_eq!(*operand, c.expression());
        let Statement::Expression {
            expression: consumed,
        } = ast.statements().get(*inner_body).unwrap().payload()
        else {
            panic!("inner true move statement");
        };
        assert_eq!(*consumed, eat.expression());
        let outer_body_node = ast.statements().get(*outer_body).unwrap();
        let Statement::ControlBody { elements } = outer_body_node.payload() else {
            panic!("actual outer then scope");
        };
        let [nested_statement, mid_statement] = elements.as_slice() else {
            panic!("exact two then statements");
        };
        for (statement, expected) in [(*nested_statement, nested), (*mid_statement, mid)] {
            assert!(
                matches!(ast.statements().get(statement).unwrap().payload(), Statement::Expression { expression } if *expression == expected.expression())
            );
        }
        let outer_body = outer_body_node.span();
        let Statement::Block { elements } =
            ast.statements().get(finish.statement()).unwrap().payload()
        else {
            panic!("actual function scope");
        };
        let [outer_statement] = elements.as_slice() else {
            panic!("one top-level statement");
        };
        assert!(
            matches!(ast.statements().get(*outer_statement).unwrap().payload(), Statement::Expression { expression } if *expression == outer.expression())
        );
        assert!(
            outer_body.start() < span_of(nested).start()
                && span_of(nested).end() < span_of(mid).start()
                && span_of(mid).end() < outer_body.end()
        );
        let call = typed.call(eat).unwrap();
        assert_eq!(call.target(), UnitCallTarget::Declaration(sink.id()));
        let Some(args) = call.source_arguments(parsed) else {
            panic!("source sink args");
        };
        let [arg] = args.as_slice() else {
            panic!("one sink arg");
        };
        let argument = UnitExpressionId::new(unit, arg.value);
        assert_eq!(reference(argument), root);
        assert_eq!(rejection.sources.slice(span_of(argument)), Ok("o"));
        let narrowed = typed.non_null_use(argument).unwrap();
        assert_eq!(
            (
                narrowed.symbol(),
                narrowed.declared_type(),
                narrowed.narrowed_type()
            ),
            (root, nullable.ty(), *inner)
        );
        let [map] = call.arguments() else {
            panic!("one actual typed own argument");
        };
        assert_eq!(
            (
                map.argument_index(),
                map.parameter_index(),
                map.mode(),
                map.parameter_type()
            ),
            (0, 0, ParameterMode::Value, *inner)
        );
        assert_eq!(typed.expression_falls_through(eat), Some(true));
        assert_eq!(typed.expression_falls_through(mid), Some(true));
        // Recovery tables may withhold facts on deferred paths. Record their
        // actual presence (not a synthesized retain or unconditional drop).
        let deliveries = owned
            .value_deliveries()
            .iter()
            .filter(|row| row.call() == eat)
            .collect::<Vec<_>>();
        assert!(deliveries.len() <= 1);
        if let [delivery] = deliveries.as_slice() {
            assert_eq!(
                (delivery.argument(), delivery.kind()),
                (argument, UnitValueDeliveryKind::Move)
            );
            assert!(
                delivery
                    .place()
                    .is_some_and(|place| place.is_root() && place.root() == root)
            );
        }
        let sink_root = formal.symbol().unwrap();
        let drops = owned.drops().iter().filter(|row| matches!(row.target(), UnitDropTarget::Named(symbol) if symbol == root || symbol == sink_root)).collect::<Vec<_>>();
        let markers = owned.deferred();
        assert!(
            !markers.is_empty(),
            "actual recovery must explain rejection"
        );
        for marker in markers {
            assert_eq!(marker.reason(), OwnershipDeferredReason::ResourceLifetime);
            assert_eq!(marker.expression().source_unit(), unit);
            let at = span_of(marker.expression());
            assert!(
                at.source_id() == source_id && at.start() >= span.start() && at.end() <= span.end()
            );
            println!(
                "c1/rooted={rooted} marker={marker:?} span={at:?} source={:?}",
                rejection.sources.slice(at)
            );
        }
        let view = prepared_resource_refine_view(
            &rejection.sources,
            &inputs,
            &recovery.names,
            &recovery.environment,
            &recovery.typed,
            owned,
        )
        .unwrap();
        println!(
            "c1/rooted={rooted} owner={root:?} sink={sink_root:?} outer={outer:?} nested={nested:?} eat={eat:?} arg={argument:?} mid={mid:?} lexical-finish={finish:?} deliveries={deliveries:?} drops={drops:?} dispatch={:?} prepared={:?} ordinary=deferred route=unavailable",
            owned.call_may_dispatch(eat),
            view.as_ref().map(|view| (
                view.callers().keys().collect::<Vec<_>>(),
                view.when_resource().map(|row| (
                    row.callable(),
                    row.control(),
                    row.root(),
                    row.exit()
                )),
            ))
        );
        assert!(
            view.is_none(),
            "original deferred boundary published prepared authority; reclassify the existing oracle"
        );
        let expected = owned.deferred().to_vec();
        let again = (*recovery.owned)
            .validate()
            .expect_err("raw recovery is not ordinary authority");
        assert_eq!(again.deferred(), expected);
    }
}

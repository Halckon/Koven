//! Ordinary route/CFG oracle for the historical forced nested-break fixture.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::{
    map_provider_exits_pipeline_tests::OrdinaryGraph as Graph,
    model::{Definition, EntityId, EntityType, Function, Origin, SsaTypeKind, TerminatorKind},
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::{UnitReferenceTarget, UnitSymbolId},
    parser::{Expression, Item, NameMarker, ParameterModeMarker, Statement},
    source::Span,
    type_checking::BuiltinType,
};

fn original_source() -> String {
    // Decode only the Rust newline continuations of the original fixture.
    // Neither package nor authored Koven statements are changed.
    let tests = include_str!("../../unit_lower_loop_tests.rs");
    let escaped = tests
        .split_once("fn nested_break_merges_with_the_inner_false_exit_before_outer_return()")
        .unwrap()
        .1
        .split_once("\"package p")
        .unwrap()
        .1
        .split_once("\",")
        .unwrap()
        .0;
    let escaped = format!("package p{escaped}");
    escaped
        .split("\\\n")
        .map(str::trim_start)
        .collect::<String>()
        .replace("\\n", "\n")
}

fn conditional(
    function: &Function,
    span: Span,
) -> (
    &crate::ssa::model::Block,
    EntityId,
    &crate::ssa::model::Edge,
    &crate::ssa::model::Edge,
) {
    let matches: Vec<_> = function
        .blocks
        .iter()
        .filter_map(|block| {
            let term = block.terminator.as_ref()?;
            if term.origin != Origin::Source(span) {
                return None;
            }
            let TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } = &term.kind
            else {
                return None;
            };
            assert!(term.abort.is_none());
            Some((block, EntityId::Value(*condition), when_true, when_false))
        })
        .collect();
    let [result] = matches.as_slice() else {
        panic!("one source-qualified while condition: {span:?}")
    };
    *result
}

#[test]
fn original_nested_break_reports_actual_default_route_and_inner_return_merge() {
    let text = original_source();
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("p/main.ko", &text)
        } else {
            UnitSource::analyze("p/main.ko", &text)
        }
        .expect("original nested-break fixture must admit");
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(text.as_str())
        );
        let entry = unit.declaration("entry", SymbolKind::Function);
        let nested = unit.declaration("nested", SymbolKind::Function);
        let span = unit.declaration_span(nested);
        let origin = Origin::Source(span);
        let ast = unit.parsed().ast();
        let within = |s: Span| {
            s.source_id() == span.source_id() && s.start() >= span.start() && s.end() <= span.end()
        };
        let mut loops: Vec<_> = ast
            .statements()
            .iter()
            .filter_map(|(_, node)| {
                let Statement::While { condition, .. } = node.payload() else {
                    return None;
                };
                within(node.span()).then(|| {
                    (
                        node.span(),
                        ast.expressions().get(*condition).unwrap().span(),
                    )
                })
            })
            .collect();
        loops.sort_by_key(|(s, _)| s.start());
        let [(_, outer_condition), (inner_while, inner_condition)] = loops.as_slice() else {
            panic!("exact two nested source loops")
        };
        assert_eq!(unit.sources().slice(*outer_condition), Ok("outer"));
        assert_eq!(unit.sources().slice(*inner_condition), Ok("inner"));
        let declarations = unit.names().names().index().declarations();
        let declaration = &declarations[nested.index()];
        assert_eq!(declaration.id(), nested);
        let source_unit = declaration.source_unit();
        let resolution = unit.names().names().source_units()[source_unit.index()].resolution();
        let item = ast.items().get(declaration.root()).unwrap();
        assert_eq!(item.span(), span);
        let Item::Function { parameters, .. } = item.payload() else {
            panic!("actual nested source function");
        };
        let [outer_formal, inner_formal] = parameters.as_slice() else {
            panic!("exact two source formals");
        };
        let boolean = unit.types().types().builtin(BuiltinType::Boolean).unwrap();
        for (parameter, spelling, condition) in [
            (outer_formal, "outer", *outer_condition),
            (inner_formal, "inner", *inner_condition),
        ] {
            assert!(matches!(
                parameter.mode_marker,
                Some(ParameterModeMarker::Own(_))
            ));
            let NameMarker::Present(name) = parameter.name else {
                panic!("authored formal name");
            };
            assert_eq!(unit.sources().slice(name), Ok(spelling));
            let formal = resolution
                .symbols()
                .iter()
                .find(|symbol| symbol.kind() == SymbolKind::ValueParameter && symbol.span() == name)
                .expect("actual source formal symbol");
            let formal = UnitSymbolId::new(source_unit, formal.id());
            assert_eq!(unit.types().symbol_type(formal), Some(boolean));
            let [reference] = unit.names().names().references_at(source_unit, condition) else {
                panic!("one actual condition reference");
            };
            assert_eq!(reference.target(), &UnitReferenceTarget::Symbol(formal));
        }
        let source_exit = |is_break| {
            let matches: Vec<_> = ast
                .expressions()
                .iter()
                .filter_map(|(_, node)| {
                    let matching = if is_break {
                        matches!(node.payload(), Expression::Break { .. })
                    } else {
                        matches!(node.payload(), Expression::Return { value: None, .. })
                    };
                    (within(node.span()) && matching).then_some(node.span())
                })
                .collect();
            let [site] = matches.as_slice() else {
                panic!("one actual authored exit")
            };
            *site
        };
        let jump = source_exit(true);
        let returned = source_exit(false);
        assert_eq!(unit.sources().slice(jump), Ok("break"));
        assert_eq!(unit.sources().slice(returned), Ok("return"));
        assert!(inner_while.start() < jump.start() && jump.end() <= inner_while.end());
        assert!(inner_while.end() < returned.start());

        let (result, completed) = observe(|| unit.lower_entry(entry));
        let (program, actual_entry) = result.unwrap_or_else(|e| {
            panic!("original nested-break rooted={rooted}: {e:?}; partial={completed:?}")
        });
        verify_program(&program).expect("ordinary Unit SSA verifies");
        crate::llvm::render_verified_program(&program).expect("ordinary Unit LLVM verifies");
        let module = program.module(actual_entry.module()).unwrap();
        let matches: Vec<_> = module
            .functions
            .iter()
            .filter(|f| f.origin == origin)
            .collect();
        let [function] = matches.as_slice() else {
            panic!("one actual nested callable")
        };
        let key = (function.name.clone(), span.start(), span.end());
        let routes: Vec<_> = completed
            .iter()
            .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
            .collect();
        println!(
            "nested-break rooted={rooted} route={routes:?} function={} origin={origin:?}",
            function.name
        );
        assert_eq!(
            routes,
            ["refine"],
            "nested break original must migrate through actual ordinary Refine"
        );
        let (outer, observed_outer, outer_true, outer_false) =
            conditional(function, *outer_condition);
        let (inner, observed_inner, inner_true, inner_false) =
            conditional(function, *inner_condition);
        assert_ne!(outer.id, inner.id);
        assert!(function.receiver.is_none());
        let entry_block = function.block(function.entry_block().unwrap()).unwrap();
        let [outer_parameter, inner_parameter] = entry_block.parameters.as_slice() else {
            panic!("exact two actual owning Boolean ABI formals");
        };
        for (slot, formal) in [*outer_parameter, *inner_parameter].into_iter().enumerate() {
            let entity = function.entity(formal).unwrap();
            let EntityType::Value(ty) = entity.ty else {
                panic!("own Boolean formal transports a value")
            };
            assert_eq!(module.type_kind(ty), Some(&SsaTypeKind::Boolean));
            assert!(matches!(formal, EntityId::Value(_)));
            assert_eq!(
                entity.definition,
                Definition::BlockParameter {
                    block: entry_block.id,
                    index: slot
                }
            );
        }
        let graph = Graph::new(function).unwrap();
        graph
            .anchored(observed_outer, &[*outer_parameter])
            .expect("actual outer predicate descends from own outer formal");
        graph
            .anchored(observed_inner, &[*inner_parameter])
            .expect("actual inner predicate descends from own inner formal");
        assert_ne!(observed_outer, observed_inner);
        // Do not identify the inner loop only by source location: the actual
        // outer true edge must reach it without another branch decision.
        let mut next = outer_true.target;
        let mut visited = std::collections::BTreeSet::new();
        while next != inner.id {
            assert!(
                visited.insert(next),
                "outer true path must not cycle before inner condition"
            );
            next = graph
                .branch(next)
                .expect("outer true must enter inner header")
                .target;
        }

        let branch = |block_id, expected| {
            let block = function.block(block_id).unwrap();
            let term = block.terminator.as_ref().unwrap();
            assert_eq!(term.origin, Origin::Source(expected));
            assert!(term.abort.is_none());
            let TerminatorKind::Branch(edge) = &term.kind else {
                panic!("actual exit branch")
            };
            edge.target
        };
        let true_merge = branch(inner_true.target, jump);
        let false_merge = branch(inner_false.target, *inner_while);
        assert_eq!(
            true_merge, false_merge,
            "inner break and condition-false share the inner exit"
        );
        assert_ne!(true_merge, outer.id);
        assert_ne!(true_merge, inner.id);
        assert_ne!(
            true_merge, outer_false.target,
            "outer false edge cannot execute inner-body return"
        );
        let merge = function.block(true_merge).unwrap();
        let term = merge.terminator.as_ref().unwrap();
        assert_eq!(term.origin, Origin::Source(returned));
        assert!(term.abort.is_none());
        assert!(matches!(&term.kind, TerminatorKind::Return { values } if values.is_empty()));
        // The true-arm return is not also the outer condition-false path.
        // Follow its actual edge successors until a distinct function exit.
        let mut next = outer_false.target;
        let mut visited = std::collections::BTreeSet::new();
        loop {
            assert!(visited.insert(next), "outer false path cannot cycle");
            assert!(![outer.id, inner.id, true_merge].contains(&next));
            let term = graph.term(next).unwrap();
            assert!(term.abort.is_none());
            match &term.kind {
                TerminatorKind::Branch(edge) => next = edge.target,
                TerminatorKind::Return { values } => {
                    assert!(values.is_empty());
                    assert_ne!(term.origin, Origin::Source(returned));
                    break;
                }
                other => {
                    panic!("outer false must bypass inner condition and authored return: {other:?}")
                }
            }
        }
    }
}

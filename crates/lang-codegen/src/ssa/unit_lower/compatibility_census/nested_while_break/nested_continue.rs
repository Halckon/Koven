//! The original forced nested-continue fixture, with the actual source
//! condition and jump targets authenticated on the ordinary Unit route.
use super::*;
use crate::ssa::model::{BlockId, Operation};
use std::collections::BTreeSet;

// Follow a real edge through unconditional blocks only. Every intermediate
// has exactly its own actual predecessor; stop before checking the shared
// destination, whose complete predecessor set is checked separately.
fn linear_checked(
    graph: &Graph<'_>,
    from: BlockId,
    start: BlockId,
    end: BlockId,
) -> Option<BlockId> {
    if from == end {
        return None;
    }
    let mut prev = from;
    let mut next = start;
    let mut seen = BTreeSet::new();
    while next != end {
        if !seen.insert(next) {
            return None;
        }
        graph.incoming_from(next, &[prev]).ok()?;
        if graph.term(next).ok()?.abort.is_some() {
            return None;
        }
        prev = next;
        next = graph.branch(next).ok()?.target;
    }
    Some(prev)
}

fn linear(graph: &Graph<'_>, from: BlockId, start: BlockId, end: BlockId) -> BlockId {
    linear_checked(graph, from, start, end).expect("exact continuing predecessor path")
}

fn authored_jump_checked(function: &Function, span: Span) -> Option<(BlockId, BlockId)> {
    let mut sites = function.blocks.iter().filter_map(|block| {
        let term = block.terminator.as_ref()?;
        (term.origin == Origin::Source(span)).then_some((block.id, term))
    });
    let (block, term) = sites.next()?;
    if sites.next().is_some() || term.abort.is_some() {
        return None;
    }
    let TerminatorKind::Branch(edge) = &term.kind else {
        return None;
    };
    Some((block, edge.target))
}

fn authored_jump(function: &Function, span: Span) -> (BlockId, BlockId) {
    authored_jump_checked(function, span).expect("one actual authored jump")
}

fn actual_true_branch(function: &Function, span: Span) -> Option<(BlockId, BlockId)> {
    let mut sites = function.blocks.iter().filter_map(|block| {
        let term = block.terminator.as_ref()?;
        (term.origin == Origin::Source(span)).then_some((block.id, term))
    });
    let (block, term) = sites.next()?;
    if sites.next().is_some() || term.abort.is_some() {
        return None;
    }
    let TerminatorKind::Conditional { when_true, .. } = &term.kind else {
        return None;
    };
    Some((block, when_true.target))
}

// Check actual source-bound true edges and the complete incoming sets, not
// the existence of two edges to an arbitrary condition or an old preheader.
fn exact_continue_backedge(
    function: &Function,
    graph: &Graph<'_>,
    outer_condition: Span,
    inner_condition: Span,
    inner_if: Span,
    continued: Span,
) -> Option<BlockId> {
    let (outer, outer_true) = actual_true_branch(function, outer_condition)?;
    let (inner, inner_true) = actual_true_branch(function, inner_condition)?;
    let (branch, if_true) = actual_true_branch(function, inner_if)?;
    if outer == inner || outer == branch || inner == branch {
        return None;
    }
    let outer_pred = linear_checked(graph, outer, outer_true, inner)?;
    let inner_pred = linear_checked(graph, inner, inner_true, branch)?;
    graph.incoming_from(branch, &[inner_pred]).ok()?;
    let (continue_block, continue_target) = authored_jump_checked(function, continued)?;
    let continue_pred = linear_checked(graph, branch, if_true, continue_block)?;
    graph.incoming_from(continue_block, &[continue_pred]).ok()?;
    if continue_target == outer {
        return None;
    }
    let back_pred = linear_checked(graph, continue_block, continue_target, inner)?;
    graph.incoming_from(inner, &[outer_pred, back_pred]).ok()?;
    Some(back_pred)
}

#[test]
fn original_nested_continue_reports_actual_default_route_and_inner_header() {
    let text = include_str!("../../../test_fixtures/control_flow/nested_continue.ko.in");
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("p/main.ko", text)
        } else {
            UnitSource::analyze("p/main.ko", text)
        }
        .expect("exact original nested continue is frontend legal");
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(text)
        );
        let entry = unit.declaration("entry", SymbolKind::Function);
        let nested = unit.declaration("nested", SymbolKind::Function);
        let span = unit.declaration_span(nested);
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
        let [
            (outer_while, outer_condition),
            (inner_while, inner_condition),
        ] = loops.as_slice()
        else {
            panic!("two original nested source loops")
        };
        let inside = |whole: Span, site: Span| {
            whole.source_id() == site.source_id()
                && whole.start() < site.start()
                && site.end() <= whole.end()
        };
        assert!(inside(*outer_while, *inner_while));
        let ifs: Vec<_> = ast
            .expressions()
            .iter()
            .filter_map(|(_, node)| {
                let Expression::If { condition, .. } = node.payload() else {
                    return None;
                };
                inside(*inner_while, node.span()).then(|| {
                    (
                        node.span(),
                        ast.expressions().get(*condition).unwrap().span(),
                    )
                })
            })
            .collect();
        let [(inner_if, if_condition)] = ifs.as_slice() else {
            panic!("one actual inner if")
        };

        let declarations = unit.names().names().index().declarations();
        let declaration = &declarations[nested.index()];
        assert_eq!(declaration.id(), nested);
        let source = declaration.source_unit();
        let resolution = unit.names().names().source_units()[source.index()].resolution();
        let item = ast.items().get(declaration.root()).unwrap();
        assert_eq!(item.span(), span);
        let Item::Function { parameters, .. } = item.payload() else {
            panic!("actual source function")
        };
        let [outer_formal, inner_formal] = parameters.as_slice() else {
            panic!("two owning Bool formals")
        };
        let boolean = unit.types().types().builtin(BuiltinType::Boolean).unwrap();
        for (formal, spelling, conditions) in [
            (outer_formal, "outer", vec![*outer_condition]),
            (inner_formal, "inner", vec![*inner_condition, *if_condition]),
        ] {
            assert!(matches!(
                formal.mode_marker,
                Some(ParameterModeMarker::Own(_))
            ));
            let NameMarker::Present(name) = formal.name else {
                panic!("authored formal name")
            };
            assert_eq!(unit.sources().slice(name), Ok(spelling));
            let symbol = resolution
                .symbols()
                .iter()
                .find(|symbol| symbol.kind() == SymbolKind::ValueParameter && symbol.span() == name)
                .expect("actual source formal symbol");
            let symbol = UnitSymbolId::new(source, symbol.id());
            assert_eq!(unit.types().symbol_type(symbol), Some(boolean));
            for condition in conditions {
                assert_eq!(unit.sources().slice(condition), Ok(spelling));
                let [reference] = unit.names().names().references_at(source, condition) else {
                    panic!("one exact source condition reference")
                };
                assert_eq!(reference.target(), &UnitReferenceTarget::Symbol(symbol));
            }
        }
        let jumps = |continued| {
            ast.expressions()
                .iter()
                .filter_map(|(_, node)| {
                    let matching = if continued {
                        matches!(node.payload(), Expression::Continue { .. })
                    } else {
                        matches!(node.payload(), Expression::Break { .. })
                    };
                    (within(node.span()) && matching).then_some(node.span())
                })
                .collect::<Vec<_>>()
        };
        let continues = jumps(true);
        let [continued] = continues.as_slice() else {
            panic!("one actual continue")
        };
        let continued = *continued;
        let mut breaks = jumps(false);
        breaks.sort_by_key(|site| site.start());
        let [inner_break, outer_break] = breaks.as_slice() else {
            panic!("two actual breaks")
        };
        assert!(inside(*inner_if, continued) && inside(*inner_if, *inner_break));
        assert!(inside(*outer_while, *outer_break) && inner_while.end() < outer_break.start());
        assert_eq!(unit.sources().slice(continued), Ok("continue"));
        assert_eq!(unit.sources().slice(*inner_break), Ok("break"));
        assert_eq!(unit.sources().slice(*outer_break), Ok("break"));

        let (lowered, completed) = observe(|| unit.lower_entry(entry));
        let (mut program, entry_id) = lowered.unwrap_or_else(|e| {
            panic!("nested continue rooted={rooted}: {e:?}; routes={completed:?}")
        });
        verify_program(&program).expect("actual ordinary SSA");
        crate::llvm::render_verified_program(&program).expect("actual LLVM");
        let module = program.module(entry_id.module()).unwrap();
        let driver = module.function(entry_id).unwrap();
        assert_eq!(driver.origin, Origin::Source(unit.declaration_span(entry)));
        let [function] = module
            .functions
            .iter()
            .filter(|function| function.origin == Origin::Source(span))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual nested instance")
        };
        let [call] = driver.instructions.iter().filter(|row| matches!(row.operation, Operation::DirectCall { callee, .. } if callee == function.id)).collect::<Vec<_>>()[..] else { panic!("actual original entry invokes nested") };
        assert_eq!(
            unit.sources().slice(call.origin.span()),
            Ok("nested(false, false)")
        );
        let key = (function.name.clone(), span.start(), span.end());
        let routes = completed
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
            .collect::<Vec<_>>();
        println!(
            "nested-continue rooted={rooted} actual {routes:?}: {:?}/{span:?}",
            function.id
        );
        assert_eq!(routes, ["refine"]);

        let (outer, outer_value, _, outer_false) = conditional(function, *outer_condition);
        let (inner, inner_value, _, inner_false) = conditional(function, *inner_condition);
        let (branch, if_value, _, if_false) = conditional(function, *inner_if);
        assert_eq!(
            [outer.id, inner.id, branch.id]
                .into_iter()
                .collect::<BTreeSet<_>>()
                .len(),
            3
        );
        assert!(function.receiver.is_none());
        let root = function.block(function.entry_block().unwrap()).unwrap();
        let [outer_parameter, inner_parameter] = root.parameters.as_slice() else {
            panic!("two ABI Bool formals")
        };
        for (index, parameter) in root.parameters.iter().copied().enumerate() {
            let entity = function.entity(parameter).unwrap();
            let EntityType::Value(ty) = entity.ty else {
                panic!("own Bool must be a Value")
            };
            assert_eq!(module.type_kind(ty), Some(&SsaTypeKind::Boolean));
            assert!(matches!(parameter, EntityId::Value(_)));
            assert_eq!(
                entity.definition,
                Definition::BlockParameter {
                    block: root.id,
                    index
                }
            );
        }
        let graph = Graph::new(function).unwrap();
        graph.anchored(outer_value, &[*outer_parameter]).unwrap();
        for observed in [inner_value, if_value] {
            graph.anchored(observed, &[*inner_parameter]).unwrap();
            assert!(graph.anchored(observed, &[*outer_parameter]).is_err());
        }
        assert_ne!(outer_value, inner_value);
        if root.id == outer.id {
            assert!(graph.incoming(outer.id).is_empty());
        } else {
            let first = graph.branch(root.id).unwrap();
            let pred = linear(&graph, root.id, first.target, outer.id);
            graph
                .incoming_from(outer.id, &[pred])
                .expect("only initial outer header entry, never an outer backedge");
        }

        let back_pred = exact_continue_backedge(
            function,
            &graph,
            *outer_condition,
            *inner_condition,
            *inner_if,
            continued,
        )
        .expect("actual true Continue backedge returns to the inner header only");

        let (break_block, inner_exit) = authored_jump(function, *inner_break);
        let break_pred = linear(&graph, branch.id, if_false.target, break_block);
        graph.incoming_from(break_block, &[break_pred]).unwrap();
        assert!(![outer.id, inner.id, branch.id].contains(&inner_exit));
        let false_pred = linear(&graph, inner.id, inner_false.target, inner_exit);
        graph
            .incoming_from(inner_exit, &[break_block, false_pred])
            .expect("inner break and inner-false both leave the inner loop");
        let (outer_break_block, outer_exit) = authored_jump(function, *outer_break);
        if inner_exit != outer_break_block {
            let next = graph.branch(inner_exit).unwrap().target;
            let pred = linear(&graph, inner_exit, next, outer_break_block);
            graph.incoming_from(outer_break_block, &[pred]).unwrap();
        }
        assert!(![outer.id, inner.id, branch.id, inner_exit].contains(&outer_exit));
        let outer_false_pred = linear(&graph, outer.id, outer_false.target, outer_exit);
        graph
            .incoming_from(outer_exit, &[outer_break_block, outer_false_pred])
            .expect("outer break and condition-false both leave outer loop");
        let mut next = outer_exit;
        let mut seen = BTreeSet::new();
        loop {
            assert!(seen.insert(next) && ![outer.id, inner.id, branch.id].contains(&next));
            let term = graph.term(next).unwrap();
            assert!(term.abort.is_none());
            match &term.kind {
                TerminatorKind::Return { values } => {
                    assert!(values.is_empty());
                    break;
                }
                TerminatorKind::Branch(edge) => {
                    graph.incoming_from(edge.target, &[next]).unwrap();
                    next = edge.target;
                }
                other => panic!("actual outer exit must return Unit: {other:?}"),
            }
        }
        println!(
            "nested-continue rooted={rooted} inner={:?}, backedge={back_pred:?}, inner-exit={inner_exit:?}, outer-exit={outer_exit:?}",
            inner.id
        );

        // Swap the actual authored inner-if edges, preserving every edge's
        // destination and arguments as a pair. The ordinary SSA verifier
        // must accept this semantic mutation; the same source-bound
        // Continue predicate used above must refuse the reversed polarity.
        let id = function.id();
        let branch_id = branch.id;
        let original = function.clone();
        let mut swapped = original.clone();
        let term = swapped.blocks[branch_id.index()]
            .terminator
            .as_mut()
            .unwrap();
        assert_eq!(term.origin, Origin::Source(*inner_if));
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &mut term.kind
        else {
            panic!("exact source-authored inner if")
        };
        assert_ne!(when_true.target, when_false.target);
        std::mem::swap(when_true, when_false);
        *program
            .module_mut(id.module())
            .unwrap()
            .function_mut(id)
            .unwrap() = swapped;
        verify_program(&program)
            .expect("swapped inner-if polarity remains ordinary-verifier-valid");
        let changed = program.module(id.module()).unwrap().function(id).unwrap();
        let changed_graph = Graph::new(changed).expect("actual swapped CFG");
        assert!(
            exact_continue_backedge(
                changed,
                &changed_graph,
                *outer_condition,
                *inner_condition,
                *inner_if,
                continued
            )
            .is_none(),
            "the exact Continue oracle must reject a verifier-valid polarity swap"
        );
        *program
            .module_mut(id.module())
            .unwrap()
            .function_mut(id)
            .unwrap() = original;
        verify_program(&program).expect("restore exact actual nested source");
        let restored = program.module(id.module()).unwrap().function(id).unwrap();
        let restored_graph = Graph::new(restored).unwrap();
        assert_eq!(
            exact_continue_backedge(
                restored,
                &restored_graph,
                *outer_condition,
                *inner_condition,
                *inner_if,
                continued
            ),
            Some(back_pred)
        );
    }
}

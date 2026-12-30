//! Real ordinary sources only: all incoming identities and preserved prefix seeds.
use super::*;
use crate::ssa::{
    map_provider_exits_pipeline_tests::{OrdinaryGraph as Graph, one_query as one},
    model::{BlockId, EntityType, Origin, ScalarConstant},
};
use lang_frontend::parser::{Expression, Item, NameMarker, ParameterModeMarker};

#[test]
fn paired_zero_and_multiple_normal_exits_preserve_string_return_owners() {
    let mut failures = Vec::new();
    for constants in [false, true] {
        for direct in [true, false] {
            let keyword = if direct { "return " } else { "" };
            let declaration = if constants {
                "const val UNUSED = 17\n"
            } else {
                ""
            };
            let text = format!(
                "package pair\n{declaration}fun entry(own flag: Boolean): String = \
                 if (flag) {{ {keyword}\"left\" }} else {{ {keyword}\"right\" }}"
            );
            observe_products(
                &text,
                constants,
                &mut failures,
                paired_in_order_observed_entry,
                |sources, parsed, program, entry, _, _| {
                    string_returns(sources, parsed, program, entry, direct);
                },
            );
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn paired_multiple_normal_exits_keep_zero_column_merge() {
    let mut failures = Vec::new();
    let text = "package pair\nfun entry(): Unit { if (true) {} else {} }";
    observe_products(
        text,
        false,
        &mut failures,
        paired_in_order_observed_entry,
        |sources, parsed, program, entry, _, _| {
            let function = program.modules[0].function(entry).unwrap();
            assert_eq!(
                function.origin,
                Origin::Source(function_span(sources, parsed, "entry"))
            );
            let graph = Graph::new(function).unwrap();
            let returned = one(
                graph.blocks.iter().copied().filter(|block| {
                    match &graph.term(*block).unwrap().kind {
                        TerminatorKind::Return { values } => values.is_empty(),
                        _ => false,
                    }
                }),
                "empty merge Return",
            )
            .unwrap();
            let (condition, when_true, when_false) = conditional(sources, parsed, &graph);
            assert!(matches!(
                graph.definition(condition).unwrap().operation,
                Operation::Constant(ScalarConstant::Boolean(true))
            ));
            assert_ne!(returned, when_true);
            assert_ne!(returned, when_false);
            graph
                .incoming_from(returned, &[when_true, when_false])
                .unwrap();
            assert!(graph.block(returned).unwrap().parameters.is_empty());
            for (_, edge) in graph.incoming(returned) {
                assert!(edge.arguments.is_empty());
            }
        },
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn paired_pending_value_joins_compare_complete_incoming_signatures() {
    let mut failures = Vec::new();
    for same in [false, true] {
        let text = pending_value_source(same);
        let kinds = std::cell::RefCell::new(Vec::new());
        let observe = |sources: &SourceMap,
                       parsed: &ParsedFile,
                       program: &Program,
                       entry,
                       kind,
                       modes: Option<&[ParameterMode]>| {
            kinds.borrow_mut().push(kind);
            scalar_join(sources, parsed, program, entry, modes, same);
        };
        // This retirement requires the separate Stage A CI baseline. Both
        // original sources and their Unit relation oracle stay unchanged.
        let rooted_events = crate::ssa::with_per_family_lowering(|| {
            observe_products(
                &text,
                false,
                &mut failures,
                paired_in_order_observed_entry,
                observe,
            )
        });
        // Both sources use only Copyable scalar values: the complete observed
        // String/borrow/drop/abort event stream is independently fixed to empty.
        assert_eq!(rooted_events, Vec::<Event>::new());
        assert_eq!(
            *kinds.borrow(),
            [
                EntryKind::RootedUnit,
                EntryKind::Unit,
                EntryKind::Unit,
                EntryKind::RootedUnit,
                EntryKind::Unit,
                EntryKind::Unit,
            ]
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn pending_value_source(same: bool) -> String {
    let tail = if same { "first" } else { "0" };
    let call = format!("take(first, if (flag) {{ first }} else {{ {tail} }})");
    let body = if same {
        format!("{{ val value = {call}; return take(first, value) }}")
    } else {
        format!("= {call}")
    };
    format!(
        "package pair\nfun take(own first: Int, own second: Int): Int = first\n\
             fun entry(own first: Int, own flag: Boolean): Int {body}"
    )
}

#[test]
#[ignore = "finite D10 ordinary carry-join diagnostic; legacy parity remains required"]
fn original_pending_value_joins_observe_ordinary_routes_and_structure() {
    use crate::ssa::unit_lower::compatibility_census::observe;
    use lang_frontend::name_resolution::SourceUnitInput;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    let mut failures = Vec::new();
    let mut outcomes = 0;
    for same in [false, true] {
        let text = pending_value_source(same);
        for entry_first in [false, true] {
            let (sources, (source, parsed), (other_source, other)) =
                products::paired_sources(&text, entry_first);
            let entry = SourceUnitInput::new("root", "pair/entry.ko", source, &parsed);
            let foreign = SourceUnitInput::new("root", "other/entry.ko", other_source, &other);
            let expected = function_span(&sources, &parsed, "entry");
            let take = function_span(&sources, &parsed, "take");
            let mut baseline_events = None;
            let mut baseline_relations = None;
            for (layout, inputs) in [
                (
                    "rooted",
                    vec![SourceUnitInput::new(
                        "root",
                        "pair/entry.ko",
                        source,
                        &parsed,
                    )],
                ),
                ("other-entry", vec![foreign, entry]),
                (
                    "entry-other",
                    vec![
                        SourceUnitInput::new("root", "pair/entry.ko", source, &parsed),
                        SourceUnitInput::new("root", "other/entry.ko", other_source, &other),
                    ],
                ),
            ] {
                outcomes += 1;
                let label =
                    format!("carry-join same={same} entry-first={entry_first} layout={layout}");
                // Catch *inside* the route observer, so its real TLS scope always closes.
                let (result, routes) = observe(|| {
                    catch_unwind(AssertUnwindSafe(|| {
                        products::unit_product(&sources, &inputs, false)
                    }))
                });
                let Ok((program, entry, modes)) = result else {
                    eprintln!(
                        "{label} FAIL: original product admission/lowering/SSA assertion (see panic)"
                    );
                    failures.push(label);
                    continue;
                };
                let module = program.module(entry.module()).unwrap();
                let mut route_ok = true;
                let mut identity_ok = true;
                for (name, span) in [("entry", expected), ("take", take)] {
                    let found = module
                        .functions
                        .iter()
                        .filter(|f| f.origin == Origin::Source(span))
                        .collect::<Vec<_>>();
                    let [function] = found.as_slice() else {
                        eprintln!(
                            "{label} FAIL: {name} actual source instance count {}",
                            found.len()
                        );
                        identity_ok = false;
                        continue;
                    };
                    let key = (function.name.clone(), span.start(), span.end());
                    let actual = routes
                        .iter()
                        .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                        .collect::<Vec<_>>();
                    eprintln!(
                        "{label} route {name} {:?} {span:?}: {actual:?}",
                        function.id()
                    );
                    route_ok &= actual == ["refine"];
                    identity_ok &= name != "entry" || function.id() == entry;
                }
                // The original event query includes real LLVM verification.
                // Perform it only once, and distinguish failure from the later
                // topology observation.
                let observed = catch_unwind(AssertUnwindSafe(|| events(&sources, &program, entry)));
                let Ok(observed) = observed else {
                    eprintln!("{label} FAIL: original event query / LLVM (see panic)");
                    failures.push(label);
                    continue;
                };
                let structural = catch_unwind(AssertUnwindSafe(|| {
                    assert!(observed.is_empty(), "original scalar events remain empty");
                    let relations = string_relations(&sources, &program, entry);
                    if layout == "rooted" {
                        baseline_events = Some(observed);
                        baseline_relations = Some(relations);
                    } else {
                        assert_eq!(baseline_events.as_ref(), Some(&observed));
                        assert_eq!(baseline_relations.as_ref(), Some(&relations));
                    }
                    scalar_join(&sources, &parsed, &program, entry, modes.as_deref(), same);
                }));
                // The old forced-parity oracle compares raw incoming IDs. If
                // ordinary Refine differs, retain its actual SSA and source
                // definitions before deciding whether the transport is legal.
                if structural.is_err() {
                    eprintln!(
                        "{label} actual source {source:?} {:?}: {text:?}",
                        sources.source_name(source)
                    );
                    eprintln!(
                        "{label} actual SSA:\n{}",
                        crate::ssa::render_program(&program)
                    );
                    for function in &module.functions {
                        for block in &function.blocks {
                            for parameter in &block.parameters {
                                eprintln!(
                                    "{label} actual parameter function={:?} block={:?} entity={parameter:?} data={:?}",
                                    function.id(),
                                    block.id,
                                    function.entity(*parameter),
                                );
                            }
                        }
                    }
                }
                if !identity_ok {
                    eprintln!("{label} FAIL: exact source instance/entry identity");
                    failures.push(label);
                } else if route_ok && structural.is_ok() {
                    eprintln!("{label} PASS: ordinary Refine, SSA/LLVM and original join oracle");
                } else {
                    eprintln!(
                        "{label} OBSERVED (nonpass): route_ok={route_ok} original_structure={}",
                        structural.is_ok()
                    );
                    failures.push(label);
                }
            }
        }
    }
    assert_eq!(outcomes, 12);
    assert!(
        failures.is_empty(),
        "ordinary carry-join diagnostic nonpass: {failures:?}"
    );
}

fn observe_products(
    text: &str,
    constants: bool,
    failures: &mut Vec<String>,
    produce: fn(&str, bool, bool, &products::Observer<'_>) -> Vec<Event>,
    observe: impl Fn(&SourceMap, &ParsedFile, &Program, FunctionId, EntryKind, Option<&[ParameterMode]>),
) -> Vec<Event> {
    let observations = std::cell::RefCell::new(Vec::new());
    let query = |sources: &SourceMap,
                 parsed: &ParsedFile,
                 program: &Program,
                 entry,
                 kind,
                 modes: Option<&[ParameterMode]>| {
        // Catch only the new read-only query; all real product gates remain direct.
        observations
            .borrow_mut()
            .push(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || {
                    observe(sources, parsed, program, entry, kind, modes);
                },
            )));
    };
    let first = produce(text, constants, false, &query);
    let second = produce(text, constants, true, &query);
    let observations = observations.into_inner();
    assert_eq!(observations.len(), 6, "two baseline and four unit products");
    for (index, result) in observations.into_iter().enumerate() {
        if let Err(payload) = result {
            let message = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("non-string query panic");
            failures.push(format!("carry join observation {}: {message}", index + 1));
        }
    }
    assert_eq!(first, second);
    first
}

fn function_span(sources: &SourceMap, parsed: &ParsedFile, name: &str) -> Span {
    one(
        parsed.roots().iter().filter_map(|id| {
            let node = parsed.ast().items().get(*id).unwrap();
            matches!(node.payload(), Item::Function { name: NameMarker::Present(span), .. }
            if sources.slice(*span) == Ok(name))
            .then_some(node.span())
        }),
        "actual AST function declaration",
    )
    .unwrap()
}

fn column(graph: &Graph<'_>, target: BlockId, parameter: EntityId) -> Vec<(BlockId, EntityId)> {
    let Definition::BlockParameter { block, index } =
        graph.function.entity(parameter).unwrap().definition
    else {
        panic!("observed operand must be an actual block parameter");
    };
    assert_eq!(block, target, "operand belongs to the observed merge block");
    assert_eq!(
        graph.block(block).unwrap().parameters.get(index),
        Some(&parameter)
    );
    let incoming = graph.incoming(block);
    assert!(
        !incoming.is_empty(),
        "all incoming must exist for the target parameter"
    );
    incoming
        .into_iter()
        .map(|(from, edge)| (from, graph.argument(edge, parameter).unwrap()))
        .collect()
}

fn conditional(
    sources: &SourceMap,
    parsed: &ParsedFile,
    graph: &Graph<'_>,
) -> (EntityId, BlockId, BlockId) {
    let node = one(
        parsed.ast().expressions().iter().filter_map(|(_, node)| {
            matches!(node.payload(), Expression::If { .. }).then_some(node)
        }),
        "one real If expression",
    )
    .unwrap();
    let Expression::If { condition, .. } = node.payload() else {
        unreachable!()
    };
    let condition_node = parsed.ast().expressions().get(*condition).unwrap();
    assert!(matches!(
        sources.slice(condition_node.span()).unwrap(),
        "flag" | "true"
    ));
    let term = graph.term(graph.function.entry_block().unwrap()).unwrap();
    assert_eq!(term.origin, Origin::Source(node.span()));
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &term.kind
    else {
        panic!("the real If header must have both actual branch edges");
    };
    assert_ne!(when_true.target, when_false.target);
    (
        EntityId::Value(*condition),
        when_true.target,
        when_false.target,
    )
}

fn string_returns(
    sources: &SourceMap,
    parsed: &ParsedFile,
    program: &Program,
    entry: FunctionId,
    direct: bool,
) {
    let function = program.modules[0].function(entry).unwrap();
    assert_eq!(
        function.origin,
        Origin::Source(function_span(sources, parsed, "entry"))
    );
    let graph = Graph::new(function).unwrap();
    let (_, when_true, when_false) = conditional(sources, parsed, &graph);
    let mut owners = Vec::new();
    for (text, block) in [("left", when_true), ("right", when_false)] {
        let node = one(
            parsed.ast().expressions().iter().filter_map(|(_, node)| {
                (matches!(node.payload(), Expression::String { .. })
                    && sources.slice(node.span()).unwrap() == format!("\"{text}\""))
                .then_some(node)
            }),
            "actual AST String literal",
        )
        .unwrap();
        let literal = one(
            graph.instructions.iter().copied().filter(|instruction| {
                instruction.origin == Origin::Source(node.span())
                    && match &instruction.operation {
                        Operation::StringLiteral { bytes, .. } => bytes == text.as_bytes(),
                        _ => false,
                    }
            }),
            "exact literal owner definition",
        )
        .unwrap();
        assert_eq!(literal.block, block);
        owners.push(one(literal.results.iter().copied(), "literal owner").unwrap());
    }
    let returned = graph
        .blocks
        .iter()
        .filter_map(|block| match &graph.term(*block).unwrap().kind {
            TerminatorKind::Return { values } => Some((*block, values.clone())),
            _ => None,
        })
        .collect::<Vec<_>>();
    if direct {
        assert_direct_string_returns(sources, program, entry, &["left", "right"]);
        assert_eq!(returned.len(), 2);
        assert_eq!(
            graph.edges.len(),
            2,
            "zero normal exits create no merge edges"
        );
    } else {
        let (block, values) = one(returned.into_iter(), "unique merged Return").unwrap();
        let current = EntityId::Value(one(values.into_iter(), "one returned String").unwrap());
        graph
            .incoming_from(block, &[when_true, when_false])
            .unwrap();
        let signature = column(&graph, block, current);
        for (from, argument) in signature {
            assert_eq!(argument, owners[usize::from(from == when_false)]);
        }
        owners.push(current);
    }
    assert!(graph.instructions.iter().all(|instruction| {
        if let Operation::Drop { owner } = instruction.operation {
            !owners.contains(&EntityId::Value(owner))
        } else {
            true
        }
    }));
}

fn scalar_join(
    sources: &SourceMap,
    parsed: &ParsedFile,
    program: &Program,
    entry: FunctionId,
    modes: Option<&[ParameterMode]>,
    same: bool,
) {
    let module = &program.modules[0];
    let function = module.function(entry).unwrap();
    assert_eq!(
        function.origin,
        Origin::Source(function_span(sources, parsed, "entry"))
    );
    assert_eq!(
        modes,
        Some([ParameterMode::Value, ParameterMode::Value].as_slice())
    );
    let ast_entry = one(
        parsed
            .roots()
            .iter()
            .map(|id| parsed.ast().items().get(*id).unwrap())
            .filter(|node| node.span() == function.origin.span()),
        "entry AST root",
    )
    .unwrap();
    let Item::Function { parameters, .. } = ast_entry.payload() else {
        unreachable!()
    };
    assert_eq!(parameters.len(), 2);
    for parameter in parameters {
        assert!(matches!(
            parameter.mode_marker,
            Some(ParameterModeMarker::Own(_))
        ));
    }
    let parameters = &graph_entry(function).parameters;
    assert_eq!(parameters.len(), 2);
    assert!(
        parameters
            .iter()
            .all(|entity| matches!(function.entity(*entity).unwrap().ty, EntityType::Value(_)))
    );
    let graph = Graph::new(function).unwrap();
    let (condition, when_true, when_false) = conditional(sources, parsed, &graph);
    assert_eq!(condition, parameters[1]);
    let mut calls = parsed
        .ast()
        .expressions()
        .iter()
        .filter_map(|(_, node)| matches!(node.payload(), Expression::Call { .. }).then_some(node))
        .map(|node| {
            let Expression::Call {
                callee, arguments, ..
            } = node.payload()
            else {
                unreachable!()
            };
            assert_eq!(
                sources.slice(parsed.ast().expressions().get(*callee).unwrap().span()),
                Ok("take")
            );
            assert_eq!(arguments.len(), 2);
            one(
                graph.instructions.iter().copied().filter(|instruction| {
                    instruction.origin == Origin::Source(node.span())
                        && matches!(instruction.operation, Operation::DirectCall { .. })
                }),
                "actual Call AST operation",
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    calls.sort_by_key(|call| call.origin.span().start());
    assert_eq!(calls.len(), if same { 2 } else { 1 });
    if same {
        assert!(calls[0].origin.span().end() < calls[1].origin.span().start());
    }
    let arguments = calls
        .iter()
        .map(|call| {
            let Operation::DirectCall {
                callee,
                receiver,
                arguments,
            } = &call.operation
            else {
                unreachable!()
            };
            assert!(receiver.is_none());
            assert_eq!(
                module.function(*callee).unwrap().origin,
                Origin::Source(function_span(sources, parsed, "take"))
            );
            assert_eq!(arguments.len(), 2);
            arguments
        })
        .collect::<Vec<_>>();
    let result = one(
        calls.last().unwrap().results.iter().copied(),
        "last call result",
    )
    .unwrap();
    let returned = one(
        graph
            .blocks
            .iter()
            .filter_map(|block| match &graph.term(*block).unwrap().kind {
                TerminatorKind::Return { values } => Some(values),
                _ => None,
            }),
        "actual caller Return",
    )
    .unwrap();
    assert_eq!(
        returned
            .iter()
            .copied()
            .map(EntityId::Value)
            .collect::<Vec<_>>(),
        [result]
    );
    let first = arguments[0][0];
    let result = arguments[0][1];
    if same {
        assert_eq!(
            arguments[1][1],
            one(calls[0].results.iter().copied(), "first call result use").unwrap()
        );
    }
    graph
        .incoming_from(calls[0].block, &[when_true, when_false])
        .unwrap();
    let signature = column(&graph, calls[0].block, result);
    assert_eq!(signature.len(), 2);
    let pending = column(&graph, calls[0].block, first);
    assert_eq!(
        pending.iter().map(|(from, _)| *from).collect::<Vec<_>>(),
        signature.iter().map(|(from, _)| *from).collect::<Vec<_>>()
    );
    for ((from, value), (_, prior)) in signature.iter().zip(&pending) {
        graph.anchored(*prior, &[parameters[0]]).unwrap();
        if same || *from == when_true {
            assert_eq!(value, prior);
        } else {
            let zero = graph.definition(*value).unwrap();
            assert_eq!(zero.block, when_false);
            assert!(matches!(
                zero.operation,
                Operation::Constant(ScalarConstant::Integer(0))
            ));
            assert_eq!(sources.slice(zero.origin.span()), Ok("0"));
            assert_ne!(value, prior);
        }
    }
    if same {
        assert_eq!(calls[1].block, calls[0].block);
        let named = arguments[1][0];
        assert_ne!(
            named, result,
            "same signatures do not merge independent prefix seeds"
        );
        assert_eq!(column(&graph, calls[0].block, named), signature);
        let earliest = graph
            .block(calls[0].block)
            .unwrap()
            .parameters
            .iter()
            .copied()
            .find(|parameter| column(&graph, calls[0].block, *parameter) == signature)
            .unwrap();
        assert_eq!(
            first, earliest,
            "pending associates with the first whole matching column"
        );
    } else {
        assert_ne!(
            first, result,
            "a one-edge alias cannot collapse complete columns"
        );
    }
}

fn graph_entry(function: &Function) -> &crate::ssa::model::Block {
    function.block(function.entry_block().unwrap()).unwrap()
}

pub(in crate::ssa) mod receiver {
    //! Original receiver source, complete Unit resource oracle after Legacy retirement.
    use super::super::*;
    use crate::ssa::model::{EntityType, Instruction, LoanKind};
    use lang_frontend::name_resolution::SymbolKind;

    const SOURCE: &str = "package pair\nclass Reader { fun read(text: String): Unit { val printed = println(text) } }\nfun entry(): Unit { val reader = Reader()\nval ignored = reader.read(\"receiver\0\") }";

    fn producer(function: &Function, entity: EntityId) -> (usize, &Instruction) {
        let producers = function
            .instructions
            .iter()
            .enumerate()
            .filter(|(_, instruction)| instruction.results.contains(&entity))
            .collect::<Vec<_>>();
        assert_eq!(producers.len(), 1, "one producer for {entity:?}");
        producers[0]
    }

    fn assert_receiver_contract(sources: &SourceMap, program: &Program, entry: FunctionId) {
        crate::ssa::verify::verify_program(program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let function = module.function(entry).unwrap();
        assert_eq!(
            function.blocks.len(),
            1,
            "original source has no control split"
        );
        let calls = function
            .instructions
            .iter()
            .enumerate()
            .filter(|(_, i)| {
                matches!(
                    i.operation,
                    Operation::DirectCall {
                        receiver: Some(_),
                        ..
                    }
                )
            })
            .collect::<Vec<_>>();
        let [(call_index, call)] = calls.as_slice() else {
            panic!("one instance call")
        };
        let Operation::DirectCall {
            callee,
            receiver: Some(receiver),
            arguments,
        } = &call.operation
        else {
            unreachable!()
        };
        assert_eq!(
            sources.slice(call.origin.span()),
            Ok("reader.read(\"receiver\0\")")
        );
        let source = call.origin.span().source_id();
        assert_eq!(sources.source_name(source), Ok("pair/entry.ko"));
        assert_eq!(sources.source_text(source), Ok(SOURCE));
        assert!(call.results.is_empty(), "Unit result has no owner");
        assert_eq!(arguments.len(), 1);
        assert_ne!(
            *receiver, arguments[0],
            "receiver and text have distinct loans"
        );

        let mut owners = Vec::new();
        let mut loans = Vec::new();
        for (operand, is_text) in [(*receiver, false), (arguments[0], true)] {
            let EntityId::Loan(loan) = operand else {
                panic!("Borrow ABI operand")
            };
            let (begin_index, begin) = producer(function, operand);
            let Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } = begin.operation
            else {
                panic!("original owned roots use shared loans")
            };
            let (place_index, place_instruction) = producer(function, EntityId::Place(place));
            let Operation::RootPlace { owner } = place_instruction.operation else {
                panic!("loan targets its exact owner root")
            };
            let (owner_index, creation) = producer(function, EntityId::Value(owner));
            if is_text {
                let Operation::StringLiteral { string, bytes } = &creation.operation else {
                    panic!("text owner")
                };
                assert_eq!(bytes.as_slice(), b"receiver\0");
                assert_eq!(sources.slice(creation.origin.span()), Ok("\"receiver\0\""));
                let EntityType::Value(ty) = function.entity(EntityId::Value(owner)).unwrap().ty
                else {
                    panic!("value owner")
                };
                assert_eq!(ty, *string);
                assert_eq!(module.types[ty.index()], SsaTypeKind::StringOwner);
            } else {
                assert!(matches!(creation.operation, Operation::HeapAllocate { .. }));
                assert_eq!(sources.slice(creation.origin.span()), Ok("Reader()"));
            }
            let ends = function.instructions.iter().enumerate().filter(|(_, i)|
            matches!(i.operation, Operation::BorrowEnd { loan: actual } if actual == loan))
            .collect::<Vec<_>>();
            let [(end_index, _)] = ends.as_slice() else {
                panic!("exact loan ends once")
            };
            let drops = function.instructions.iter().enumerate().filter(|(_, i)|
            matches!(i.operation, Operation::Drop { owner: actual } if actual == owner))
            .collect::<Vec<_>>();
            let [(drop_index, _)] = drops.as_slice() else {
                panic!("exact owner drops once")
            };
            assert!(owner_index < place_index && place_index < begin_index);
            assert!(
                begin_index < *call_index && *call_index < *end_index && *end_index < *drop_index
            );
            owners.push(owner);
            loans.push(loan);
        }
        assert_ne!(owners[0], owners[1]);
        let trace = function
            .instructions
            .iter()
            .filter_map(|i| match i.operation {
                Operation::HeapAllocate { .. } => Some("receiver-owner"),
                Operation::StringLiteral { .. } => Some("text-owner"),
                Operation::BorrowBegin { .. } if i.results == [EntityId::Loan(loans[0])] => {
                    Some("receiver-begin")
                }
                Operation::BorrowBegin { .. } if i.results == [EntityId::Loan(loans[1])] => {
                    Some("text-begin")
                }
                Operation::DirectCall { .. } => Some("call"),
                Operation::BorrowEnd { loan } if loan == loans[0] => Some("receiver-end"),
                Operation::BorrowEnd { loan } if loan == loans[1] => Some("text-end"),
                Operation::Drop { owner } if owner == owners[0] => Some("receiver-drop"),
                Operation::Drop { owner } if owner == owners[1] => Some("text-drop"),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            trace,
            [
                "receiver-owner",
                "receiver-begin",
                "text-owner",
                "text-begin",
                "call",
                "text-end",
                "receiver-end",
                "text-drop",
                "receiver-drop"
            ]
        );
        // This frozen source has no other operations or hidden resource-producing calls.
        assert!(function.instructions.iter().all(|i| matches!(
            i.operation,
            Operation::AggregateConstruct { .. }
                | Operation::HeapAllocate { .. }
                | Operation::RootPlace { .. }
                | Operation::BorrowBegin { .. }
                | Operation::StringLiteral { .. }
                | Operation::DirectCall { .. }
                | Operation::BorrowEnd { .. }
                | Operation::Drop { .. }
        )));
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|i| matches!(i.operation, Operation::RootPlace { .. }))
                .count(),
            2
        );
        // Exact inventories, not a positive .any() that permits extra resource events.
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|i| matches!(i.operation, Operation::BorrowBegin { .. }))
                .count(),
            2
        );
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|i| matches!(i.operation, Operation::BorrowEnd { .. }))
                .count(),
            2
        );
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|i| matches!(i.operation, Operation::Drop { .. }))
                .count(),
            2
        );
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|i| matches!(i.operation, Operation::StringLiteral { .. }))
                .count(),
            1
        );
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|i| matches!(i.operation, Operation::HeapAllocate { .. }))
                .count(),
            1
        );
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|i| matches!(i.operation, Operation::DirectCall { .. }))
                .count(),
            1
        );
        assert!(function.instructions.iter().all(|i| !matches!(
            i.operation,
            Operation::PrintString { .. }
                | Operation::StringConcat { .. }
                | Operation::Consume { .. }
        )));
        assert!(
            matches!(&function.blocks[0].terminator.as_ref().unwrap().kind,
        TerminatorKind::Return { values } if values.is_empty())
        );

        // The actual call target, not any function with a matching printed string.
        let target = module.function(*callee).unwrap();
        assert_eq!(target.blocks.len(), 1);
        assert_eq!(target.origin.span().source_id(), source);
        assert_eq!(
            sources.slice(target.origin.span()),
            Ok("fun read(text: String): Unit { val printed = println(text) }")
        );
        let print = target
            .instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::PrintString { .. }))
            .collect::<Vec<_>>();
        assert_eq!(print.len(), 1);
        assert_eq!(
            target.instructions.len(),
            1,
            "callee only prints its borrowed parameter"
        );
        assert_eq!(print[0].origin.span().source_id(), source);
        assert_eq!(sources.slice(print[0].origin.span()), Ok("println(text)"));
        let parameters = &target.blocks[0].parameters;
        assert_eq!(
            parameters.len(),
            2,
            "hidden receiver plus Borrow String argument"
        );
        let EntityId::Loan(text_parameter) = parameters[1] else {
            panic!("Borrow parameter")
        };
        assert_eq!(
            target
                .instructions
                .iter()
                .filter_map(|i| match i.operation {
                    Operation::PrintString { value } => Some(value),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            [text_parameter]
        );
        assert!(target.instructions.iter().all(|i| !matches!(
            i.operation,
            Operation::Drop { .. }
                | Operation::BorrowEnd { .. }
                | Operation::StringLiteral { .. }
                | Operation::DirectCall { .. }
                | Operation::Consume { .. }
        )));
        assert!(
            matches!(&target.blocks[0].terminator.as_ref().unwrap().kind,
        TerminatorKind::Return { values } if values.is_empty())
        );
    }

    #[test]
    fn receiver_original_source_preserves_exact_unit_owners_and_call_loans() {
        for entry_first in [false, true] {
            paired_in_order_observed(SOURCE, false, entry_first, assert_receiver_contract);
        }
        let unit = crate::native_tests::boxed_enum_tests::unit_source::UnitSource::analyze(
            "pair/entry.ko",
            SOURCE,
        )
        .expect("original MemoryDocument frontend admission");
        unit.assert_frontend_clean();
        let declaration = unit.declaration("entry", SymbolKind::Function);
        let (program, entry) = unit.lower_entry(declaration).unwrap();
        assert_receiver_contract(unit.sources(), &program, entry);
    }
}

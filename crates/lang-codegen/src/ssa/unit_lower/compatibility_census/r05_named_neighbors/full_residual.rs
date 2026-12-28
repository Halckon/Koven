//! Diagnose the actual eight remaining R05 Project actors using their full
//! original packaged sources. No new admission or forced/native route.
mod return_driver;
use super::{NAMED, UnitSource, observe, route_gate_trace, verify_program};
use crate::ssa::model::{Function, Origin};
use lang_frontend::{
    name_resolution::{DeclarationId, SymbolKind},
    parser::Expression,
    source::Span,
    type_checking::{UnitAggregateProjectionReceiver, UnitExpressionId},
};

struct Case {
    label: &'static str,
    selector: &'static str,
    replace: &'static str,
    replacement: &'static str,
    bytes: usize,
    package_sha: &'static str,
    actors: [(&'static str, usize, usize); 2],
}

const CASES: [Case; 4] = [
    Case {
        label: "r05-a",
        selector: "ordinary_named_class_ends_short_borrow_then_returns_the_actual_owning_call_result",
        replace: "inspect(n); return",
        replacement: r#"inspect(n); println("between"); return"#,
        bytes: 311,
        package_sha: "7dce317a0811d1d86ac4274d70425065dc6ad907f40872b7410c070941ffb7fc",
        actors: [("inspect", 35, 99), ("main", 214, 311)],
    },
    Case {
        label: "r05-b2",
        selector: "ordinary_two_owned_class_arguments_keep_lexical_moves_and_formal_abi_separate",
        replace: "sink(right = b, left = a)",
        replacement: r#"println("prefix"); sink(right = b, left = a)"#,
        bytes: 337,
        package_sha: "b347ae2656bbffe79528a3c5c1be9f4ece5ceaa79804c30ccd4d98aa5d285ef2",
        actors: [("sink", 52, 181), ("main", 263, 337)],
    },
    Case {
        label: "r05-b3",
        selector: "ordinary_three_owned_class_arguments_normalize_lexical_moves_and_formal_abi",
        replace: "sink(right = c, left = a, middle = b)",
        replacement: r#"println("prefix"); sink(right = c, left = a, middle = b)"#,
        bytes: 456,
        package_sha: "7d61a730860be7892b4e80d8885ae705a52d046b3a2802d3077cb1af667f8c0d",
        actors: [("sink", 72, 261), ("main", 365, 456)],
    },
    Case {
        label: "r05-c",
        selector: "ordinary_named_class_short_borrow_then_move_preserves_the_same_actual_owner",
        replace: "inspect(n); sink(n)",
        replacement: "inspect(n); inspect(n); sink(n)",
        bytes: 258,
        package_sha: "56016b39d01e76e9ea702db150ebf187fc2b378a0f97b8cd16351ee57c03d869",
        actors: [("inspect", 35, 99), ("main", 192, 258)],
    },
];

fn full_original(case: &Case) -> String {
    let marker = format!("fn {}() {{", case.selector);
    assert_eq!(NAMED.matches(marker.as_str()).count(), 1);
    let source = NAMED
        .split_once(marker.as_str())
        .unwrap()
        .1
        .split_once("let source = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    assert_eq!(source.matches(case.replace).count(), 1);
    let original = format!(
        "package app\n{}",
        source.replace(case.replace, case.replacement)
    );
    assert_eq!(original.len(), case.bytes);
    // Hash independently computed from the same source bytes in the actual
    // Project ledger. The CG diagnostics do not depend on CLI test helpers.
    println!(
        "D10-R05 full-source {} expected-package-sha={} source={original:?}",
        case.label, case.package_sha
    );
    original
}

fn within(scope: Span, site: Span) -> bool {
    scope.source_id() == site.source_id()
        && site.start() >= scope.start()
        && site.end() <= scope.end()
}

pub(in crate::ssa::unit_lower::compatibility_census) fn source_facts(
    unit: &UnitSource,
    decl: DeclarationId,
    scope: Span,
) {
    let names = unit.names().names();
    let record = &names.index().declarations()[decl.index()];
    assert_eq!(record.id(), decl);
    assert_eq!(unit.declaration_span(decl), scope);
    let source = record.source_unit();
    let typed = unit.types();
    let owned = unit.ownership();
    let ast = unit.parsed().ast();
    let signature = typed
        .signatures()
        .declaration(decl)
        .unwrap()
        .callable()
        .unwrap();
    println!("actual actor {decl:?}/{scope:?} signature={signature:?}");
    let symbol_rows = names.source_units()[source.index()].resolution().symbols();

    // Every logged fact belongs to an actual expression inside this
    // declaration. Do not derive a projection root or field by spelling.
    for (id, node) in ast.expressions().iter() {
        if !within(scope, node.span()) {
            continue;
        }
        let id = UnitExpressionId::new(source, id);
        let spelling = unit.sources().slice(node.span()).unwrap();
        if let Some(projection) = typed.aggregate_projection(id) {
            assert_eq!(projection.expression(), id);
            let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver()
            else {
                panic!("original formal/local field read has a real expression receiver")
            };
            assert_eq!(receiver.source_unit(), source);
            let receiver_node = ast.expressions().get(receiver.expression()).unwrap();
            assert!(within(scope, receiver_node.span()));
            let root = names.references_at(source, receiver_node.span());
            assert!(!root.is_empty(), "real formal/local root reference");
            let field_source = &names.source_units()[projection.field().source_unit().index()];
            let field = &field_source.resolution().symbols()[projection.field().symbol().index()];
            assert_eq!(field.id(), projection.field().symbol());
            println!(
                "  actual projection {id:?}/{spelling:?} row={projection:?} receiver={:?} references={root:?} field-span={:?}",
                unit.sources().slice(receiver_node.span()),
                field.span()
            );
        }
        if let Some(construction) = typed.construction(id) {
            println!(
                "  actual construction {id:?}/{spelling:?} row={construction:?} ownership={:?}",
                owned
                    .construction_plans()
                    .iter()
                    .filter(|row| row.construction() == id)
                    .collect::<Vec<_>>()
            );
        }
        if let Expression::If { condition, .. } = node.payload() {
            let condition = UnitExpressionId::new(source, *condition);
            let actual = ast.expressions().get(condition.expression()).unwrap();
            assert!(within(scope, actual.span()));
            println!(
                "  actual conditional {id:?} source={spelling:?} condition={condition:?}/{:?} typed={:?} outcomes={:?} syntactic={:?}",
                unit.sources().slice(actual.span()),
                typed.expression_type(condition),
                typed.ordinary_boolean_outcomes(condition),
                typed.syntactic_if_outcomes(id)
            );
        }
        if let Some(call) = typed.call(id) {
            assert_eq!(call.expression(), id);
            println!(
                "  actual call {id:?}/{spelling:?} descriptor={call:?} entered={} dispatch={:?} contracts={:?} deliveries={:?} loans={:?} ends={:?}",
                owned.call_site_was_entered(id),
                owned.call_may_dispatch(id),
                owned
                    .call_argument_contracts()
                    .iter()
                    .filter(|row| row.call() == id)
                    .collect::<Vec<_>>(),
                owned
                    .value_deliveries()
                    .iter()
                    .filter(|row| row.call() == id)
                    .collect::<Vec<_>>(),
                owned
                    .loans()
                    .iter()
                    .filter(|row| row.call() == id)
                    .collect::<Vec<_>>(),
                owned
                    .direct_call_loan_ends()
                    .iter()
                    .filter(|row| row.loan().call() == id)
                    .collect::<Vec<_>>()
            );
        }
    }
    println!(
        "  actual bindings={:?} formations={:?} drops={:?}",
        owned
            .bindings()
            .iter()
            .filter(|row| within(scope, row.declaration_span()))
            .collect::<Vec<_>>(),
        owned
            .formed_owned_locals()
            .iter()
            .filter(|root| root.source_unit() == source
                && within(scope, symbol_rows[root.symbol().index()].span()))
            .collect::<Vec<_>>(),
        owned
            .drops()
            .iter()
            .filter(|row| within(scope, row.value_origin()))
            .collect::<Vec<_>>()
    );
}

pub(in crate::ssa::unit_lower::compatibility_census) fn physical(
    unit: &UnitSource,
    function: &Function,
) {
    println!(
        "  actual physical function={:?} origin={:?}",
        function.id, function.origin
    );
    for block in &function.blocks {
        println!(
            "  actual block {:?} parameters={:?}",
            block.id, block.parameters
        );
        for id in &block.instructions {
            let row = function
                .instruction(*id)
                .expect("physical instruction in real block");
            println!(
                "    actual {:?} source={:?} results={:?}",
                row.operation,
                unit.sources().slice(row.origin.span()),
                row.results
            );
        }
        println!("    actual term={:?}", block.terminator);
    }
}

#[test]
#[ignore = "D10-R05 full Project-source residual actual gate diagnosis (not native replay)"]
fn original_full_r05_sources_report_remaining_callers_and_callees() {
    for case in &CASES {
        let source = full_original(case);
        for (layout, analyze) in [UnitSource::analyze_rooted, UnitSource::analyze]
            .into_iter()
            .enumerate()
        {
            let unit = analyze("app/main.ko", &source).expect("full original legal source");
            unit.assert_frontend_clean();
            assert_eq!(
                unit.sources().source_text(unit.parsed().source_id()),
                Ok(source.as_str())
            );
            let entry_decl = unit.declaration("main", SymbolKind::Function);
            let actors = case.actors.map(|(name, start, end)| {
                let decl = unit.declaration(name, SymbolKind::Function);
                let span = unit.declaration_span(decl);
                assert_eq!(span.source_id(), unit.parsed().source_id());
                assert_eq!(
                    (span.start(), span.end()),
                    (start, end),
                    "exact actual Project actor span"
                );
                source_facts(&unit, decl, span);
                (name, decl, span)
            });
            let expected = actors.map(|(name, _, span)| (name, span.start(), span.end()));
            route_gate_trace::observe(&expected, || {
                // One ordinary lower for both actors, never relower one actor
                // in isolation or force Compatibility. Whole SSA and LLVM.
                let (lowered, routes) = observe(|| unit.lower_entry(entry_decl));
                let (program, entry) = lowered.expect("full original emitted");
                verify_program(&program).expect("actual valid SSA");
                crate::llvm::render_verified_program(&program).expect("actual valid LLVM");
                let functions = || program.modules.iter().flat_map(|module| &module.functions);
                let actual = actors.map(|(name, decl, span)| {
                    let [function] = functions()
                        .filter(|function| function.origin == Origin::Source(span))
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one real source-qualified actor {name}/{decl:?}/{span:?}");
                    };
                    if decl == entry_decl {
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
                    assert!(matches!(
                        route,
                        "refine" | "compatibility" | "legacy-no-refine-entry"
                    ));
                    println!(
                        "D10-R05 full actor {} rooted={} {} {span:?} actual-route={route}",
                        case.label,
                        layout == 0,
                        name
                    );
                    physical(&unit, function);
                    (name, span, route)
                });
                route_gate_trace::verify(|name, start, end| {
                    let [(.., span, route)] = actual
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
}

/// Authenticate only the newly nominated inspect (A/C) on the previously
/// observed complete Project-derived sources, not the other residual actors.
#[test]
#[ignore = "D10 R05 exact Shared inspect physical Refine"]
fn original_r05_shared_inspect_refines_actual_field_and_true_output() {
    for case in [&CASES[0], &CASES[3]] {
        let source = full_original(case);
        for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
            let unit = analyze("app/main.ko", &source).unwrap();
            unit.assert_frontend_clean();
            let inspect = unit.declaration("inspect", SymbolKind::Function);
            let span = unit.declaration_span(inspect);
            assert_eq!((span.start(), span.end()), (35, 99));
            let main = unit.declaration("main", SymbolKind::Function);
            let (lowered, routes) = observe(|| unit.lower_entry(main));
            let (program, entry) = lowered.unwrap();
            verify_program(&program).unwrap();
            crate::llvm::render_verified_program(&program).unwrap();
            let module = program.module(entry.module()).unwrap();
            let [row] = module
                .functions
                .iter()
                .filter(|f| f.origin == Origin::Source(span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique source-qualified inspect");
            };
            let key = (row.name.clone(), span.start(), span.end());
            assert_eq!(
                routes
                    .iter()
                    .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                    .collect::<Vec<_>>(),
                ["refine"]
            );
            assert_inspect(&unit, row);
        }
    }
}

fn assert_inspect(unit: &UnitSource, f: &Function) {
    use crate::ssa::model::{
        ComparisonOperator, EntityId, LoanKind, Operation, ScalarConstant, TerminatorKind,
    };
    let entry = f.block(f.entry_block().unwrap()).unwrap();
    let [EntityId::Loan(incoming)] = entry.parameters.as_slice() else {
        panic!("one actual imported Shared formal");
    };
    let ops = |ids: &[crate::ssa::model::InstructionId]| {
        ids.iter()
            .map(|id| f.instruction(*id).unwrap())
            .collect::<Vec<_>>()
    };
    let header = ops(&entry.instructions);
    let [field, literal, compare] = header.as_slice() else {
        panic!("exact non-consuming scalar condition");
    };
    assert_eq!(
        field.operation,
        Operation::HeapFieldRead {
            receiver: *incoming,
            field: 0
        }
    );
    assert_eq!(unit.sources().slice(field.origin.span()), Ok("n.n"));
    let [EntityId::Value(value)] = field.results.as_slice() else {
        panic!("actual copied Int field");
    };
    assert_eq!(
        literal.operation,
        Operation::Constant(ScalarConstant::Integer(7))
    );
    assert_eq!(unit.sources().slice(literal.origin.span()), Ok("7"));
    let [EntityId::Value(seven)] = literal.results.as_slice() else {
        panic!("actual Int literal");
    };
    assert_eq!(
        compare.operation,
        Operation::Compare {
            operator: ComparisonOperator::Equal,
            left: *value,
            right: *seven
        }
    );
    assert_eq!(unit.sources().slice(compare.origin.span()), Ok("n.n == 7"));
    let [EntityId::Value(condition)] = compare.results.as_slice() else {
        panic!("actual Bool");
    };
    let TerminatorKind::Conditional {
        condition: actual,
        when_true,
        when_false,
    } = &entry.terminator.as_ref().unwrap().kind
    else {
        panic!("exact ordinary conditional");
    };
    assert_eq!(actual, condition);
    assert_ne!(when_true.target, when_false.target);

    // Follow true/false physical branch paths to an ordinary return.
    // Each may contain empty bridge blocks; no other effect/conditional.
    let path = |mut block| {
        let mut visited = std::collections::BTreeSet::new();
        let mut operations = Vec::new();
        loop {
            assert!(visited.insert(block), "no path cycle");
            let actual = f.block(block).unwrap();
            operations.extend(ops(&actual.instructions));
            let term = actual.terminator.as_ref().unwrap();
            assert!(term.abort.is_none());
            match &term.kind {
                TerminatorKind::Branch(edge) => block = edge.target,
                TerminatorKind::Return { values } if values.is_empty() => return operations,
                _ => panic!("actual branch must return Unit"),
            }
        }
    };
    let truth = path(when_true.target);
    let falsehood = path(when_false.target);
    assert!(
        falsehood.is_empty(),
        "false path must not print or retire the incoming loan"
    );
    let [literal, root, begin, print, end, drop] = truth.as_slice() else {
        panic!("true path exact independent literal output");
    };
    assert!(
        matches!(&literal.operation,Operation::StringLiteral{bytes,..} if bytes.as_slice()==b"seen")
    );
    assert_eq!(unit.sources().slice(literal.origin.span()), Ok(r#""seen""#));
    let [EntityId::Value(owner)] = literal.results.as_slice() else {
        panic!("literal owner");
    };
    assert_eq!(root.operation, Operation::RootPlace { owner: *owner });
    let [EntityId::Place(place)] = root.results.as_slice() else {
        panic!("literal place");
    };
    assert_eq!(
        begin.operation,
        Operation::BorrowBegin {
            place: *place,
            kind: LoanKind::Shared
        }
    );
    let [EntityId::Loan(loan)] = begin.results.as_slice() else {
        panic!("actual literal loan");
    };
    assert_ne!(loan, incoming);
    assert_eq!(print.operation, Operation::PrintString { value: *loan });
    assert_eq!(
        unit.sources().slice(print.origin.span()),
        Ok(r#"println("seen")"#)
    );
    assert_eq!(end.operation, Operation::BorrowEnd { loan: *loan });
    assert_eq!(drop.operation, Operation::Drop { owner: *owner });
    assert_eq!(
        f.instructions
            .iter()
            .filter(|row| matches!(row.operation, Operation::BorrowEnd { .. }))
            .count(),
        1
    );
    assert_eq!(
        f.instructions
            .iter()
            .filter(|row| matches!(row.operation, Operation::Drop { .. }))
            .count(),
        1
    );
    // No unreachable additional effects or unaccounted field reads.
    assert_eq!(f.instructions.len(), 9);
}

#[test]
#[ignore = "D10 R05 exact two/three Owned field sinks physical Refine"]
fn original_r05_owned_sinks_refine_each_actual_field_and_branch() {
    for (case, names, numbers) in [
        (&CASES[1], &["left", "right"][..], &[7, 9][..]),
        (&CASES[2], &["left", "middle", "right"][..], &[7, 8, 9][..]),
    ] {
        let source = full_original(case);
        for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
            let unit = analyze("app/main.ko", &source).unwrap();
            unit.assert_frontend_clean();
            let sink = unit.declaration("sink", SymbolKind::Function);
            let span = unit.declaration_span(sink);
            assert_eq!(
                (span.start(), span.end()),
                (case.actors[0].1, case.actors[0].2)
            );
            let main = unit.declaration("main", SymbolKind::Function);
            let (lowered, routes) = observe(|| unit.lower_entry(main));
            let (program, entry) = lowered.unwrap();
            verify_program(&program).unwrap();
            crate::llvm::render_verified_program(&program).unwrap();
            let module = program.module(entry.module()).unwrap();
            let [row] = module
                .functions
                .iter()
                .filter(|f| f.origin == Origin::Source(span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact authored sink")
            };
            let key = (row.name.clone(), span.start(), span.end());
            assert_eq!(
                routes
                    .iter()
                    .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                    .collect::<Vec<_>>(),
                ["refine"]
            );
            // The complete bounded truth table also inspects false-only paths,
            // rather than relying on the original all-true native stdout.
            assert_eq!(
                row.instructions.len(),
                names.len() * 13,
                "all physical effects accounted for"
            );
            for mask in 0..(1 << names.len()) {
                assert_owned_sink_path(&unit, row, names, numbers, mask);
            }
        }
    }
}

fn assert_owned_sink_path(
    unit: &UnitSource,
    f: &Function,
    names: &[&str],
    numbers: &[i128],
    mask: usize,
) {
    use crate::ssa::model::{
        ComparisonOperator, EntityId, LoanKind, Operation, ScalarConstant, TerminatorKind,
    };
    let entry = f.block(f.entry_block().unwrap()).unwrap();
    let mut live = entry.parameters.clone();
    assert_eq!(live.len(), names.len());
    assert!(live.iter().all(|id| matches!(id, EntityId::Value(_))));
    assert_eq!(
        live.iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        names.len()
    );
    let mut block = entry.id;
    let mut visited = std::collections::BTreeSet::new();
    let ops = |ids: &[crate::ssa::model::InstructionId]| {
        ids.iter()
            .map(|id| f.instruction(*id).unwrap())
            .collect::<Vec<_>>()
    };
    // Each physical edge transports exactly the still-live formal owners,
    // in whatever block-parameter layout the real emitter selected.
    let transport = |edge: &crate::ssa::model::Edge, live: &mut Vec<EntityId>| {
        let target = f.block(edge.target).unwrap();
        assert_eq!(edge.arguments.len(), live.len());
        assert_eq!(target.parameters.len(), live.len());
        let mut seen = std::collections::BTreeSet::new();
        for owner in live.iter_mut() {
            let [position] = edge
                .arguments
                .iter()
                .enumerate()
                .filter_map(|(i, id)| (*id == *owner).then_some(i))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one custody edge operand")
            };
            assert!(seen.insert(position));
            *owner = target.parameters[position];
            assert!(matches!(owner, EntityId::Value(_)));
        }
        edge.target
    };
    let mut index = 0;
    let mut pending_output = None;
    loop {
        assert!(visited.insert(block), "no cycle in bounded sink");
        let actual = f.block(block).unwrap();
        let term = actual.terminator.as_ref().unwrap();
        assert!(term.abort.is_none());
        let operations = ops(&actual.instructions);
        let mut remaining = operations.as_slice();
        if !remaining.is_empty()
            && let Some(previous) = pending_output.take()
        {
            // The actual true arm starts with one independent literal; its
            // Shared loan must end before retiring the literal's owner.
            let [literal, root, begin, print, end, drop, rest @ ..] = remaining else {
                panic!("true branch literal output")
            };
            let label: &str = names[previous];
            assert!(
                matches!(&literal.operation, Operation::StringLiteral { bytes,.. } if bytes.as_slice()==label.as_bytes())
            );
            assert_eq!(
                unit.sources().slice(literal.origin.span()).unwrap(),
                format!("\"{label}\"")
            );
            let [EntityId::Value(value)] = literal.results.as_slice() else {
                panic!("literal owner")
            };
            assert_eq!(root.operation, Operation::RootPlace { owner: *value });
            let [EntityId::Place(place)] = root.results.as_slice() else {
                panic!("literal place")
            };
            assert_eq!(
                begin.operation,
                Operation::BorrowBegin {
                    place: *place,
                    kind: LoanKind::Shared
                }
            );
            let [EntityId::Loan(loan)] = begin.results.as_slice() else {
                panic!("literal loan")
            };
            assert_eq!(print.operation, Operation::PrintString { value: *loan });
            assert_eq!(
                unit.sources().slice(print.origin.span()).unwrap(),
                format!("println(\"{label}\")")
            );
            assert_eq!(end.operation, Operation::BorrowEnd { loan: *loan });
            assert_eq!(drop.operation, Operation::Drop { owner: *value });
            remaining = rest;
        }
        if let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &term.kind
        {
            assert!(
                pending_output.is_none(),
                "true edge must print before next condition"
            );
            assert!(index < names.len());
            let EntityId::Value(owner) = live.remove(0) else {
                panic!("actual owned formal")
            };
            let [root, begin, field, end, drop, literal, compare] = remaining else {
                panic!("exact owner short read then drop before conditional: {remaining:?}")
            };
            assert_eq!(root.operation, Operation::RootPlace { owner });
            let [EntityId::Place(place)] = root.results.as_slice() else {
                panic!("formal place")
            };
            assert_eq!(
                begin.operation,
                Operation::BorrowBegin {
                    place: *place,
                    kind: LoanKind::Shared
                }
            );
            let [EntityId::Loan(loan)] = begin.results.as_slice() else {
                panic!("short field loan")
            };
            assert_eq!(
                field.operation,
                Operation::HeapFieldRead {
                    receiver: *loan,
                    field: 0
                }
            );
            assert_eq!(
                unit.sources().slice(field.origin.span()).unwrap(),
                format!("{}.n", names[index])
            );
            let [EntityId::Value(read)] = field.results.as_slice() else {
                panic!("copied Int")
            };
            assert_eq!(end.operation, Operation::BorrowEnd { loan: *loan });
            assert_eq!(drop.operation, Operation::Drop { owner });
            assert_eq!(unit.sources().slice(drop.origin.span()), Ok(names[index]));
            assert_eq!(
                literal.operation,
                Operation::Constant(ScalarConstant::Integer(numbers[index]))
            );
            let [EntityId::Value(expected)] = literal.results.as_slice() else {
                panic!("actual integer")
            };
            assert_eq!(
                compare.operation,
                Operation::Compare {
                    operator: ComparisonOperator::Equal,
                    left: *read,
                    right: *expected
                }
            );
            assert_eq!(compare.results, [EntityId::Value(*condition)]);
            assert_ne!(when_true.target, when_false.target);
            let truth = (mask & (1 << index)) != 0;
            if truth {
                pending_output = Some(index);
            }
            index += 1;
            block = transport(if truth { when_true } else { when_false }, &mut live);
        } else {
            assert!(
                remaining.is_empty(),
                "false/bridge/return must have no other effects"
            );
            match &term.kind {
                TerminatorKind::Branch(edge) => block = transport(edge, &mut live),
                TerminatorKind::Return { values } if values.is_empty() => {
                    assert_eq!(index, names.len());
                    assert!(
                        pending_output.is_none(),
                        "true edge cannot skip its literal"
                    );
                    assert!(live.is_empty());
                    return;
                }
                _ => panic!("ordinary conditional sink exit"),
            }
        }
    }
}

/// Reuse the three already observed canonical drivers without introducing a
/// different native program. A's result custody is deliberately separate.
#[test]
#[ignore = "D10 R05 local owner drivers default physical Refine"]
fn original_r05_local_owner_drivers_refine_exact_constructor_moves() {
    for (case, constructors, numbers, invocation) in [
        (&CASES[1], &["A(7)", "B(9)"][..], &[7, 9][..], "f(a, b)"),
        (
            &CASES[2],
            &["A(7)", "B(8)", "C(9)"][..],
            &[7, 8, 9][..],
            "f(a, b, c)",
        ),
        (&CASES[3], &["Node(7)"][..], &[7][..], "f(node)"),
    ] {
        let source = full_original(case);
        for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
            let unit = analyze("app/main.ko", &source).unwrap();
            unit.assert_frontend_clean();
            let main = unit.declaration("main", SymbolKind::Function);
            let span = unit.declaration_span(main);
            assert_eq!(
                (span.start(), span.end()),
                (case.actors[1].1, case.actors[1].2)
            );
            let target = unit.declaration("f", SymbolKind::Function);
            let target_span = unit.declaration_span(target);
            let (lowered, routes) = observe(|| unit.lower_entry(main));
            let (program, entry) = lowered.unwrap();
            verify_program(&program).unwrap();
            crate::llvm::render_verified_program(&program).unwrap();
            let module = program.module(entry.module()).unwrap();
            let [row] = module
                .functions
                .iter()
                .filter(|f| f.origin == Origin::Source(span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact authored main")
            };
            let [callee] = module
                .functions
                .iter()
                .filter(|f| f.origin == Origin::Source(target_span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact authored f")
            };
            assert_eq!(row.id, entry);
            for (actual, scope) in [(row, span), (callee, target_span)] {
                let key = (actual.name.clone(), scope.start(), scope.end());
                assert_eq!(
                    routes
                        .iter()
                        .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                        .collect::<Vec<_>>(),
                    ["refine"]
                );
            }
            assert_local_owner_driver(&unit, row, callee.id, constructors, numbers, invocation);
        }
    }
}

fn assert_local_owner_driver(
    unit: &UnitSource,
    f: &Function,
    callee: crate::ssa::model::FunctionId,
    constructors: &[&str],
    numbers: &[i128],
    invocation: &str,
) {
    use crate::ssa::model::{EntityId, LoanKind, Operation, ScalarConstant, TerminatorKind};
    let entry = f.block(f.entry_block().unwrap()).unwrap();
    assert!(entry.parameters.is_empty());
    let mut visited = std::collections::BTreeSet::new();
    let mut physical = Vec::new();
    let mut block = entry;
    loop {
        assert!(visited.insert(block.id));
        physical.extend(
            block
                .instructions
                .iter()
                .map(|id| f.instruction(*id).unwrap()),
        );
        let term = block.terminator.as_ref().unwrap();
        assert!(term.abort.is_none());
        match &term.kind {
            TerminatorKind::Branch(edge) => {
                assert!(edge.arguments.is_empty());
                block = f.block(edge.target).unwrap();
                assert!(block.parameters.is_empty());
            }
            TerminatorKind::Return { values } if values.is_empty() => break,
            _ => panic!("exact linear driver"),
        }
    }
    assert_eq!(physical.len(), f.instructions.len());
    let (creation, rest) = physical.split_at(3 * constructors.len());
    let mut owners = Vec::new();
    for ((chunk, source), number) in creation.chunks_exact(3).zip(constructors).zip(numbers) {
        let [constant, aggregate, heap] = chunk else {
            panic!("one actual scalar constructor")
        };
        assert_eq!(
            constant.operation,
            Operation::Constant(ScalarConstant::Integer(*number))
        );
        let [EntityId::Value(value)] = constant.results.as_slice() else {
            panic!("actual literal value")
        };
        assert!(
            matches!(&aggregate.operation,Operation::AggregateConstruct{fields,..} if fields.as_slice()==[*value])
        );
        let [EntityId::Value(payload)] = aggregate.results.as_slice() else {
            panic!("actual aggregate payload")
        };
        assert!(
            matches!(heap.operation,Operation::HeapAllocate {payload:actual,..} if actual==*payload)
        );
        let [EntityId::Value(owner)] = heap.results.as_slice() else {
            panic!("actual owner allocation")
        };
        assert_eq!(unit.sources().slice(aggregate.origin.span()), Ok(*source));
        assert_eq!(unit.sources().slice(heap.origin.span()), Ok(*source));
        assert!(!owners.contains(&EntityId::Value(*owner)));
        owners.push(EntityId::Value(*owner));
    }
    let [call, literal, root, begin, print, end, drop] = rest else {
        panic!("one direct move + one literal output")
    };
    assert_eq!(
        call.operation,
        Operation::DirectCall {
            callee,
            receiver: None,
            arguments: owners.clone()
        }
    );
    assert!(call.results.is_empty());
    assert_eq!(unit.sources().slice(call.origin.span()), Ok(invocation));
    assert!(
        matches!(&literal.operation,Operation::StringLiteral{bytes,..} if bytes.as_slice()==b"after")
    );
    let [EntityId::Value(value)] = literal.results.as_slice() else {
        panic!("independent literal owner")
    };
    assert!(!owners.contains(&EntityId::Value(*value)));
    assert_eq!(root.operation, Operation::RootPlace { owner: *value });
    let [EntityId::Place(place)] = root.results.as_slice() else {
        panic!("literal place")
    };
    assert_eq!(
        begin.operation,
        Operation::BorrowBegin {
            place: *place,
            kind: LoanKind::Shared
        }
    );
    let [EntityId::Loan(loan)] = begin.results.as_slice() else {
        panic!("literal loan")
    };
    assert_eq!(print.operation, Operation::PrintString { value: *loan });
    assert_eq!(end.operation, Operation::BorrowEnd { loan: *loan });
    assert_eq!(drop.operation, Operation::Drop { owner: *value });
    assert_eq!(
        unit.sources().slice(print.origin.span()),
        Ok(r#"println("after")"#)
    );
}

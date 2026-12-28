//! D10-R05: diagnose the four exact previously retained named-owner controls.
use super::{UnitSource, observe};
use crate::ssa::{
    model::{Operation, Origin},
    refine::route_gate_trace,
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::SymbolKind,
    source::Span,
    type_checking::{UnitCallTarget, UnitExpressionId},
};

const NAMED: &str = include_str!("../../refine_subset_tests/named_class_borrow.rs");

struct Case {
    name: &'static str,
    selector: &'static str,
    replace: &'static str,
    replacement: &'static str,
    expected_bytes: usize,
    // Physical direct calls expected in source order; intrinsic println is
    // logged from actual typed and physical rows, not assumed a DirectCall.
    direct: &'static [&'static str],
}

fn original(case: &Case) -> String {
    let marker = format!("fn {}() {{", case.selector);
    assert_eq!(NAMED.matches(marker.as_str()).count(), 1);
    let section = NAMED.split_once(marker.as_str()).unwrap().1;
    let source = section
        .split_once("let source = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    assert_eq!(source.matches(case.replace).count(), 1);
    // This exactly mirrors each retained old test's replacement, trimmed
    // entry f, and routing::routes_from_entry's package p prefix.
    let amended = source.replace(case.replace, case.replacement);
    let text = format!("package p\n{}", amended.split_once("fun main").unwrap().0);
    assert_eq!(text.len(), case.expected_bytes);
    text
}

#[test]
#[ignore = "D10-R05 original named-owner actual route/ownership diagnosis"]
fn original_named_owner_neighbors_report_actual_route_and_receipts() {
    // The exact packaged originals were independently SHA-256 checked:
    // repeated borrow: 2aaefbdbbedf5ceb1a0bada717e66276b1a0f9fbee98fef8126ab4228ab072ee
    // owning return: 258c38769a4eb03b411e506ac2435251e3fe6dc6f07fe5e0bbb01c15257f5789
    // two owners: b8f786566daa1ce257f7651ca553e7edce2648ba68c0778bd545618a5970770e
    // three owners: 0f66848d11e73c9d1a2ac9fa31fd3a311b5b48482c25fdf53a72444bf454e11a
    let cases = [
        Case {
            name: "repeat-short-borrow",
            selector: "ordinary_named_class_short_borrow_then_move_preserves_the_same_actual_owner",
            replace: "inspect(n); sink(n)",
            replacement: "inspect(n); inspect(n); sink(n)",
            expected_bytes: 190,
            direct: &["inspect", "inspect", "sink"],
        },
        Case {
            name: "borrow-output-own-return",
            selector: "ordinary_named_class_ends_short_borrow_then_returns_the_actual_owning_call_result",
            replace: "inspect(n); return",
            replacement: r#"inspect(n); println("between"); return"#,
            expected_bytes: 212,
            direct: &["inspect", "through"],
        },
        Case {
            name: "two-owners-prefix",
            selector: "ordinary_two_owned_class_arguments_keep_lexical_moves_and_formal_abi_separate",
            replace: "sink(right = b, left = a)",
            replacement: r#"println("prefix"); sink(right = b, left = a)"#,
            expected_bytes: 261,
            direct: &["sink"],
        },
        Case {
            name: "three-owners-prefix",
            selector: "ordinary_three_owned_class_arguments_normalize_lexical_moves_and_formal_abi",
            replace: "sink(right = c, left = a, middle = b)",
            replacement: r#"println("prefix"); sink(right = c, left = a, middle = b)"#,
            expected_bytes: 363,
            direct: &["sink"],
        },
    ];
    for case in cases {
        let source = original(&case);
        for (layout, analyze) in [UnitSource::analyze_rooted, UnitSource::analyze]
            .into_iter()
            .enumerate()
        {
            let rooted = layout == 0;
            let unit = analyze("p/main.ko", &source).expect("original legal neighbor");
            unit.assert_frontend_clean();
            let decl = unit.declaration("f", SymbolKind::Function);
            let span = unit.declaration_span(decl);
            let record = &unit.names().names().index().declarations()[decl.index()];
            let owned = unit.ownership();
            let ast = unit.parsed().ast();
            let within = |at: Span| {
                at.source_id() == span.source_id()
                    && at.start() >= span.start()
                    && at.end() <= span.end()
            };
            let mut calls = ast
                .expressions()
                .iter()
                .filter_map(|(id, node)| {
                    let id = UnitExpressionId::new(record.source_unit(), id);
                    let descriptor = unit.types().call(id)?;
                    within(node.span()).then_some((node.span(), id, descriptor))
                })
                .collect::<Vec<_>>();
            calls.sort_by_key(|(at, _, _)| (at.start(), at.end()));
            let mut direct = Vec::new();
            for &(at, id, call) in &calls {
                println!(
                    "D10-R05 {} rooted={rooted} actual-call {:?} descriptor={call:?} dispatch={:?} contracts={:?} deliveries={:?} loans={:?} ends={:?}",
                    case.name,
                    unit.sources().slice(at),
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
                        .collect::<Vec<_>>(),
                );
                if !call.prints_line()
                    && let UnitCallTarget::Declaration(target) = call.target()
                {
                    let d = &unit.names().names().index().declarations()[target.index()];
                    assert_eq!(d.id(), target);
                    assert_eq!(d.source_unit(), record.source_unit());
                    direct.push((at, d.name(), unit.declaration_span(target)));
                }
            }
            assert_eq!(
                direct.iter().map(|(_, name, _)| *name).collect::<Vec<_>>(),
                case.direct
            );
            println!(
                "D10-R05 {} rooted={rooted} actual-scoped-drops={:?}",
                case.name,
                owned
                    .drops()
                    .iter()
                    .filter(|row| within(row.value_origin()))
                    .collect::<Vec<_>>()
            );
            route_gate_trace::observe(&[(case.name, span.start(), span.end())], || {
                let (lowered, routes) = observe(|| unit.lower_entry(decl));
                let (program, entry) = lowered.unwrap_or_else(|error| {
                    panic!(
                        "D10-R05 {} rooted={rooted} actual first-lowering failure {error:?}",
                        case.name
                    )
                });
                verify_program(&program).expect("actual valid SSA");
                crate::llvm::render_verified_program(&program).expect("actual valid LLVM");
                let function = program
                    .module(entry.module())
                    .unwrap()
                    .function(entry)
                    .unwrap();
                assert_eq!(function.origin, Origin::Source(span));
                let functions = || program.modules.iter().flat_map(|module| &module.functions);
                let key = (function.name.clone(), span.start(), span.end());
                assert_eq!(
                    functions()
                        .filter(|f| (
                            f.name.as_str(),
                            f.origin.span().start(),
                            f.origin.span().end()
                        ) == (key.0.as_str(), key.1, key.2))
                        .count(),
                    1
                );
                let [route] = routes
                    .iter()
                    .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                    .collect::<Vec<_>>()[..]
                else {
                    panic!(
                        "D10-R05 {} rooted={rooted} actual route unclassified or ambiguous for original f: {routes:?}",
                        case.name
                    )
                };
                assert!(matches!(
                    route,
                    "refine" | "compatibility" | "legacy-no-refine-entry"
                ));
                for (at, spelling, target_span) in &direct {
                    let [target] = functions()
                        .filter(|f| f.origin == Origin::Source(*target_span))
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one exact authored direct target {spelling}")
                    };
                    let [inst] = function.instructions.iter().filter(|row|
                        row.origin == Origin::Source(*at)
                            && matches!(row.operation, Operation::DirectCall { callee, receiver: None, .. } if callee == target.id)
                    ).collect::<Vec<_>>()[..] else {
                        panic!("one physical authored {spelling} call at {at:?}")
                    };
                    println!(
                        "D10-R05 {} rooted={rooted} actual-direct {spelling} {inst:?}",
                        case.name
                    );
                }
                for block in &function.blocks {
                    println!(
                        "D10-R05 {} rooted={rooted} actual-block {:?} parameters={:?}",
                        case.name, block.id, block.parameters
                    );
                    for id in &block.instructions {
                        let row = function.instruction(*id).unwrap();
                        println!(
                            "  actual {:?} source={:?} results={:?}",
                            row.operation,
                            unit.sources().slice(row.origin.span()),
                            row.results
                        );
                    }
                    println!("  actual term={:?}", block.terminator);
                }
                route_gate_trace::verify(|asset, start, end| {
                    assert_eq!((asset, start, end), (case.name, span.start(), span.end()));
                    (span, route)
                });
            });
        }
    }
}

mod borrow_output_return;
pub(super) mod full_residual;
mod owner_prefixes;
mod repeated_borrow;

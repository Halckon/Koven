//! Actual ordinary route classification for two historically excluded legal shapes.
//! Their existing semantics/ABI/native oracles remain independent and unchanged.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::{model::Origin, verify::verify_program};

fn exact_literal<'a>(text: &'a str, marker: &str) -> &'a str {
    text.split_once(marker)
        .expect("original fixture marker")
        .1
        .split_once("\"#;")
        .expect("original raw fixture end")
        .0
}

fn replace_once(text: &str, old: &str, new: &str) -> String {
    assert_eq!(
        text.matches(old).count(),
        1,
        "original transformation {old}"
    );
    text.replacen(old, new, 1)
}

fn same_root() -> String {
    let tests = include_str!("../../loan_receipt_borrowed_tests/two_imported_roots.rs");
    let original = tests
        .split_once("fn ordinary_two_root_sequence_proves_one_literal_value_call_per_root()")
        .unwrap()
        .1;
    let source = exact_literal(original, "let source = r#\"");
    // The old same_root neighbor uses two Value calls to the same Shared root.
    replace_once(
        source,
        "right.touchValue(13); left.touch()",
        "right.touch(); left.touchValue(11)",
    )
}

fn deeper_factory() -> String {
    let fixture = include_str!("../../refine_subset_tests/scalar/constructor_overwrite.rs");
    let source = exact_literal(fixture, "const OVERWRITE_SOURCE: &str = r#\"");
    let source = replace_once(
        source,
        "fun observe",
        r#"fun three(): Int { println("operand"); return 3 }
fun make(own n: Int): Node { if (n == 7) { println("rhs") }; return Node() }
fun observe"#,
    );
    let source = replace_once(&source, "x = Node()", "x = make(three() + 4)");
    let value_input = replace_once(
        &source,
        "fun three(): Int",
        "fun three(own input: Int): Int",
    );
    let value_input = replace_once(&value_input, "return 3 }", "return input }");
    let value_input = replace_once(&value_input, "three() + 4", "three(3) + 4");
    let nested_input = replace_once(
        &value_input,
        "fun three(",
        r#"fun pick(): Int { println("pick"); return 3 }
fun three("#,
    );
    let nested_input = replace_once(&nested_input, "three(3) + 4", "three(pick()) + 4");
    let deeper_input = replace_once(
        &nested_input,
        "fun pick(): Int",
        "fun pick(own value: Int): Int",
    );
    let deeper_input = replace_once(
        &deeper_input,
        "println(\"pick\"); return 3",
        "println(\"pick\"); return value",
    );
    replace_once(&deeper_input, "three(pick())", "three(pick(3))")
}

#[test]
fn original_excluded_receiver_and_factory_neighbors_report_actual_ordinary_routes() {
    let mut failures = Vec::new();
    let mut verified = 0;
    for (case, path, text, entry, target) in [
        ("same-root", "two_roots.ko", same_root(), "entry", "run"),
        (
            "deeper-factory",
            "computed-overwrite.ko",
            deeper_factory(),
            "main",
            "f",
        ),
    ] {
        for rooted in [true, false] {
            let analyzed = if rooted {
                UnitSource::analyze_rooted(path, &text)
            } else {
                UnitSource::analyze(path, &text)
            };
            let unit = match analyzed {
                Ok(unit) => unit,
                Err(error) => {
                    println!(
                        "ordinary-neighbor\t{case}\t{rooted}\tfrontend-rejected\t{:?}",
                        error.report
                    );
                    failures.push((case, rooted, "frontend-rejected"));
                    continue;
                }
            };
            unit.assert_frontend_clean();
            assert_eq!(
                unit.sources().source_text(unit.parsed().source_id()),
                Ok(text.as_str())
            );
            let declaration = unit.declaration(target, SymbolKind::Function);
            let span = unit.declaration_span(declaration);
            let origin = Origin::Source(span);
            let (lowered, routes) =
                observe(|| unit.lower_entry(unit.declaration(entry, SymbolKind::Function)));
            let (program, actual_entry) = match lowered {
                Ok(value) => value,
                Err(error) => {
                    println!(
                        "ordinary-neighbor\t{case}\t{rooted}\tlowering-rejected\t{error:?}\tcompleted-partial={routes:?}"
                    );
                    failures.push((case, rooted, "lowering-rejected"));
                    continue;
                }
            };
            if let Err(error) = verify_program(&program) {
                println!("ordinary-neighbor\t{case}\t{rooted}\tssa-invalid\t{error:?}");
                failures.push((case, rooted, "ssa-invalid"));
                continue;
            }
            if let Err(error) =
                crate::llvm::render_verified_program_with_entry(&program, actual_entry)
            {
                println!("ordinary-neighbor\t{case}\t{rooted}\tllvm-invalid\t{error:?}");
                failures.push((case, rooted, "llvm-invalid"));
                continue;
            }
            let module = program.module(actual_entry.module()).unwrap();
            let functions = module
                .functions
                .iter()
                .filter(|f| f.origin == origin)
                .collect::<Vec<_>>();
            let [function] = functions.as_slice() else {
                println!(
                    "ordinary-neighbor\t{case}\t{rooted}\tsource-instance-unavailable\tcount={}\t{span:?}\t{routes:?}",
                    functions.len()
                );
                failures.push((case, rooted, "source-instance-unavailable"));
                continue;
            };
            let key = (function.name.clone(), span.start(), span.end());
            let completed = routes
                .iter()
                .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            let route = match completed.as_slice() {
                [] => "unclassified",
                [route] => *route,
                _ => panic!("ambiguous actual route for {case}: {completed:?}"),
            };
            println!(
                "ordinary-neighbor\t{case}\t{rooted}\tverified-route={route}\t{:?}\t{span:?}",
                function.id
            );
            for inst in &function.instructions {
                if matches!(
                    inst.operation,
                    crate::ssa::model::Operation::DirectCall { .. }
                ) {
                    println!(
                        "ordinary-neighbor-call\t{case}\t{rooted}\t{inst:?}\t{:?}",
                        unit.sources().slice(inst.origin.span())
                    );
                }
            }
            verified += 1;
        }
    }
    // Classification is diagnostic, but these are already legal original sources:
    // a new compilation or verification failure must never become a passing test.
    assert!(
        failures.is_empty(),
        "ordinary neighboring source regression: {failures:?}"
    );
    assert_eq!(verified, 4);
}

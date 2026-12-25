//! Actual ordinary route classification for the original shadowed-local debug witness.
//! The sibling routing test keeps an owned-live-prefix Compatibility negative.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::{model::Origin, verify::verify_program};

fn original_shadowed_loop() -> String {
    let tests = include_str!("../../refine_subset_tests/routing.rs");
    let original = tests
        .split_once("fn ordinary_shadowed_var_reassignment_updates_outer_debug_local()")
        .expect("original shadowed DebugLocal fixture")
        .1
        .split_once("let source = r#\"")
        .expect("original raw source")
        .1
        .split_once("\"#;")
        .expect("original raw fixture end")
        .0;
    // The existing routing helper supplies this package and lowers f, not main.
    format!("package p\n{original}")
}

#[test]
fn original_shadowed_var_loop_reports_actual_default_route_and_debug_updates() {
    let text = original_shadowed_loop();
    let outer_name = text.find("var current").unwrap() + "var ".len();
    let inner_name = text.find("val current").unwrap() + "val ".len();
    let assignment = text.find("current = a + 2").unwrap();
    let mut failures = Vec::new();
    let mut verified = 0;
    for rooted in [true, false] {
        let unit = if rooted {
            UnitSource::analyze_rooted("p/main.ko", &text)
        } else {
            UnitSource::analyze("p/main.ko", &text)
        }
        .expect("the original shadowed source remains legal");
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(text.as_str())
        );
        let declaration = unit.declaration("f", SymbolKind::Function);
        let span = unit.declaration_span(declaration);
        let (lowered, completed) = observe(|| unit.lower_entry(declaration));
        let (program, entry) = match lowered {
            Ok(value) => value,
            Err(error) => {
                println!(
                    "shadowed-loop\trooted={rooted}\tlowering-rejected={error:?}\tcompleted-partial={completed:?}"
                );
                failures.push((rooted, "lowering-rejected"));
                continue;
            }
        };
        if let Err(error) = verify_program(&program) {
            println!("shadowed-loop\trooted={rooted}\tssa-invalid={error:?}");
            failures.push((rooted, "ssa-invalid"));
            continue;
        }
        if let Err(error) = crate::llvm::render_verified_program(&program) {
            println!("shadowed-loop\trooted={rooted}\tllvm-invalid={error:?}");
            failures.push((rooted, "llvm-invalid"));
            continue;
        }
        let function = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        assert_eq!(function.origin, Origin::Source(span));
        let currents = function
            .debug_locals
            .iter()
            .filter(|local| local.name == "current")
            .collect::<Vec<_>>();
        assert_eq!(currents.len(), 2, "original two lexical locals");
        let local_at = |start| {
            let [local] = currents
                .iter()
                .copied()
                .filter(|local| {
                    let origin = local.origin.span();
                    origin.source_id() == span.source_id() && origin.start() == start
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one lexical debug declaration at {start}");
            };
            assert_eq!(unit.sources().slice(local.origin.span()), Ok("current"));
            local
        };
        let outer = local_at(outer_name);
        let inner = local_at(inner_name);
        assert_eq!(outer.updates.len(), 2, "outer declaration and reassignment");
        assert_eq!(inner.updates.len(), 1, "inner declaration only");
        assert_eq!(outer.updates[0].origin, outer.origin);
        assert_eq!(inner.updates[0].origin, inner.origin);
        let final_write = outer.updates[1].origin.span();
        assert_eq!(final_write.source_id(), span.source_id());
        assert_eq!(final_write.start(), assignment);
        assert_eq!(unit.sources().slice(final_write), Ok("current = a + 2"));
        let key = (function.name.clone(), span.start(), span.end());
        let records = completed
            .iter()
            .filter_map(|(&path, entries)| entries.contains(&key).then_some(path))
            .collect::<Vec<_>>();
        let route = match records.as_slice() {
            [] => "unclassified",
            [route] => *route,
            _ => panic!("ambiguous actual completed route: {records:?}"),
        };
        assert_eq!(route, "refine", "ordinary verified route must migrate");
        println!(
            "shadowed-loop\trooted={rooted}\tverified-route={route}\t{}\t{}\t{}",
            function.name,
            span.start(),
            span.end()
        );
        verified += 1;
    }
    assert!(
        failures.is_empty(),
        "original shadowed debug source regression: {failures:?}"
    );
    assert_eq!(verified, 2);
}

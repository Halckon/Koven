//! Ordinary Unit lowering regressions moved out of the retired D10 research tests.
//! Uses only the ordinary frontend view and `unit_lower`; no D10 catalog API.
use super::{LoweringErrorKind, unit_lower, unit_lower_test_support, verify::verify_program};
use lang_frontend::{
    name_resolution::SourceUnitInput, ownership_checking::owned_compilation_unit_view,
    source::SourceMap, type_checking::standard_environments,
};

#[test]
fn named_int_entry_arguments_have_real_frontend_end_facts() {
    use lang_frontend::ownership_checking::{LoanKind, UnitDropPoint, UnitLoanTarget};
    let child = r#"var inner = childCount;
        while (inner > 0) { val old = replace(&a, "next"); inner -= 1 };"#;
    let parent = r#"val parentOld = replace(&a, "parent");"#;
    let mut failures = Vec::new();
    let mut verified = 0;
    for after_child in [false, true] {
        let body = if after_child {
            format!("{child} {parent}")
        } else {
            format!("{parent} {child}")
        };
        let text = format!(
            r#"fun run(count: Int, childCount: Int) {{
            var a = "first"; var b = "kept"; var outer = count;
            while (outer > 0) {{ {body} outer -= 1 }};
            println(a); println(b)
        }}
        fun entry() {{ val p = 1; val c = 2; run(p, c) }}"#
        );
        let mut sources = SourceMap::new();
        let (source, ast) =
            unit_lower_test_support::parsed(&mut sources, "named-wrapper.ko", &text);
        let (environment, types) = standard_environments();
        for (layout, input) in [
            (
                "rooted",
                SourceUnitInput::new("root", "named-wrapper.ko", source, &ast),
            ),
            ("memory", SourceUnitInput::memory_document(source, &ast)),
        ] {
            let inputs = [input];
            let (names, typed, owned) =
                unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
            let unit =
                owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &owned)
                    .expect("ordinary named view");
            let [source_names] = names.names().source_units() else {
                panic!("one source")
            };
            let loans: Vec<_> = unit
                .ownership()
                .loans()
                .iter()
                .filter(|loan| {
                    loan.call().source_unit() == source_names.source_unit()
                        && ast
                            .ast()
                            .expressions()
                            .get(loan.call().expression())
                            .is_ok_and(|node| {
                                sources
                                    .slice(node.span())
                                    .is_ok_and(|text| text == "run(p, c)")
                            })
                })
                .collect();
            assert_eq!(loans.len(), 2, "two real named wrapper loans");
            let mut end_count = 0;
            for loan in loans {
                assert_eq!(loan.kind(), LoanKind::Shared);
                assert!(matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root()));
                let ends: Vec<_> = unit
                    .ownership()
                    .direct_call_loan_ends()
                    .iter()
                    .filter(|end| end.loan() == loan)
                    .collect();
                end_count += ends.len();
                if ends.len() != 1 {
                    failures.push(format!("after_child={after_child} {layout}: named loan {loan:?}, actual ends={ends:?}"));
                }
                for end in ends {
                    assert_eq!(end.point(), UnitDropPoint::CallReturn(loan.call()));
                }
            }
            if end_count != 2 {
                failures.push(format!(
                    "after_child={after_child} {layout}: expected two real ends, actual={end_count}"
                ));
            }
            let entries: Vec<_> = names
                .names()
                .index()
                .declarations()
                .iter()
                .filter(|d| d.name() == "entry")
                .collect();
            assert_eq!(entries.len(), 1);
            let (program, _) = unit_lower::lower_owned_unit_with_entry(&unit, entries[0].id())
                .expect("ordinary named wrapper lowering");
            verify_program(&program).expect("named wrapper SSA");
            crate::llvm::render_verified_program(&program).expect("named wrapper LLVM");
            verified += 1;
        }
    }
    assert!(
        failures.is_empty(),
        "{}",
        crate::test_support::diagnostics::failure(format_args!(
            "named Int end authority blockers: {failures:#?}"
        ))
    );
    assert_eq!(verified, 4);
}

#[test]
fn explicit_if_terminating_write_lowers_and_adjacent_elvis_stays_rejected() {
    use lang_frontend::{
        name_resolution::{index_compilation_unit, resolve_compilation_unit_names},
        ownership_checking::check_compilation_unit_ownership,
        type_checking::check_compilation_unit_types,
    };
    let body = "if (other || (write(&x) && false)) { break }; return 0";
    for (label, control) in [
        (
            "repository-elvis",
            format!("left ?: if (flag) {{ {body} }} else {{ break }}"),
        ),
        (
            "local-explicit-if",
            format!("if (left == null) {{ if (flag) {{ {body} }} else {{ break }} }}"),
        ),
    ] {
        let text = format!(
            "fun write(inout target: Int?): Boolean {{ target = null; return true }}\nfun take(first: Boolean, second: Int): Boolean {{ return first }}\nfun run(left: Boolean?, flag: Boolean, other: Boolean): Int {{ var x: Int? = 7; if (x != null && (if (flag) {{ loop {{ {control}; break }}; true }} else {{ true }})) {{ return x }}; return 0 }}"
        );
        let mut sources = SourceMap::new();
        let (source, ast) = unit_lower_test_support::parsed(&mut sources, "main428.ko", &text);
        let (environment, types) = standard_environments();
        for input in [
            SourceUnitInput::new("root", "main428.ko", source, &ast),
            SourceUnitInput::memory_document(source, &ast),
        ] {
            let inputs = [input];
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
                .unwrap()
                .validate()
                .unwrap();
            let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
                .unwrap()
                .validate()
                .unwrap();
            let owned = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
                .unwrap()
                .validate()
                .unwrap();
            let unit =
                owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &owned)
                    .unwrap();
            let entry = names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|d| d.name() == "run")
                .unwrap()
                .id();
            let result = unit_lower::lower_owned_unit_with_entry(&unit, entry);
            if label == "local-explicit-if" {
                let (program, _) = result.expect("main429 repairs actual terminating-write flow");
                verify_program(&program).unwrap();
                crate::llvm::render_verified_program(&program).unwrap();
                continue;
            }
            let error = match result {
                Ok(_) => panic!("Elvis remains outside ordinary lowering"),
                Err(error) => error,
            };
            assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode, "{label}");
            assert_eq!(
                error.span.and_then(|span| sources.slice(span).ok()),
                Some(control.as_str()),
                "{label}"
            );
        }
    }
}

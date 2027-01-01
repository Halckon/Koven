//! Real ordinary routes for the named actual variation of the original SPEC-1283 fixture.
use super::*;

#[test]
fn scalar_string_result_named_singleton_refines_exact_actual_loan_end_and_drop() {
    let original = original_source();
    let named = original.replacen("show(single(5))", "show(single(x = 5))", 1);
    assert_ne!(named, original);
    let renamed = named
        .replace("fun single(x: Int)", "fun single(number: Int)")
        .replace(
            r#"log.record("hi".clone(), step(x)?)"#,
            r#"log.record("hi".clone(), step(number)?)"#,
        )
        .replacen("single(x = 5)", "single(number = 5)", 1);
    for (text, first) in [
        (named.as_str(), "single(x = 5)"),
        (renamed.as_str(), "single(number = 5)"),
    ] {
        assert!(text.contains(first));
        let originals = [
            ("single", first),
            ("single", "single(-1)"),
            ("two", "two(5)"),
            ("two", "two(-1)"),
            ("chained", "chained(true, 5)"),
            ("chained", "chained(false, 5)"),
            ("chained", "chained(true, -1)"),
        ];
        for root in ["single", "src"] {
            check_main(root, text, BuiltinType::Int, &originals);
        }
    }
}

pub(super) fn check_unproven() {
    let original = original_source();
    for (producer, outer_named, extra) in [
        ("single(3 + 2)", false, ""),
        ("single(x = 3 + 2)", false, ""),
        ("single(x = -5)", false, ""),
        ("single(x = 0)", false, ""),
        ("chained(ok = true, x = 5)", false, ""),
        ("single(x = 5)", true, ""),
        (
            "single(effect())",
            false,
            "\nfun effect(): Int {\n    println(\"side\")\n    return 5\n}\n",
        ),
        (
            "single(x = effect())",
            false,
            "\nfun effect(): Int {\n    println(\"side\")\n    return 5\n}\n",
        ),
    ] {
        let consumer = if outer_named {
            format!("show(r = {producer})")
        } else {
            format!("show({producer})")
        };
        let text = original.replacen("show(single(5))", &consumer, 1);
        assert_ne!(text, original);
        let text = text + extra;
        for root in ["single", "src"] {
            let (unit, types, source) = load_main(root, &text);
            let names = unit.validated_names().expect("valid variant names");
            let sources = unit.sources();
            let inputs = unit.inputs();
            let main = names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|d| {
                    d.kind() == SymbolKind::Function
                        && d.name() == "main"
                        && d.name_span().source_id() == source
                })
                .unwrap();
            let parsed = unit
                .parsed_files()
                .iter()
                .find(|parsed| parsed.source_id() == source)
                .unwrap();
            let span = parsed.ast().items().get(main.root()).unwrap().span();
            let typed = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
            let final_types =
                complete_compilation_unit_types(sources, &inputs, names, &types, &typed)
                    .expect("variant remains well typed")
                    .to_owned_receipt();
            let (checked, special) = analyze_final_basic_unit_ownership(
                sources,
                &inputs,
                names,
                &types,
                typed,
                &final_types,
            )
            .unwrap();
            assert!(special.is_none());
            let (typed, owned) = checked.into_result().expect("ordinary variant ownership");
            assert!(owned.diagnostics().is_empty());
            let owned = owned.validate().expect("ordinary variant ownership");
            let facts = owned.ownership();
            let loans: Vec<_> = facts
                .loans()
                .iter()
                .filter(|loan| {
                    sources.slice(loan.end_span()) == Ok(consumer.as_str())
                        && sources.slice(loan.begin_span()) == Ok(producer)
                })
                .collect();
            let loan = *contextual_one(
                &loans,
                format_args!("{root} {consumer} actual variant loan"),
            );
            assert_eq!(loan.kind(), SourceLoanKind::Shared);
            assert_eq!(loan.target(), &UnitLoanTarget::Temporary(loan.argument()));
            let point = UnitDropPoint::CallReturn(loan.call());
            assert!(
                !facts
                    .direct_call_loan_ends()
                    .iter()
                    .any(|end| end.point() == point || end.loan() == loan),
                "{root} {consumer}: unproven producer must not receive this receipt"
            );
            let drops: Vec<_> = facts
                .drops()
                .iter()
                .filter(|drop| drop.point() == point)
                .collect();
            let drop = *contextual_one(
                &drops,
                format_args!("{root} {consumer} actual variant drop"),
            );
            assert_eq!(drop.target(), UnitDropTarget::Temporary(loan.argument()));
            assert_eq!(drop.value_origin(), loan.begin_span());
            assert!(!drop.is_conditional_temporary());

            let view = owned_compilation_unit_view(sources, &inputs, names, &types, &typed, &owned)
                .unwrap()
                .with_final_types(&final_types)
                .unwrap();
            let (lowered, routes) = observe(|| lower_owned_unit_with_entry(&view, main.id()));
            let (program, entry) = lowered.expect("variant still emits through the ordinary entry");
            crate::ssa::verify::verify_program(&program).expect("actual variant verifies");
            crate::llvm::render_verified_program_with_entry(&program, entry)
                .expect("actual adjacent compatibility variant LLVM verifies");
            let module = program.module(entry.module()).unwrap();
            let body = module.function(entry).unwrap();
            assert_eq!(body.origin, Origin::Source(span));
            let key = (body.name.clone(), span.start(), span.end());
            let completed: Vec<_> = routes
                .iter()
                .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                .collect();
            assert_eq!(
                completed,
                ["compatibility"],
                "{root} {consumer}: {routes:?}"
            );
        }
    }
}

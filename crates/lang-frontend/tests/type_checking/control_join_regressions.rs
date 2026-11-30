//! Ordinary Unit control-join regression cases.
use super::*;
use lang_frontend::type_checking::UnitTypeKind;

#[test]
fn subjectless_when_requires_boolean_conditions_and_runtime_any_is_not_a_join_target() {
    let invalid = "fun invalid(): Int = when { 1 -> 1; else -> 0 }";
    let runtime_any = "fun mixed(flag: Boolean): Any = when (flag) {
                     true -> 1
                     false -> \"text\"
                 }";
    // A mismatched explicit expected type reports L0084 per branch; the
    // inferred join test below pins the separate no-expected-type L0112.
    for (text, expected) in [
        (invalid, &[("L0107", "1")][..]),
        (runtime_any, &[("L0084", "1"), ("L0084", "\"text\"")][..]),
    ] {
        let (sources, _, entries) = unit_entries::checked_entries(text);
        for (_, typed) in entries {
            let actual = typed
                .diagnostics()
                .iter()
                .map(|diag| {
                    (
                        diag.code().to_string(),
                        sources.slice(diag.primary_span()).unwrap(),
                    )
                })
                .collect::<Vec<_>>();
            assert_eq!(
                actual,
                expected
                    .iter()
                    .map(|&(code, span)| (code.to_string(), span))
                    .collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn when_branch_join_handles_nothing_nullable_enum_cases_and_rejects_mixed() {
    let text = "enum class Choice { First, Second }
                fun joins(flag: Boolean, optional: Int?, choice: Choice): Unit {
                    val nullable = when (flag) { true -> 1; false -> optional }
                    val root = when (choice) {
                        is Choice.First -> choice
                        is Choice.Second -> choice
                    }
                    val mixed = when (flag) { true -> 1; false -> \"text\" }
                }
                fun bottom(flag: Boolean): Int {
                    val inferred = when (flag) {
                        true -> return 1
                        false -> 2
                    }
                    return inferred
                }";
    let (sources, file, entries) = unit_entries::checked_entries(text);
    for (source, typed) in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0112"]);
        assert_eq!(
            diagnostic_spans(&sources, &typed.diagnostics()[0]),
            ("\"text\"", "1")
        );
        let expression_type = |spelling: &str| {
            let matches = file
                .ast()
                .expressions()
                .iter()
                .filter(|(_, expr)| sources.slice(expr.span()) == Ok(spelling))
                .map(|(id, _)| id)
                .collect::<Vec<_>>();
            let [id] = matches.as_slice() else {
                panic!("expected one expression at {spelling}: {matches:?}");
            };
            typed
                .expression_type(UnitExpressionId::new(source, *id))
                .and_then(|ty| typed.types().get(ty))
                .expect("control expression type")
        };
        assert!(matches!(
            expression_type("when (flag) { true -> 1; false -> optional }"),
            UnitTypeKind::Nullable(inner)
                if matches!(typed.types().get(*inner), Some(UnitTypeKind::Builtin(BuiltinType::Int)))
        ));
        let (root, _) = file
            .ast()
            .expressions()
            .iter()
            .find(|(_, expr)| {
                sources
                    .slice(expr.span())
                    .unwrap()
                    .starts_with("when (choice)")
            })
            .expect("enum join");
        assert!(matches!(
            typed
                .expression_type(UnitExpressionId::new(source, root))
                .and_then(|ty| typed.types().get(ty)),
            Some(UnitTypeKind::Nominal { .. })
        ));
        assert_eq!(
            expression_type("when (flag) { true -> 1; false -> \"text\" }"),
            &UnitTypeKind::Error
        );
        let (bottom, _) = file
            .ast()
            .expressions()
            .iter()
            .find(|(_, expr)| {
                sources
                    .slice(expr.span())
                    .unwrap()
                    .starts_with("when (flag) {\n")
            })
            .expect("return join");
        assert_eq!(
            typed
                .expression_type(UnitExpressionId::new(source, bottom))
                .and_then(|ty| typed.types().get(ty)),
            Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        );
    }
}

#[test]
fn elvis_abrupt_left_keeps_its_error_and_the_other_branch_facts() {
    let text = "fun take(a: Int, b: Int): Int = a
                fun write(inout target: Int?): Int { target = null; return 0 }
                fun run(flag: Boolean): Int {
                    var y: Int? = 7
                    if (y == null) { return 0 }
                    if (flag) { take(1, return 0) ?: write(&y) }
                    return y
                }";
    let assert_diagnostics = |sources: &SourceMap, diagnostics: &[Diagnostic]| {
        assert_eq!(codes(diagnostics), ["L0085"]);
        assert_eq!(sources.slice(diagnostics[0].primary_span()).unwrap(), "?:");
    };
    let (sources, _, entries) = unit_entries::checked_entries(text);
    for (_, unit) in entries {
        assert_diagnostics(&sources, unit.diagnostics());
    }
}

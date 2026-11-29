use super::*;

#[test]
fn cross_file_source_constructions_publish_instantiated_value_mappings() {
    let mut sources = SourceMap::new();
    let (models_source, models) = parsed(
        &mut sources,
        "models.ko",
        "package p\n\
         class Marker<T> {}\n\
         value class Pair<T>(val first: T, val second: T)\n\
         enum class Maybe<T> { Some(item: T), None }",
    );
    let (uses_source, uses) = parsed(
        &mut sources,
        "uses.ko",
        "package p\n\
         fun marker(): Marker<Int> = Marker()\n\
         fun pair(): Pair<Int> = Pair(second = 2, first = 1)\n\
         fun some(): Maybe<Int> = Maybe.Some(3)\n\
         fun none(): Maybe<Int> = Maybe.None",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/uses.ko", uses_source, &uses),
        SourceUnitInput::new("root", "p/models.ko", models_source, &models),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("source constructions type check internally");
    let reverse_inputs = [inputs[1], inputs[0]];
    let reverse_names = validated_names(&sources, &reverse_inputs, &name_environment);
    let reverse =
        check_compilation_unit_types(&sources, &reverse_inputs, &reverse_names, &type_environment)
            .expect("reversed source constructions type check internally");

    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    assert_eq!(typed.diagnostics(), reverse.diagnostics());
    assert_eq!(typed.expression_types(), reverse.expression_types());
    assert_eq!(typed.constructions(), reverse.constructions());
    assert!(typed.calls().is_empty());
    assert_eq!(typed.constructions().len(), 4);
    assert_eq!(
        typed.constructions()[0].target(),
        UnitConstructionTarget::Nominal(declaration(&names, "Marker"))
    );
    let pair = &typed.constructions()[1];
    assert_eq!(pair.instance().type_arguments().len(), 1);
    assert_eq!(
        pair.arguments()
            .iter()
            .map(|argument| (
                argument.parameter_name(),
                argument.evaluation_index(),
                argument.mode(),
            ))
            .collect::<Vec<_>>(),
        [
            ("first", 1, ParameterMode::Value),
            ("second", 0, ParameterMode::Value),
        ]
    );
    assert!(matches!(
        typed.constructions()[2].target(),
        UnitConstructionTarget::EnumCase(_)
    ));
    assert!(typed.constructions()[3].arguments().is_empty());
    for descriptor in typed.constructions() {
        assert_eq!(
            typed.expression_type(descriptor.expression()),
            Some(descriptor.result_type())
        );
        assert!(descriptor.arguments().iter().all(|argument| {
            argument
                .parameter_symbol()
                .expect("source construction parameter symbol")
                .source_unit()
                == source_unit(&names, models_source)
                && argument.argument().source_unit() == source_unit(&names, uses_source)
                && argument.category() == ExpressionCategory::Temporary
        }));
    }
}

#[test]
fn invalid_cross_file_source_constructions_keep_existing_diagnostics_and_no_facts() {
    let mut sources = SourceMap::new();
    let (models_source, models) = parsed(
        &mut sources,
        "models.ko",
        "package p\n\
         interface Service\n\
         enum class Maybe<T> { Some(item: T), None }\n\
         class Resource {}\n\
         class C {}\n\
         class Pair(val first: Int, val second: Int)\n\
         class Mixed<T>(val inferred: T, val fixed: Int)\n\
         class Partial<A, B>(val a: A)\n\
         class Empty<T> {}\n\
         class NeedsCopy<T: Copyable> {}",
    );
    let (uses_source, uses) = parsed(
        &mut sources,
        "uses.ko",
        "package p\n\
         fun invalidService(): Unit { Service() }\n\
         fun invalidEnum(): Unit { Maybe<Int>() }\n\
         fun named(): Unit { Pair(missing = 1, second = 2) }\n\
         fun arity(): Unit { Pair(1) }\n\
         fun mode(): Unit { Pair(&1, 2) }\n\
         fun typed(): Unit { Pair(true, 2) }\n\
         fun inferredThenTyped(): Unit { Mixed(1, true) }\n\
         fun badResult(): Int = C()\n\
         fun partial(): Unit { Partial(1) }\n\
         fun underconstrained(): Unit { Empty() }\n\
         fun bound(): Unit { NeedsCopy<Resource>() }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/uses.ko", uses_source, &uses),
        SourceUnitInput::new("root", "p/models.ko", models_source, &models),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("construction errors stay in the recovery product");

    assert_eq!(
        typed
            .body_diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        [
            "L0143", "L0143", "L0120", "L0121", "L0122", "L0084", "L0084", "L0084", "L0144",
            "L0144", "L0115"
        ]
    );
    let partial = typed
        .body_diagnostics()
        .iter()
        .find(|diagnostic| {
            diagnostic.code().to_string() == "L0144"
                && sources.slice(diagnostic.primary_span()) == Ok("Partial")
        })
        .expect("Partial inference diagnostic");
    assert_eq!(
        partial
            .details()
            .iter()
            .filter_map(|detail| match detail {
                DiagnosticDetail::Label(label) => sources.slice(label.span()).ok(),
                DiagnosticDetail::Note(_) | DiagnosticDetail::Help(_) => None,
            })
            .collect::<Vec<_>>(),
        ["B"]
    );
    assert!(typed.constructions().is_empty());
    assert!(typed.validate().is_err());
}

#[test]
fn deferred_explicit_constructor_type_arguments_publish_no_construction_fact() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "uses.ko",
        "package p\n\
         class Holder<T> {}\n\
         class Wrapper<T> {}\n\
         class Consumer<T>(val item: T)\n\
         class Broken(val item: Opaque)\n\
         fun explicit(): Unit { Holder<Opaque>() }\n\
         fun broken(): Unit { Broken(1) }\n\
         fun inferred(): Consumer<Wrapper<Opaque>> {\n\
             val wrapped: Wrapper<Opaque> = error(\"stop\")\n\
             return Consumer(wrapped)\n\
         }",
    );
    let inputs = [SourceUnitInput::new("root", "p/uses.ko", source, &file)];
    let (mut name_environment, type_environment) = standard_environments();
    name_environment
        .declare_type("Opaque")
        .expect("fresh unbound external type");
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("unbound explicit type remains recoverable");

    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    assert!(typed.constructions().is_empty());
}

#[test]
fn constructor_checks_operands_before_rejecting_its_result_type() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "uses.ko",
        "package p\nclass C(val item: Int)\nfun bad(): String = C(true)",
    );
    let inputs = [SourceUnitInput::new("root", "p/uses.ko", source, &file)];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("operand mismatch remains a recoverable diagnostic");

    assert_eq!(
        typed
            .body_diagnostics()
            .iter()
            .map(|diagnostic| (
                diagnostic.code().to_string(),
                sources.slice(diagnostic.primary_span()).expect("span"),
            ))
            .collect::<Vec<_>>(),
        [("L0084".to_owned(), "true")]
    );
    assert!(typed.constructions().is_empty());
}

#[test]
fn invalid_nested_container_operand_stops_outer_construction_before_result_mismatch() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "uses.ko",
        "package p\n\
         value class Point(val x: Int)\n\
         class Holder(val item: List<Int>)\n\
         fun bad(): String = Holder(List(1))",
    );
    let inputs = [SourceUnitInput::new("root", "p/uses.ko", source, &file)];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("invalid nested container remains a recoverable diagnostic");
    assert_eq!(
        typed
            .body_diagnostics()
            .iter()
            .map(|diagnostic| (
                diagnostic.code().to_string(),
                sources.slice(diagnostic.primary_span()).expect("span"),
            ))
            .collect::<Vec<_>>(),
        [("L0091".to_owned(), "List(1)")]
    );
    assert!(typed.container_constructions().is_empty());
    assert!(typed.constructions().is_empty());
}

#[test]
fn rejected_constructor_inference_still_checks_every_container_operand() {
    for (text, expected_codes) in [
        (
            "package p\n\
         class Resource {}\n\
         value class Point(val x: Int)\n\
         class NeedsCopy<T: Copyable>(val item: Int)\n\
         fun bad(): Unit { NeedsCopy<Resource>(List(1)) }",
            vec!["L0115".to_owned(), "L0091".to_owned()],
        ),
        (
            "package p\n\
         value class Point(val x: Int)\n\
         class Holder<T>(val action: () -> T)\n\
         fun bad(): Unit { Holder({ List(1) }) }",
            vec!["L0144".to_owned(), "L0091".to_owned()],
        ),
    ] {
        let mut sources = SourceMap::new();
        let (source, file) = parsed(&mut sources, "uses.ko", text);
        let inputs = [SourceUnitInput::new("root", "p/uses.ko", source, &file)];
        let (name_environment, type_environment) = standard_environments();
        let names = validated_names(&sources, &inputs, &name_environment);
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
            .expect("rejected construction still checks invalid container operands");
        assert_eq!(
            typed
                .body_diagnostics()
                .iter()
                .map(|diagnostic| diagnostic.code().to_string())
                .collect::<Vec<_>>(),
            expected_codes
        );
        assert!(typed.container_constructions().is_empty());
        assert!(typed.constructions().is_empty());
    }
}

#[test]
fn cross_file_constructor_overload_trials_are_transactional_and_ignore_candidate_expected() {
    let mut sources = SourceMap::new();
    let (models_source, models) = parsed(
        &mut sources,
        "models.ko",
        "package p\n\
         class Marker<T> {}\n\
         fun choose(action: () -> Marker<Int>): Int = 1\n\
         fun choose(action: () -> Marker<Long>): Long = 1L",
    );
    let (uses_source, uses) = parsed(
        &mut sources,
        "uses.ko",
        "package p\n\
         fun selected(): Int = choose({ Marker<Int>() })\n\
         fun rejected(): Unit { val result = choose({ Marker() }) }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/uses.ko", uses_source, &uses),
        SourceUnitInput::new("root", "p/models.ko", models_source, &models),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("overload trials remain recoverable");

    assert_eq!(
        typed
            .body_diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0123"]
    );
    assert_eq!(typed.constructions().len(), 1);
    assert_eq!(
        typed.constructions()[0].instance().type_arguments().len(),
        1
    );
}

#[test]
fn package_qualified_source_constructions_resolve_and_preserve_diagnostics() {
    let mut sources = SourceMap::new();
    let (models_source, models) = parsed(
        &mut sources,
        "models.ko",
        "package lib\n\
         class Impl {}\n\
         class Marker<T> {}\n\
         value class Boxed<T>(val value: T)\n\
         private class Secret {}\n\
         interface Service",
    );
    let (deep_source, deep) = parsed(
        &mut sources,
        "deep.ko",
        "package lib.deep\n\
         value class Pair<T>(val first: T, val second: T)",
    );
    let (uses_source, uses) = parsed(
        &mut sources,
        "uses.ko",
        "package app\n\
         fun makeImpl(): lib.Impl = lib.Impl()\n\
         fun makeMarker(): lib.Marker<Int> = lib.Marker()\n\
         fun makeExplicit(): lib.Boxed<Int> = lib.Boxed<Int>(7)\n\
         fun makeDeep(): lib.deep.Pair<Int> = lib.deep.Pair(second = 2, first = 1)",
    );
    let inputs = [
        SourceUnitInput::new("root", "app/uses.ko", uses_source, &uses),
        SourceUnitInput::new("root", "lib/models.ko", models_source, &models),
        SourceUnitInput::new("root", "lib/deep/deep.ko", deep_source, &deep),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("package-qualified constructions type check internally");
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    assert!(typed.calls().is_empty());
    assert_eq!(typed.constructions().len(), 4);
    assert_eq!(
        typed.constructions()[0].target(),
        UnitConstructionTarget::Nominal(declaration(&names, "Impl"))
    );
    assert_eq!(
        typed.constructions()[3].target(),
        UnitConstructionTarget::Nominal(declaration(&names, "Pair"))
    );
    let validated = typed
        .validate()
        .expect("package-qualified constructions pass final type admission");
    assert_eq!(validated.types().constructions().len(), 4);

    // Non-call value position stays L0080, private class is L0149, interface is L0143, bad arity is L0121.
    let (bad_source, bad) = parsed(
        &mut sources,
        "bad.ko",
        "package app\n\
         fun nonCall(): Unit { val x = lib.Impl }\n\
         fun hidden(): Unit { lib.Secret() }\n\
         fun iface(): Unit { lib.Service() }\n\
         fun badArity(): Unit { lib.deep.Pair(1) }",
    );
    let bad_inputs = [
        SourceUnitInput::new("root", "app/bad.ko", bad_source, &bad),
        SourceUnitInput::new("root", "lib/models.ko", models_source, &models),
        SourceUnitInput::new("root", "lib/deep/deep.ko", deep_source, &deep),
    ];
    let index = index_compilation_unit(&sources, &bad_inputs).expect("index bad inputs");
    let raw_names =
        resolve_compilation_unit_names(&sources, &bad_inputs, &index, &name_environment)
            .expect("resolve bad inputs");
    assert_eq!(
        raw_names
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0080", "L0149"]
    );
    let (bad_type_source, bad_type) = parsed(
        &mut sources,
        "bad_type.ko",
        "package app\n\
         fun iface(): Unit { lib.Service() }\n\
         fun badArity(): Unit { lib.deep.Pair(1) }",
    );
    let bad_type_inputs = [
        SourceUnitInput::new("root", "app/bad_type.ko", bad_type_source, &bad_type),
        SourceUnitInput::new("root", "lib/models.ko", models_source, &models),
        SourceUnitInput::new("root", "lib/deep/deep.ko", deep_source, &deep),
    ];
    let bad_type_names = validated_names(&sources, &bad_type_inputs, &name_environment);
    let bad_typed = check_compilation_unit_types(
        &sources,
        &bad_type_inputs,
        &bad_type_names,
        &type_environment,
    )
    .expect("package-qualified construction errors remain recoverable");
    assert_eq!(
        bad_typed
            .body_diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0143", "L0121"]
    );
    assert!(bad_typed.constructions().is_empty());
    assert!(bad_typed.validate().is_err());
}

#[test]
fn same_file_enum_companion_method_calls_and_privacy_resolve() {
    let mut sources = SourceMap::new();
    let (valid_source, valid_file) = parsed(
        &mut sources,
        "enum_companion_valid.ko",
        "package app\n\
         enum class Color {\n\
             Red,\n\
             Blue;\n\
             fun viaEnum(): Color = Color.secret()\n\
             companion {\n\
                 const val DEFAULT_CODE: Int = 1\n\
                 private fun secret(): Color = Color.Blue\n\
                 fun defaultColor(): Color = Color.Red\n\
                 fun viaCompanion(): Color = Color.secret()\n\
             }\n\
         }\n\
         fun caller(): Int {\n\
             val c: Color = Color.defaultColor()\n\
             val d: Color = c.viaEnum()\n\
             val e: Color = Color.viaCompanion()\n\
             return Color.DEFAULT_CODE\n\
         }",
    );
    let valid_inputs = [SourceUnitInput::new(
        "root",
        "app/enum_companion_valid.ko",
        valid_source,
        &valid_file,
    )];
    let (name_environment, type_environment) = standard_environments();
    let valid_names = validated_names(&sources, &valid_inputs, &name_environment);
    let valid_typed =
        check_compilation_unit_types(&sources, &valid_inputs, &valid_names, &type_environment)
            .expect("same-file enum companion method calls type check cleanly");
    assert!(
        valid_typed.diagnostics().is_empty(),
        "{:?}",
        valid_typed.diagnostics()
    );
    assert_eq!(valid_typed.calls().len(), 5);
    assert!(valid_typed.validate_constants().is_ok());

    let (priv_source, priv_file) = parsed(
        &mut sources,
        "enum_companion_priv.ko",
        "package app\n\
         enum class Color {\n\
             Red;\n\
             companion {\n\
                 private fun secret(): Color = Color.Red\n\
             }\n\
         }\n\
         fun outside(): Color = Color.secret()",
    );
    let priv_inputs = [SourceUnitInput::new(
        "root",
        "app/enum_companion_priv.ko",
        priv_source,
        &priv_file,
    )];
    let priv_names = validated_names(&sources, &priv_inputs, &name_environment);
    let priv_typed =
        check_compilation_unit_types(&sources, &priv_inputs, &priv_names, &type_environment)
            .expect("private enum companion call stays recoverable");
    assert_eq!(
        priv_typed
            .body_diagnostics()
            .iter()
            .map(|diagnostic| (
                diagnostic.code().to_string(),
                diagnostic.message().to_owned(),
                sources.slice(diagnostic.primary_span()).expect("span"),
            ))
            .collect::<Vec<_>>(),
        [(
            "L0080".to_owned(),
            "member is private to its declaring classifier".to_owned(),
            "secret",
        )]
    );
    assert!(priv_typed.validate().is_err());

    let (missing_source, missing_file) = parsed(
        &mut sources,
        "enum_companion_missing.ko",
        "package app\n\
         enum class Color { Red }\n\
         fun missing(): Color = Color.Missing",
    );
    let missing_inputs = [SourceUnitInput::new(
        "root",
        "app/enum_companion_missing.ko",
        missing_source,
        &missing_file,
    )];
    let index = index_compilation_unit(&sources, &missing_inputs).expect("index missing");
    let missing_names =
        resolve_compilation_unit_names(&sources, &missing_inputs, &index, &name_environment)
            .expect("resolve missing");
    assert!(missing_names.diagnostics().iter().any(|diagnostic| {
        diagnostic.code().to_string() == "L0080"
            && diagnostic.message() == "unresolved enum case value"
            && sources.slice(diagnostic.primary_span()) == Ok("Missing")
    }));
    assert!(missing_names.validate().is_err());
}

#[test]
fn bare_payload_enum_case_without_call_reports_l0121_instead_of_l0165() {
    let mut sources = SourceMap::new();
    let (lib_source, lib) = parsed(
        &mut sources,
        "lib.ko",
        "package lib\n\
         enum class Maybe<T> {\n\
             Some(value: T),\n\
             None\n\
         }",
    );
    let (app_source, app) = parsed(
        &mut sources,
        "app.ko",
        "package app\n\
         enum class Shape {\n\
             Circle(radius: Int),\n\
             Point;\n\
             fun badInner(): Shape = Circle\n\
         }\n\
         fun badLocal(): Shape = Shape.Circle\n\
         fun badCross(): lib.Maybe<Int> = lib.Maybe.Some\n\
         fun okPoint(): Shape = Shape.Point\n\
         fun okCircle(): Shape = Shape.Circle(5)\n\
         fun okCrossNone(): lib.Maybe<Int> = lib.Maybe.None\n\
         fun okCrossSome(): lib.Maybe<Int> = lib.Maybe.Some(7)",
    );
    let inputs = [
        SourceUnitInput::new("root", "app/app.ko", app_source, &app),
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("bare payload enum cases stay in the recovery product");

    assert_eq!(
        typed
            .body_diagnostics()
            .iter()
            .map(|diagnostic| (
                diagnostic.code().to_string(),
                sources.slice(diagnostic.primary_span()).expect("span"),
            ))
            .collect::<Vec<_>>(),
        [
            ("L0121".to_owned(), "Circle"),
            ("L0121".to_owned(), "Circle"),
            ("L0121".to_owned(), "Some"),
        ]
    );
    let final_admission = lang_frontend::type_checking::complete_compilation_unit_types(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
    )
    .expect_err("bare payload enum cases must be rejected by final admission");
    let lang_frontend::type_checking::FinalTypeAdmissionError::Diagnostics(final_diagnostics) =
        final_admission
    else {
        panic!("expected final admission diagnostics, got internal error: {final_admission:?}");
    };
    assert!(
        final_diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code().to_string() != "L0165"),
        "unexpected L0165 leak: {final_diagnostics:?}"
    );
    assert_eq!(
        final_diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0121", "L0121", "L0121"]
    );
    assert_eq!(typed.constructions().len(), 4);
    assert!(typed.validate().is_err());
}

#[test]
fn same_file_missing_enum_case_emits_single_l0080_without_duplicate() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "missing_enum.ko",
        "package app\n\
         enum class Color { Red }\n\
         class Holder(val n: Int)\n\
         fun badValue(): Color = Color.Missing\n\
         fun badCall(): Color = Color.Missing()\n\
         fun badClass(): Int = Holder.unknown",
    );
    let inputs = [SourceUnitInput::new(
        "root",
        "app/missing_enum.ko",
        source,
        &file,
    )];
    let (name_environment, _) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).expect("index missing enum");
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_environment)
        .expect("resolve missing enum");

    assert_eq!(
        names
            .diagnostics()
            .iter()
            .map(|diagnostic| (
                diagnostic.code().to_string(),
                diagnostic.message().to_owned(),
                sources.slice(diagnostic.primary_span()).expect("span"),
            ))
            .collect::<Vec<_>>(),
        [
            (
                "L0080".to_owned(),
                "unresolved enum case value".to_owned(),
                "Missing",
            ),
            (
                "L0080".to_owned(),
                "unresolved enum case value".to_owned(),
                "Missing",
            ),
            (
                "L0080".to_owned(),
                "unresolved qualified name".to_owned(),
                "unknown",
            ),
        ]
    );
    assert!(names.validate().is_err());
}

#[test]
fn nullable_expected_map_constructions_infer_key_and_value_types_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "nullable_map.ko",
        "package app\n\
         fun emptyMap(): Map<String, Int>? = mapOf()\n\
         fun emptyMutableMap(): MutableMap<String, Int>? = mutableMapOf()\n\
         fun branchMap(flag: Boolean): Map<String, Int>? = if (flag) null else mapOf()",
    );
    let inputs = [SourceUnitInput::new(
        "root",
        "app/nullable_map.ko",
        source,
        &file,
    )];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("nullable expected map constructions type check cleanly");
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    assert_eq!(typed.map_constructions().len(), 3);
    assert!(typed.validate().is_ok());

    let resolution = resolve_names(&sources, &file, &name_environment).expect("single names");
    assert!(
        resolution.diagnostics().is_empty(),
        "{:?}",
        resolution.diagnostics()
    );
    let single =
        check_types(&sources, &file, &resolution, &type_environment).expect("single types");
    assert!(
        single.diagnostics().is_empty(),
        "{:?}",
        single.diagnostics()
    );
    assert_eq!(single.map_constructions().len(), 3);
}

#[test]
fn expected_type_seeds_generic_constructor_map_and_result_arguments_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "seeded_generic_ctor.ko",
        "package app\n\
         enum class Maybe<T> { Some(item: T), None }\n\
         enum class Outcome<T, E> { Ok(value: T), Err(error: E) }\n\
         fun someMap(): Maybe<Map<String, Int>> = Maybe.Some(mapOf())\n\
         fun okList(): Outcome<List<Int>, String> = Outcome.Ok(listOf())\n\
         fun okNull(): Outcome<Int?, String> = Outcome.Ok(null)\n\
         fun okByte(): Outcome<Byte, String> = Outcome.Ok(1)",
    );
    let inputs = [SourceUnitInput::new(
        "root",
        "app/seeded_generic_ctor.ko",
        source,
        &file,
    )];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("seeded generic constructors type check cleanly");
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    assert_eq!(typed.constructions().len(), 4);
    assert_eq!(typed.map_constructions().len(), 1);
    assert_eq!(typed.container_constructions().len(), 1);
    assert!(typed.validate().is_ok());

    let resolution = resolve_names(&sources, &file, &name_environment).expect("single names");
    assert!(
        resolution.diagnostics().is_empty(),
        "{:?}",
        resolution.diagnostics()
    );
    let single =
        check_types(&sources, &file, &resolution, &type_environment).expect("single types");
    assert!(
        single.diagnostics().is_empty(),
        "{:?}",
        single.diagnostics()
    );
    assert_eq!(single.constructions().len(), 4);
    assert_eq!(single.map_constructions().len(), 1);
    assert_eq!(single.container_constructions().len(), 1);
}

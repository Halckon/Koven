use super::*;

#[test]
fn cross_file_member_bodies_calls_and_fields_publish_source_qualified_facts() {
    let mut sources = SourceMap::new();
    let (models_source, models) = parsed(
        &mut sources,
        "models.ko",
        "package p\n\
         interface Named {\n\
             fun current(): Unit {\n\
                 val current = this\n\
             }\n\
             fun label(): String\n\
         }\n\
         class Holder<T>(val item: T) : Named {\n\
             override fun label(): String = \"holder\"\n\
             fun self(): Holder<T> = this\n\
             fun field(): T = this.item\n\
             fun <R> pick(own selected: R, fallback: T): R = selected\n\
             fun forwarded(): String = label()\n\
         }\n\
         value class Pair<T>(val first: T, val second: T)\n\
         class Tools { companion { fun identity(input: Int): Int = input } }",
    );
    let (uses_source, uses) = parsed(
        &mut sources,
        "uses.ko",
        "package p\n\
         fun use(holder: Holder<Int>, pair: Pair<Long>): String {\n\
             val field = holder.item\n\
             val picked = holder.pick<String>(\"ok\", 1)\n\
             val first = pair.first\n\
             return holder.label()\n\
         }",
    );
    let forward_inputs = [
        SourceUnitInput::new("root", "p/uses.ko", uses_source, &uses),
        SourceUnitInput::new("root", "p/models.ko", models_source, &models),
    ];
    let reverse_inputs = [forward_inputs[1], forward_inputs[0]];
    let (name_environment, type_environment) = standard_environments();
    let forward_names = validated_names(&sources, &forward_inputs, &name_environment);
    let reverse_names = validated_names(&sources, &reverse_inputs, &name_environment);
    let forward =
        check_compilation_unit_types(&sources, &forward_inputs, &forward_names, &type_environment)
            .expect("cross-file member bodies and uses are supported");
    let reverse =
        check_compilation_unit_types(&sources, &reverse_inputs, &reverse_names, &type_environment)
            .expect("reversed cross-file member bodies and uses are supported");

    assert!(
        forward.diagnostics().is_empty(),
        "{:?}",
        forward.diagnostics()
    );
    assert_eq!(forward.types(), reverse.types());
    assert_eq!(forward.expression_types(), reverse.expression_types());
    assert_eq!(forward.calls(), reverse.calls());
    assert_eq!(
        forward.aggregate_projections(),
        reverse.aggregate_projections()
    );
    assert_eq!(forward.diagnostics(), reverse.diagnostics());
    assert_eq!(forward.calls().len(), 3);
    let member_calls = forward
        .calls()
        .iter()
        .filter(|call| matches!(call.target(), UnitCallTarget::Symbol(_)))
        .collect::<Vec<_>>();
    assert_eq!(member_calls.len(), 3);
    let mut member_instance_arities = member_calls
        .iter()
        .map(|call| call.instance().type_arguments().len())
        .collect::<Vec<_>>();
    member_instance_arities.sort_unstable();
    assert_eq!(member_instance_arities, [1, 1, 2]);
    assert_eq!(forward.aggregate_projections().len(), 3);
    for projection in forward.aggregate_projections() {
        assert_eq!(
            projection.field().source_unit(),
            source_unit(&forward_names, models_source)
        );
        assert_eq!(
            forward.expression_category(projection.expression()),
            Some(ExpressionCategory::Place)
        );
    }

    let model_unit = source_unit(&forward_names, models_source);
    let this_types = expressions_with_text(&sources, &models, "this")
        .into_iter()
        .map(|expression| {
            forward
                .expression_type(UnitExpressionId::new(model_unit, expression))
                .and_then(|ty| forward.types().get(ty))
                .expect("member this expression has a type")
        })
        .collect::<Vec<_>>();
    assert!(matches!(this_types[0], UnitTypeKind::StaticSelf(_)));
    let named = declaration(&forward_names, "Named");
    let named_signature = forward
        .signatures()
        .declaration(named)
        .and_then(|signature| signature.nominal())
        .expect("Named interface signature");
    let current_receiver = named_signature
        .members()
        .iter()
        .find(|member| member.name() == "current")
        .and_then(|member| member.receiver())
        .expect("interface default receiver contract");
    assert!(matches!(
        forward.types().get(current_receiver.ty()),
        Some(UnitTypeKind::StaticSelf(interface)) if *interface == named_signature.ty()
    ));
    assert!(
        this_types[1..]
            .iter()
            .all(|kind| matches!(kind, UnitTypeKind::Nominal { .. }))
    );
    let companion_input = expression_with_text(&sources, &models, "input");
    assert!(matches!(
        forward
            .expression_type(UnitExpressionId::new(model_unit, companion_input))
            .and_then(|ty| forward.types().get(ty)),
        Some(UnitTypeKind::Builtin(BuiltinType::Int))
    ));
    assert!(forward.validate().is_ok());
}

#[test]
fn member_overload_trials_and_payload_errors_recover_without_leaking_facts() {
    let mut sources = SourceMap::new();
    let (models_source, models) = parsed(
        &mut sources,
        "models.ko",
        "package p\n\
         class Resolver {\n\
             fun choose(callback: (Int) -> Int): Int = 1\n\
             fun choose(callback: (String) -> String): String = \"text\"\n\
         }\n\
         enum class Maybe {\n\
             Some(item: Int), None;\n\
             fun payloadOrZero(): Int = when (this) {\n\
                 is Some -> item\n\
                 is None -> 0\n\
             }\n\
         }",
    );
    let (uses_source, uses) = parsed(
        &mut sources,
        "uses.ko",
        "package p\n\
         fun selected(resolver: Resolver): Int = resolver.choose({ input -> input + 1 })\n\
         fun mismatch(resolver: Resolver): String = resolver.choose({ input -> input + 1 })\n\
         fun payload(subject: Maybe): Int = subject.item\n\
         fun nullablePayload(subject: Maybe?): Int = subject.item",
    );
    let forward_inputs = [
        SourceUnitInput::new("root", "p/uses.ko", uses_source, &uses),
        SourceUnitInput::new("root", "p/models.ko", models_source, &models),
    ];
    let reverse_inputs = [forward_inputs[1], forward_inputs[0]];
    let (name_environment, type_environment) = standard_environments();
    let forward_names = validated_names(&sources, &forward_inputs, &name_environment);
    let reverse_names = validated_names(&sources, &reverse_inputs, &name_environment);
    let forward =
        check_compilation_unit_types(&sources, &forward_inputs, &forward_names, &type_environment)
            .expect("member errors stay in the recovery product");
    let reverse =
        check_compilation_unit_types(&sources, &reverse_inputs, &reverse_names, &type_environment)
            .expect("reversed member errors stay in the recovery product");

    assert_eq!(forward.expression_types(), reverse.expression_types());
    assert_eq!(forward.calls(), reverse.calls());
    assert_eq!(
        forward.aggregate_projections(),
        reverse.aggregate_projections()
    );
    assert_eq!(forward.diagnostics(), reverse.diagnostics());
    assert_eq!(
        forward
            .body_diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0084", "L0113", "L0113"]
    );
    assert_eq!(forward.calls().len(), 2);
    assert!(
        forward
            .calls()
            .iter()
            .all(|call| matches!(call.target(), UnitCallTarget::Symbol(_)))
    );
    assert_eq!(forward.aggregate_projections().len(), 1);
    assert!(matches!(
        forward.aggregate_projections()[0].receiver(),
        UnitAggregateProjectionReceiver::This(_)
    ));
    let payload_item = expression_with_text(&sources, &models, "item");
    assert!(matches!(
        forward
            .expression_type(UnitExpressionId::new(
                source_unit(&forward_names, models_source),
                payload_item,
            ))
            .and_then(|ty| forward.types().get(ty)),
        Some(UnitTypeKind::Builtin(BuiltinType::Int))
    ));
    assert!(forward.validate().is_err());
}

#[test]
fn member_visibility_shapes_and_owner_dependent_bounds_are_preserved() {
    let mut sources = SourceMap::new();
    let (models_source, models) = parsed(
        &mut sources,
        "models.ko",
        "package p\n\
         interface Marker<T>\n\
         interface GenericBase { fun <T> id(input: T): T }\n\
         class Marked : Marker<Int>\n\
         class Host<T>(private val secret: T) : GenericBase {\n\
             private fun hidden(): T = secret\n\
             fun same(other: Host<T>): T = other.hidden()\n\
             fun sameField(other: Host<T>): T = other.secret\n\
             override fun <R> id(input: R): R = input\n\
             fun <R : Marker<T>> accept(input: R): R = input\n\
             fun <A> make(input: A): A = input\n\
             fun <A, B> make(first: A, second: B): B = second\n\
             fun <A> tag(input: Int): Int = input\n\
             fun <A, B> tag(input: Int): Int = input\n\
         }",
    );
    let (uses_source, uses) = parsed(
        &mut sources,
        "uses.ko",
        "package p\n\
         fun valid(host: Host<Int>, marked: Marked): Int {\n\
             val inferred = host.accept(marked)\n\
             val explicit = host.accept<Marked>(marked)\n\
             val one = host.make(1)\n\
             val two = host.make(1, \"ok\")\n\
             val tagOne = host.tag<String>(1)\n\
             val tagTwo = host.tag<String, Long>(1)\n\
             return host.id(1)\n\
         }\n\
         fun privateField(host: Host<Int>): Int = host.secret\n\
         fun privateCall(host: Host<Int>): Int = host.hidden()\n\
         fun privateSafeField(host: Host<Int>?): Int? = host?.secret\n\
         fun privateSafeCall(host: Host<Int>?): Int? = host?.hidden()\n\
         fun publicSafeCall(host: Host<Int>?): Int? = host?.sameField(host)",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/uses.ko", uses_source, &uses),
        SourceUnitInput::new("root", "p/models.ko", models_source, &models),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("private access errors stay in the recovery product");

    assert_eq!(
        typed
            .body_diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0080", "L0080", "L0080", "L0080", "L0084"]
    );
    assert_eq!(
        typed
            .calls()
            .iter()
            .filter(|call| matches!(call.target(), UnitCallTarget::Symbol(_)))
            .count(),
        8
    );
    assert_eq!(typed.aggregate_projections().len(), 2);
    assert!(
        typed
            .aggregate_projections()
            .iter()
            .any(|projection| matches!(
                projection.receiver(),
                UnitAggregateProjectionReceiver::This(_)
            ))
    );
    assert!(typed.validate().is_err());
}

#[test]
fn chained_member_calls_on_qualified_constants_and_enum_cases_resolve_and_admit() {
    let mut sources = SourceMap::new();
    let (lib_source, lib) = parsed(
        &mut sources,
        "lib.ko",
        "package lib\n\
         enum class Color {\n\
             Red,\n\
             Blue;\n\
             fun label(): String = when (this) {\n\
                 is Color.Red -> \"red\"\n\
                 is Color.Blue -> \"blue\"\n\
             }\n\
         }\n\
         const val NUM: Int = 5\n\
         const val MSG: String = \"hi\"\n\
         object Config {\n\
             const val STEP: Int = 7\n\
             private const val SECRET: Int = 9\n\
         }\n\
         class Holder {\n\
             companion {\n\
                 const val TAG: Int = 11\n\
             }\n\
         }",
    );
    let (app_source, app) = parsed(
        &mut sources,
        "app.ko",
        "package app\n\
         import lib.Color\n\
         import lib.Config\n\
         import lib.Holder\n\
         object LocalConfig {\n\
             const val STEP: Int = 13\n\
         }\n\
         fun check(): Int {\n\
             val a: String = Color.Red.label()\n\
             val b: String = lib.Color.Blue.label()\n\
             val c: Int = lib.NUM.inv()\n\
             val d: String = lib.MSG.clone()\n\
             val e: Int = Config.STEP.inv()\n\
             val f: Int = lib.Config.STEP.inv()\n\
             val g: Int = Holder.TAG.inv()\n\
             val h: Int = lib.Holder.TAG.inv()\n\
             val i: Int = LocalConfig.STEP.inv()\n\
             return c + e + f + g + h + i\n\
         }",
    );
    let forward_inputs = [
        SourceUnitInput::new("root", "app/app.ko", app_source, &app),
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib),
    ];
    let reverse_inputs = [forward_inputs[1], forward_inputs[0]];
    let (name_environment, type_environment) = standard_environments();
    let forward_names = validated_names(&sources, &forward_inputs, &name_environment);
    let reverse_names = validated_names(&sources, &reverse_inputs, &name_environment);
    let forward =
        check_compilation_unit_types(&sources, &forward_inputs, &forward_names, &type_environment)
            .expect("chained member calls on qualified values type check internally");
    let reverse =
        check_compilation_unit_types(&sources, &reverse_inputs, &reverse_names, &type_environment)
            .expect("reversed chained member calls type check internally");

    assert!(
        forward.diagnostics().is_empty(),
        "{:?}",
        forward.diagnostics()
    );
    assert_eq!(forward.diagnostics(), reverse.diagnostics());
    assert_eq!(forward.expression_types(), reverse.expression_types());
    assert_eq!(forward.calls(), reverse.calls());
    assert_eq!(forward.constructions(), reverse.constructions());
    forward
        .validate_constants()
        .expect("chained member calls pass constant-enabled type admission");

    let (bad_priv_source, bad_priv) = parsed(
        &mut sources,
        "bad_priv.ko",
        "package app\nfun bad(): Int = lib.Config.SECRET.inv()",
    );
    let bad_priv_inputs = [
        SourceUnitInput::new("root", "app/bad_priv.ko", bad_priv_source, &bad_priv),
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib),
    ];
    let bad_priv_names = validated_names(&sources, &bad_priv_inputs, &name_environment);
    let bad_priv_typed = check_compilation_unit_types(
        &sources,
        &bad_priv_inputs,
        &bad_priv_names,
        &type_environment,
    )
    .expect("private chained constant remains recoverable");
    assert_eq!(
        bad_priv_typed
            .body_diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0154"]
    );
    assert!(bad_priv_typed.validate().is_err());

    let (bad_missing_source, bad_missing) = parsed(
        &mut sources,
        "bad_missing.ko",
        "package app\nfun bad(): String = lib.Color.Missing.label()",
    );
    let bad_missing_inputs = [
        SourceUnitInput::new(
            "root",
            "app/bad_missing.ko",
            bad_missing_source,
            &bad_missing,
        ),
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib),
    ];
    let index = index_compilation_unit(&sources, &bad_missing_inputs).expect("index bad missing");
    let raw_names =
        resolve_compilation_unit_names(&sources, &bad_missing_inputs, &index, &name_environment)
            .expect("resolve bad missing");
    assert_eq!(
        raw_names
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0080"]
    );
}

#[test]
fn safe_member_calls_after_qualified_paths_preserve_prefix_resolution() {
    let mut sources = SourceMap::new();
    let (lib_source, lib) = parsed(
        &mut sources,
        "lib.ko",
        "package lib\n\
         enum class Color {\n\
             Red,\n\
             Blue;\n\
             fun label(): String = when (this) {\n\
                 is Color.Red -> \"red\"\n\
                 is Color.Blue -> \"blue\"\n\
             }\n\
         }\n\
         object Counter {\n\
             fun greet(): String = \"hi\"\n\
         }\n\
         const val NUM: Int = 5\n\
         object Config {\n\
             const val STEP: Int = 7\n\
             private const val SECRET: Int = 9\n\
         }",
    );
    let (app_source, app) = parsed(
        &mut sources,
        "app.ko",
        "package app\n\
         import lib.Color\n\
         import lib.Config\n\
         object LocalConfig {\n\
             const val STEP: Int = 13\n\
         }\n\
         fun safeEnum(): String? = Color.Red?.label()\n\
         fun safeQualifiedEnum(): String? = lib.Color.Blue?.label()\n\
         fun safeSingleton(): String? = lib.Counter?.greet()\n\
         fun safeTopConst(): Int? = lib.NUM?.inv()\n\
         fun safeObjConst(): Int? = Config.STEP?.inv()\n\
         fun safeQualifiedObjConst(): Int? = lib.Config.STEP?.inv()\n\
         fun safeLocalObjConst(): Int? = LocalConfig.STEP?.inv()",
    );
    let forward_inputs = [
        SourceUnitInput::new("root", "app/app.ko", app_source, &app),
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib),
    ];
    let reverse_inputs = [forward_inputs[1], forward_inputs[0]];
    let (name_environment, type_environment) = standard_environments();
    let forward_names = validated_names(&sources, &forward_inputs, &name_environment);
    let reverse_names = validated_names(&sources, &reverse_inputs, &name_environment);
    let forward =
        check_compilation_unit_types(&sources, &forward_inputs, &forward_names, &type_environment)
            .expect("safe calls after qualified paths type check internally");
    let reverse =
        check_compilation_unit_types(&sources, &reverse_inputs, &reverse_names, &type_environment)
            .expect("reversed safe calls after qualified paths type check internally");

    assert!(
        forward.diagnostics().is_empty(),
        "{:?}",
        forward.diagnostics()
    );
    assert_eq!(forward.diagnostics(), reverse.diagnostics());
    assert_eq!(forward.expression_types(), reverse.expression_types());
    forward
        .validate_constants()
        .expect("safe calls after qualified paths pass constant-enabled admission");

    let (bad_priv_source, bad_priv) = parsed(
        &mut sources,
        "bad_safe_priv.ko",
        "package app\nfun bad(): Int? = lib.Config.SECRET?.inv()",
    );
    let bad_priv_inputs = [
        SourceUnitInput::new("root", "app/bad_safe_priv.ko", bad_priv_source, &bad_priv),
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib),
    ];
    let bad_priv_names = validated_names(&sources, &bad_priv_inputs, &name_environment);
    let bad_priv_typed = check_compilation_unit_types(
        &sources,
        &bad_priv_inputs,
        &bad_priv_names,
        &type_environment,
    )
    .expect("private constant before safe call remains recoverable");
    assert_eq!(
        bad_priv_typed
            .body_diagnostics()
            .iter()
            .map(|diagnostic| (
                diagnostic.code().to_string(),
                sources.slice(diagnostic.primary_span()).expect("span"),
            ))
            .collect::<Vec<_>>(),
        [("L0154".to_owned(), "SECRET")]
    );

    let (bad_missing_source, bad_missing) = parsed(
        &mut sources,
        "bad_safe_missing.ko",
        "package app\nfun bad(): String? = lib.Color.Missing?.label()",
    );
    let bad_missing_inputs = [
        SourceUnitInput::new(
            "root",
            "app/bad_safe_missing.ko",
            bad_missing_source,
            &bad_missing,
        ),
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib),
    ];
    let index = index_compilation_unit(&sources, &bad_missing_inputs).expect("index bad missing");
    let raw_names =
        resolve_compilation_unit_names(&sources, &bad_missing_inputs, &index, &name_environment)
            .expect("resolve bad missing");
    assert_eq!(
        raw_names
            .diagnostics()
            .iter()
            .map(|diagnostic| (
                diagnostic.code().to_string(),
                sources.slice(diagnostic.primary_span()).expect("span"),
            ))
            .collect::<Vec<_>>(),
        [("L0080".to_owned(), "Missing")]
    );
}

#[test]
fn same_file_private_companion_method_call_reports_l0080_instead_of_deferred() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "companion_privacy.ko",
        "package app\n\
         class Holder {\n\
             fun viaClass(): Int = Holder.secret()\n\
             companion {\n\
                 private fun secret(): Int = 42\n\
                 fun open(): Int = secret()\n\
             }\n\
         }\n\
         interface Tagged {\n\
             companion {\n\
                 private fun hidden(): Int = 7\n\
             }\n\
         }\n\
         fun outsideClass(): Int = Holder.secret()\n\
         fun outsideInterface(): Int = Tagged.hidden()",
    );
    let inputs = [SourceUnitInput::new(
        "root",
        "app/companion_privacy.ko",
        source,
        &file,
    )];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("private companion calls stay in the recovery product");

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
            ("L0080".to_owned(), "secret"),
            ("L0080".to_owned(), "hidden"),
        ]
    );
    assert!(typed.validate().is_err());
}

#[test]
fn smart_casted_enum_case_method_calls_and_private_visibility_resolve() {
    let mut sources = SourceMap::new();
    let (lib_source, lib) = parsed(
        &mut sources,
        "lib.ko",
        "package lib\n\
         interface Greet {\n\
             fun tag(): String\n\
             fun greet(): String = \"hi:\" + this.tag()\n\
         }\n\
         enum class Color: Greet {\n\
             Red,\n\
             Blue(shade: Int);\n\
             override fun tag(): String = when (this) {\n\
                 is Color.Red -> \"red\"\n\
                 is Color.Blue -> \"blue\"\n\
             }\n\
             fun label(): String = \"lbl:\" + this.tag()\n\
             private fun secret(): String = \"secret\"\n\
             fun selfInWhen(): String = when (this) {\n\
                 is Color.Red -> this.label()\n\
                 is Color.Blue -> this.secret()\n\
             }\n\
         }\n\
         enum class Maybe<T> {\n\
             Some(value: T),\n\
             None;\n\
             fun hasValue(): Boolean = when (this) {\n\
                 is Maybe.Some -> true\n\
                 is Maybe.None -> false\n\
             }\n\
         }",
    );
    let (app_source, app) = parsed(
        &mut sources,
        "app.ko",
        "package app\n\
         fun runColor(c: lib.Color): String = when (c) {\n\
             is lib.Color.Red -> c.label()\n\
             is lib.Color.Blue -> c.greet()\n\
         }\n\
         fun runMaybe(m: lib.Maybe<Int>): Boolean = when (m) {\n\
             is lib.Maybe.Some -> m.hasValue()\n\
             is lib.Maybe.None -> m.hasValue()\n\
         }",
    );
    let forward_inputs = [
        SourceUnitInput::new("root", "app/app.ko", app_source, &app),
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib),
    ];
    let reverse_inputs = [forward_inputs[1], forward_inputs[0]];
    let (name_environment, type_environment) = standard_environments();
    let forward_names = validated_names(&sources, &forward_inputs, &name_environment);
    let reverse_names = validated_names(&sources, &reverse_inputs, &name_environment);
    let forward =
        check_compilation_unit_types(&sources, &forward_inputs, &forward_names, &type_environment)
            .expect("smart-casted enum method calls type check internally");
    let reverse =
        check_compilation_unit_types(&sources, &reverse_inputs, &reverse_names, &type_environment)
            .expect("reversed smart-casted enum method calls type check internally");

    assert!(
        forward.diagnostics().is_empty(),
        "{:?}",
        forward.diagnostics()
    );
    assert_eq!(forward.diagnostics(), reverse.diagnostics());
    assert_eq!(forward.expression_types(), reverse.expression_types());
    assert_eq!(forward.calls(), reverse.calls());
    // Ensure calls on smart-casted enum receivers actually published call descriptors.
    assert!(forward.calls().len() >= 6);
    assert!(forward.validate().is_ok());

    let (bad_source, bad) = parsed(
        &mut sources,
        "bad_priv.ko",
        "package app\n\
         fun bad(c: lib.Color): String = when (c) {\n\
             is lib.Color.Red -> c.secret()\n\
             is lib.Color.Blue -> \"ok\"\n\
         }",
    );
    let bad_inputs = [
        SourceUnitInput::new("root", "app/bad_priv.ko", bad_source, &bad),
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib),
    ];
    let bad_names = validated_names(&sources, &bad_inputs, &name_environment);
    let bad_typed =
        check_compilation_unit_types(&sources, &bad_inputs, &bad_names, &type_environment)
            .expect("private smart-casted enum method call stays recoverable");
    assert_eq!(
        bad_typed
            .body_diagnostics()
            .iter()
            .map(|diagnostic| (
                diagnostic.code().to_string(),
                sources.slice(diagnostic.primary_span()).expect("span"),
            ))
            .collect::<Vec<_>>(),
        [("L0080".to_owned(), "secret")]
    );
    assert!(bad_typed.validate().is_err());
}

#[test]
fn smart_casted_enum_case_satisfies_user_interface_bounds() {
    let mut sources = SourceMap::new();
    let (lib_source, lib) = parsed(
        &mut sources,
        "lib.ko",
        "package lib\n\
         interface Greet {\n\
             fun tag(): String\n\
             fun greet(): String = \"hi:\" + this.tag()\n\
         }\n\
         enum class Color: Greet {\n\
             Red,\n\
             Blue;\n\
             override fun tag(): String = when (this) {\n\
                 is Color.Red -> \"red\"\n\
                 is Color.Blue -> \"blue\"\n\
             }\n\
             fun viaGenericSelf(): String = when (this) {\n\
                 is Color.Red -> passGreet(this)\n\
                 is Color.Blue -> passGreet(this)\n\
             }\n\
         }\n\
         enum class Plain { A, B }\n\
         enum class Maybe<T> {\n\
             Some(value: T),\n\
             None\n\
         }\n\
         fun <T: Greet> passGreet(x: T): String = x.greet()",
    );
    let (app_source, app) = parsed(
        &mut sources,
        "app.ko",
        "package app\n\
         fun <T: lib.Greet> callGreet(x: T): String = x.greet()\n\
         class Holder<T: lib.Greet>(val item: T)\n\
         fun <T: Copyable> takeMaybe(m: lib.Maybe<T>, fallback: T): T = when (m) {\n\
             is lib.Maybe.Some -> m.value\n\
             is lib.Maybe.None -> fallback\n\
         }\n\
         fun runColor(c: lib.Color): String = when (c) {\n\
             is lib.Color.Red -> callGreet(c)\n\
             is lib.Color.Blue -> Holder(c).item.greet()\n\
         }\n\
         fun runMaybe(m: lib.Maybe<Int>): Int = when (m) {\n\
             is lib.Maybe.Some -> takeMaybe(m, 0)\n\
             is lib.Maybe.None -> takeMaybe(m, 99)\n\
         }",
    );
    let forward_inputs = [
        SourceUnitInput::new("root", "app/app.ko", app_source, &app),
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib),
    ];
    let reverse_inputs = [forward_inputs[1], forward_inputs[0]];
    let (name_environment, type_environment) = standard_environments();
    let forward_names = validated_names(&sources, &forward_inputs, &name_environment);
    let reverse_names = validated_names(&sources, &reverse_inputs, &name_environment);
    let forward =
        check_compilation_unit_types(&sources, &forward_inputs, &forward_names, &type_environment)
            .expect("smart-casted enum interface bounds type check internally");
    let reverse =
        check_compilation_unit_types(&sources, &reverse_inputs, &reverse_names, &type_environment)
            .expect("reversed smart-casted enum interface bounds type check internally");

    assert!(
        forward.diagnostics().is_empty(),
        "{:?}",
        forward.diagnostics()
    );
    assert_eq!(forward.diagnostics(), reverse.diagnostics());
    assert_eq!(forward.expression_types(), reverse.expression_types());
    assert_eq!(forward.calls(), reverse.calls());
    assert!(forward.validate().is_ok());

    let (bad_source, bad) = parsed(
        &mut sources,
        "bad_bound.ko",
        "package app\n\
         fun <T: lib.Greet> callGreet(x: T): String = x.greet()\n\
         fun bad(p: lib.Plain): String = when (p) {\n\
             is lib.Plain.A -> callGreet(p)\n\
             is lib.Plain.B -> \"ok\"\n\
         }",
    );
    let bad_inputs = [
        SourceUnitInput::new("root", "app/bad_bound.ko", bad_source, &bad),
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib),
    ];
    let bad_names = validated_names(&sources, &bad_inputs, &name_environment);
    let bad_typed =
        check_compilation_unit_types(&sources, &bad_inputs, &bad_names, &type_environment)
            .expect("unimplemented interface bound on smart-casted enum stays recoverable");
    assert_eq!(
        bad_typed
            .body_diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0093"]
    );
    assert!(bad_typed.validate().is_err());
}

#[test]
fn package_qualified_calls_colliding_with_intrinsic_member_names_do_not_ice() {
    let mut sources = SourceMap::new();
    let (lib_source, lib) = parsed(
        &mut sources,
        "lib.ko",
        "package lib\n\
         fun clone(x: Int): Int = x + 1\n\
         fun inv(x: Int): Int = x + 2\n\
         fun toLong(x: Int): Int = x + 3\n\
         fun share(x: Int): Int = x + 4\n\
         fun add(x: Int): Int = x + 5\n\
         fun clear(x: Int): Int = x + 6\n\
         fun removeAt(x: Int): Int = x + 7\n\
         fun removeLast(x: Int): Int = x + 8\n\
         fun removeFirst(x: Int): Int = x + 9\n\
         fun insertAt(x: Int): Int = x + 10\n\
         fun get(x: Int): Int = x + 11\n\
         class Holder {\n\
             companion {\n\
                 fun clone(x: Int): Int = x + 20\n\
                 fun inv(x: Int): Int = x + 21\n\
                 fun share(x: Int): Int = x + 22\n\
                 fun add(x: Int): Int = x + 23\n\
             }\n\
         }\n\
         object Counter {\n\
             fun clone(x: Int): Int = x + 30\n\
             fun inv(x: Int): Int = x + 31\n\
             fun share(x: Int): Int = x + 32\n\
             fun clear(x: Int): Int = x + 33\n\
         }",
    );
    let (sub_source, sub) = parsed(
        &mut sources,
        "sub.ko",
        "package lib.sub\n\
         fun clone(x: Int): Int = x + 40\n\
         fun inv(x: Int): Int = x + 41\n\
         fun share(x: Int): Int = x + 42\n\
         fun add(x: Int): Int = x + 43",
    );
    let (app_source, app) = parsed(
        &mut sources,
        "app.ko",
        "package app\n\
         fun run(): Int {\n\
             val a = lib.clone(1)\n\
             val b = lib.inv(1)\n\
             val c = lib.toLong(1)\n\
             val d = lib.share(1)\n\
             val e = lib.add(1)\n\
             val f = lib.clear(1)\n\
             val g = lib.removeAt(1)\n\
             val h = lib.removeLast(1)\n\
             val i = lib.removeFirst(1)\n\
             val j = lib.insertAt(1)\n\
             val k = lib.get(1)\n\
             val l = lib.sub.clone(1)\n\
             val m = lib.sub.inv(1)\n\
             val n = lib.sub.share(1)\n\
             val o = lib.sub.add(1)\n\
             val p = lib.Holder.clone(1)\n\
             val q = lib.Holder.inv(1)\n\
             val r = lib.Holder.share(1)\n\
             val s = lib.Holder.add(1)\n\
             val t = lib.Counter.clone(1)\n\
             val u = lib.Counter.inv(1)\n\
             val v = lib.Counter.share(1)\n\
             val w = lib.Counter.clear(1)\n\
             return a + b + c + d + e + f + g + h + i + j + k + l + m + n + o + p + q + r + s + t + u + v + w\n\
         }",
    );
    let forward_inputs = [
        SourceUnitInput::new("root", "app/app.ko", app_source, &app),
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib),
        SourceUnitInput::new("root", "lib/sub/sub.ko", sub_source, &sub),
    ];
    let reverse_inputs = [forward_inputs[2], forward_inputs[1], forward_inputs[0]];
    let (name_environment, type_environment) = standard_environments();
    let forward_names = validated_names(&sources, &forward_inputs, &name_environment);
    let reverse_names = validated_names(&sources, &reverse_inputs, &name_environment);
    let forward =
        check_compilation_unit_types(&sources, &forward_inputs, &forward_names, &type_environment)
            .expect("package-qualified calls colliding with intrinsic names type check cleanly");
    let reverse =
        check_compilation_unit_types(&sources, &reverse_inputs, &reverse_names, &type_environment)
            .expect("reversed package-qualified calls type check cleanly");

    assert!(
        forward.diagnostics().is_empty(),
        "{:?}",
        forward.diagnostics()
    );
    assert_eq!(forward.diagnostics(), reverse.diagnostics());
    assert_eq!(forward.expression_types(), reverse.expression_types());
    assert_eq!(forward.calls(), reverse.calls());
    assert_eq!(forward.calls().len(), 23);
    assert!(forward.validate().is_ok());
}

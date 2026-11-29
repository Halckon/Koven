use super::*;

#[test]
fn bounded_member_call_uses_inherited_signature_and_keeps_parameter_receiver() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "main.ko",
        "interface Base<V> { fun echo(value: V): V }\n\
         interface Child<A>: Base<A> {}\n\
         fun <T: Child<Int>> read(x: T): Int = x.echo(7)",
    );
    let inputs = [SourceUnitInput::new("root", "main.ko", source, &file)];
    let (names_env, types_env) = standard_environments();
    let names = validated_names(&sources, &inputs, &names_env);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types_env).unwrap();
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());

    let base = typed
        .signatures()
        .declaration(declaration(&names, "Base"))
        .and_then(|signature| signature.nominal())
        .unwrap();
    let [call] = typed.calls() else {
        panic!("expected one member call");
    };
    let lang_frontend::type_checking::UnitCallableTarget::Symbol(requirement) =
        base.members()[0].target()
    else {
        panic!("expected a source interface member");
    };
    assert_eq!(call.target(), UnitCallTarget::Symbol(requirement));
    let receiver = call.receiver().unwrap();
    assert_eq!(receiver.mode(), ParameterMode::Borrow);
    let read = typed
        .signatures()
        .declaration(declaration(&names, "read"))
        .and_then(|signature| signature.callable())
        .unwrap();
    assert_eq!(receiver.ty(), read.parameters()[0].ty());
    assert!(matches!(
        typed.types().get(call.arguments()[0].parameter_type()),
        Some(UnitTypeKind::Builtin(BuiltinType::Int))
    ));
    assert!(typed.validate().is_ok());
}

#[test]
fn bounded_generic_member_checks_storage_only_in_the_selected_body() {
    for (default_body, override_body, expected) in [
        ("1", "{ val items = listOf<Y>(); return 2 }", &["L0125"][..]),
        ("{ val items = listOf<X>(); return 1 }", "2", &[][..]),
    ] {
        let mut sources = SourceMap::new();
        let text = format!(
            "interface Action {{ fun <X> apply(): Int {} {default_body} }}\n\
             class C(): Action {{ override fun <Y> apply(): Int {} {override_body} }}\n\
             fun <T: Action> invoke(value: T): Int = value.apply<Nothing>()\n\
             fun main(): Unit {{ val value = invoke(C()) }}",
            if default_body.starts_with('{') {
                ""
            } else {
                "="
            },
            if override_body.starts_with('{') {
                ""
            } else {
                "="
            },
        );
        let (source, file) = parsed(&mut sources, "main.ko", &text);
        let inputs = [SourceUnitInput::new("root", "main.ko", source, &file)];
        let (names_env, types_env) = standard_environments();
        let names = validated_names(&sources, &inputs, &names_env);
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types_env).unwrap();
        assert_eq!(
            typed
                .diagnostics()
                .iter()
                .map(|d| d.code().to_string())
                .collect::<Vec<_>>(),
            expected,
            "{text}"
        );
    }
}

#[test]
fn default_self_checks_only_the_instantiated_overrides_storage() {
    for (default_body, override_body, expected) in [
        (
            "= 1",
            "{ val items = listOf<Y>(); return 2 }",
            &["L0125"][..],
        ),
        ("{ val items = listOf<X>(); return 1 }", "= 2", &[][..]),
    ] {
        let mut sources = SourceMap::new();
        let text = format!(
            "interface Action {{\n\
                 fun <X> apply(): Int {default_body}\n\
                 fun through(): Int = this.apply<Nothing>()\n\
             }}\n\
             class C(): Action {{ override fun <Y> apply(): Int {override_body} }}\n\
             fun <T: Action> invoke(value: T): Int = value.through()\n\
             fun main(): Unit {{ val value = invoke(C()) }}"
        );
        let (source, file) = parsed(&mut sources, "main.ko", &text);
        let inputs = [SourceUnitInput::new("root", "main.ko", source, &file)];
        let (names_env, types_env) = standard_environments();
        let names = validated_names(&sources, &inputs, &names_env);
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types_env).unwrap();
        assert_eq!(
            typed
                .diagnostics()
                .iter()
                .map(|d| d.code().to_string())
                .collect::<Vec<_>>(),
            expected,
            "{text}"
        );
    }
}

#[test]
fn concrete_override_publishes_static_abstract_requirement_dispatch() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "p/main.ko",
        "package p\n\
         interface Readable {\n\
             fun read(): Int\n\
             fun throughRequirement(): Int = this.read()\n\
         }\n\
         class Child: Readable {\n\
             override fun read(): Int = 7\n\
         }",
    );
    let inputs = [SourceUnitInput::new("root", "p/main.ko", source, &file)];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("unit type checking succeeds internally");

    assert!(typed.diagnostics().is_empty());
    let readable = typed
        .signatures()
        .declaration(declaration(&names, "Readable"))
        .and_then(|signature| signature.nominal())
        .expect("Readable signature");
    let child = typed
        .signatures()
        .declaration(declaration(&names, "Child"))
        .and_then(|signature| signature.nominal())
        .expect("Child signature");
    let requirement = readable
        .members()
        .iter()
        .find(|member| member.name() == "read")
        .expect("abstract requirement")
        .target();
    let implementation = child
        .members()
        .iter()
        .find(|member| member.name() == "read")
        .expect("concrete override")
        .target();

    assert_eq!(child.static_dispatch_overrides().len(), 1);
    assert_eq!(
        child.static_dispatch_overrides()[0].requirement(),
        requirement
    );
    assert_eq!(
        child.static_dispatch_overrides()[0].implementation(),
        implementation
    );
    assert_eq!(
        child.static_dispatch_overrides()[0].implementation_owner(),
        child.ty()
    );
    assert!(typed.clone().validate().is_ok());
}

#[test]
fn inherited_replacements_publish_ancestor_requirement_dispatch() {
    for (replacement, expected_owner) in [
        ("fun read(): Int = 7", "Derived"),
        ("fun read(): Int", "Child"),
    ] {
        let mut sources = SourceMap::new();
        let text = format!(
            "package p\n\
             interface Base {{\n\
                 fun read(): Int\n\
                 fun throughRequirement(): Int = this.read()\n\
             }}\n\
             interface Derived: Base {{ {replacement} }}\n\
             class Child: Derived {{\n\
                 {}\n\
             }}",
            if expected_owner == "Child" {
                "override fun read(): Int = 7"
            } else {
                ""
            }
        );
        let (source, file) = parsed(&mut sources, "p/main.ko", &text);
        let inputs = [SourceUnitInput::new("root", "p/main.ko", source, &file)];
        let (name_environment, type_environment) = standard_environments();
        let names = validated_names(&sources, &inputs, &name_environment);
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
            .expect("unit type checking succeeds internally");

        assert!(typed.diagnostics().is_empty(), "{replacement}");
        let base = typed
            .signatures()
            .declaration(declaration(&names, "Base"))
            .and_then(|signature| signature.nominal())
            .expect("Base signature");
        let expected = typed
            .signatures()
            .declaration(declaration(&names, expected_owner))
            .and_then(|signature| signature.nominal())
            .expect("effective implementation owner");
        let derived = typed
            .signatures()
            .declaration(declaration(&names, "Derived"))
            .and_then(|signature| signature.nominal())
            .expect("Derived signature");
        let child = typed
            .signatures()
            .declaration(declaration(&names, "Child"))
            .and_then(|signature| signature.nominal())
            .expect("Child signature");
        let mut requirements = vec![(
            base.members()
                .iter()
                .find(|member| member.name() == "read")
                .expect("ancestor abstract requirement")
                .target(),
            base.ty(),
        )];
        if expected_owner == "Child" {
            requirements.push((
                derived
                    .members()
                    .iter()
                    .find(|member| member.name() == "read")
                    .expect("intermediate abstract requirement")
                    .target(),
                derived.ty(),
            ));
        }
        let implementation = expected
            .members()
            .iter()
            .find(|member| member.name() == "read")
            .expect("effective implementation")
            .target();

        assert_eq!(child.static_dispatch_overrides().len(), requirements.len());
        for (requirement, requirement_owner) in requirements {
            let dispatch = child
                .static_dispatch_overrides()
                .iter()
                .find(|dispatch| {
                    dispatch.requirement() == requirement
                        && dispatch.implementation() == implementation
                })
                .expect("ancestor requirement dispatch");
            assert_eq!(dispatch.requirement_owner(), requirement_owner);
            assert_eq!(dispatch.implementation_owner(), expected.ty());
        }
        assert!(typed.clone().validate().is_ok());
    }
}

#[test]
fn unique_unrelated_default_publishes_abstract_requirement_dispatch() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "p/main.ko",
        "package p\n\
         interface Required {\n\
             fun read(): Int\n\
             fun throughRequirement(): Int = this.read()\n\
         }\n\
         interface Provided { fun read(): Int = 7 }\n\
         class Child: Required, Provided {}",
    );
    let inputs = [SourceUnitInput::new("root", "p/main.ko", source, &file)];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("unit type checking succeeds internally");

    assert!(typed.diagnostics().is_empty());
    let required = typed
        .signatures()
        .declaration(declaration(&names, "Required"))
        .and_then(|signature| signature.nominal())
        .expect("Required signature");
    let provided = typed
        .signatures()
        .declaration(declaration(&names, "Provided"))
        .and_then(|signature| signature.nominal())
        .expect("Provided signature");
    let child = typed
        .signatures()
        .declaration(declaration(&names, "Child"))
        .and_then(|signature| signature.nominal())
        .expect("Child signature");
    let requirement = required.members()[0].target();
    let implementation = provided.members()[0].target();
    let dispatch = child
        .static_dispatch_overrides()
        .first()
        .expect("unique inherited default dispatch");

    assert_eq!(child.static_dispatch_overrides().len(), 1);
    assert_eq!(dispatch.requirement(), requirement);
    assert_eq!(dispatch.requirement_owner(), required.ty());
    assert_eq!(dispatch.implementation(), implementation);
    assert_eq!(dispatch.implementation_owner(), provided.ty());
    assert!(typed.clone().validate().is_ok());
}

#[test]
fn interface_replacement_checks_every_same_shape_contract() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "p/main.ko",
        "package p\n\
         interface Matching { fun read(): Int }\n\
         interface Mismatched { fun read(): Long }\n\
         interface Combined: Matching, Mismatched { fun read(): Int }",
    );
    let inputs = [SourceUnitInput::new("root", "p/main.ko", source, &file)];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("replacement diagnostics remain recoverable");

    assert_eq!(
        typed
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0099"]
    );
}

#[test]
fn incompatible_unique_default_does_not_satisfy_abstract_requirement() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "p/main.ko",
        "package p\n\
         interface Required { fun read(): Int }\n\
         interface Incompatible { fun read(): Long = 1L }\n\
         class Child: Required, Incompatible {}",
    );
    let inputs = [SourceUnitInput::new("root", "p/main.ko", source, &file)];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("missing implementation diagnostics remain recoverable");

    assert_eq!(
        typed
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0101"]
    );
    let child = typed
        .signatures()
        .declaration(declaration(&names, "Child"))
        .and_then(|signature| signature.nominal())
        .expect("Child signature");
    assert!(child.static_dispatch_overrides().is_empty());
    assert!(typed.validate().is_err());
}

#[test]
fn instance_receiver_contracts_and_call_origins_are_source_qualified() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "receivers.ko",
        "package p\n\
         class Holder<T>(val item: T) {\n\
             fun echo(input: T): T = input\n\
             borrow fun same(input: T): T = input\n\
             inout fun replace(own input: T): T = input\n\
             fun nested(input: T): T = echo(input)\n\
             fun current(): T = item\n\
         }\n\
         interface Root<T> { fun identity(input: T): T = input }\n\
         interface Parent<T>: Root<T>\n\
         class Child<T>: Parent<T> {\n\
             fun fromDefault(input: T): T = super<Parent<T>>.identity(input)\n\
         }\n\
         object Registry { fun ping(): Int = 1 }\n\
         fun use(holder: Holder<Int>): Int = holder.echo(1)\n\
         fun objectUse(): Int = Registry.ping()",
    );
    let inputs = [SourceUnitInput::new(
        "root",
        "p/receivers.ko",
        source,
        &file,
    )];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("receiver contracts type check");

    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    let holder = typed
        .signatures()
        .declaration(declaration(&names, "Holder"))
        .and_then(|signature| signature.nominal())
        .expect("Holder nominal signature");
    let receiver_modes = holder
        .members()
        .iter()
        .map(|member| {
            (
                member.name(),
                member.receiver().expect("instance receiver").mode(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        receiver_modes,
        [
            ("echo", ParameterMode::Borrow),
            ("same", ParameterMode::Borrow),
            ("replace", ParameterMode::Inout),
            ("nested", ParameterMode::Borrow),
            ("current", ParameterMode::Borrow),
        ]
    );

    let unit = source_unit(&names, source);
    let explicit = expression_with_text(&sources, &file, "holder.echo(1)");
    let implicit = expression_with_text(&sources, &file, "echo(input)");
    let default_call = expression_with_text(&sources, &file, "super<Parent<T>>.identity(input)");
    let object_call = expression_with_text(&sources, &file, "Registry.ping()");
    let explicit_receiver = typed
        .call(UnitExpressionId::new(unit, explicit))
        .and_then(|call| call.receiver())
        .expect("explicit receiver fact");
    let implicit_receiver = typed
        .call(UnitExpressionId::new(unit, implicit))
        .and_then(|call| call.receiver())
        .expect("implicit receiver fact");
    assert!(matches!(
        explicit_receiver.origin(),
        UnitCallReceiverOrigin::Expression(_)
    ));
    assert_eq!(explicit_receiver.mode(), ParameterMode::Borrow);
    assert_eq!(explicit_receiver.category(), ExpressionCategory::Place);
    assert!(!explicit_receiver.is_qualified_super());
    assert!(matches!(
        implicit_receiver.origin(),
        UnitCallReceiverOrigin::ImplicitThis(owner) if owner == declaration(&names, "Holder")
    ));
    let default_receiver = typed
        .call(UnitExpressionId::new(unit, default_call))
        .and_then(|call| call.receiver())
        .expect("super default receiver fact");
    assert!(matches!(
        default_receiver.origin(),
        UnitCallReceiverOrigin::ImplicitThis(owner) if owner == declaration(&names, "Child")
    ));
    assert!(default_receiver.is_qualified_super());
    assert!(
        typed
            .call(UnitExpressionId::new(unit, object_call))
            .and_then(|call| call.receiver())
            .is_some()
    );
    let bare_field = expression_with_text(&sources, &file, "item");
    assert!(matches!(
        typed
            .aggregate_projection(UnitExpressionId::new(unit, bare_field))
            .expect("bare field projection")
            .receiver(),
        UnitAggregateProjectionReceiver::This(owner) if owner == declaration(&names, "Holder")
    ));
}

#[test]
fn unit_super_uses_the_selected_receiver_mode_and_exact_interface_instance() {
    let mut sources = SourceMap::new();
    let (valid_source, valid) = parsed(
        &mut sources,
        "valid-super.ko",
        "package valid\n\
         interface Mixed {\n\
             inout fun choose(input: Int): Int = 1\n\
             fun choose(input: String): Int = 2\n\
         }\n\
         class Good: Mixed { fun run(): Int = super<Mixed>.choose(\"ok\") }",
    );
    let valid_inputs = [SourceUnitInput::new(
        "root",
        "valid/valid-super.ko",
        valid_source,
        &valid,
    )];
    let (name_environment, type_environment) = standard_environments();
    let valid_names = validated_names(&sources, &valid_inputs, &name_environment);
    let valid_typed =
        check_compilation_unit_types(&sources, &valid_inputs, &valid_names, &type_environment)
            .expect("valid super overload remains recoverable");
    assert!(
        valid_typed.diagnostics().is_empty(),
        "{:?}",
        valid_typed.diagnostics()
    );

    let mut sources = SourceMap::new();
    let (mode_source, mode) = parsed(
        &mut sources,
        "invalid-mode-super.ko",
        "package mode\n\
         interface Mixed {\n\
             inout fun choose(input: Int): Int = 1\n\
             fun choose(input: String): Int = 2\n\
         }\n\
         class Bad: Mixed { fun run(): Int = super<Mixed>.choose(1) }",
    );
    let mode_inputs = [SourceUnitInput::new(
        "root",
        "mode/invalid-mode-super.ko",
        mode_source,
        &mode,
    )];
    let mode_names = validated_names(&sources, &mode_inputs, &name_environment);
    let mode_typed =
        check_compilation_unit_types(&sources, &mode_inputs, &mode_names, &type_environment)
            .expect("invalid selected super receiver remains recoverable");
    assert_eq!(
        mode_typed
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0100"]
    );

    let mut sources = SourceMap::new();
    let (invalid_source, invalid) = parsed(
        &mut sources,
        "invalid-super.ko",
        "package invalid\n\
         interface Generic<T> { fun echo(input: T): T = input }\n\
         class Bad: Generic<Int> {\n\
             fun run(): String = super<Generic<String>>.echo(\"wrong\")\n\
         }",
    );
    let invalid_inputs = [SourceUnitInput::new(
        "root",
        "invalid/invalid-super.ko",
        invalid_source,
        &invalid,
    )];
    let invalid_names = validated_names(&sources, &invalid_inputs, &name_environment);
    let invalid_typed =
        check_compilation_unit_types(&sources, &invalid_inputs, &invalid_names, &type_environment)
            .expect("invalid generic super qualifier remains recoverable");
    assert_eq!(
        invalid_typed
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0099"]
    );
}

#[test]
fn object_rejects_non_borrow_receiver_at_the_marker() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "object-receiver.ko",
        "package p\nobject Registry { inout fun reset(): Unit {} }",
    );
    let inputs = [SourceUnitInput::new(
        "root",
        "p/object-receiver.ko",
        source,
        &file,
    )];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("object receiver diagnostic remains recoverable");
    assert_eq!(
        typed
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0099"]
    );
    assert_eq!(
        sources
            .slice(typed.diagnostics()[0].primary_span())
            .expect("object receiver primary"),
        "inout"
    );
}

#[test]
fn cross_package_bare_imported_singleton_member_calls_preserve_receiver_and_object_value_role() {
    let mut sources = SourceMap::new();
    let (lib_source, lib_file) = parsed(
        &mut sources,
        "lib.ko",
        "package lib\n\
         public object Counter {\n\
             fun ping(value: Int): Int = value\n\
             fun open(value: Int): Int = value\n\
             fun open(value: String): Int = 2\n\
             private fun open(value: Boolean): Int = 3\n\
         }\n\
         public class Host {\n\
             companion {\n\
                 fun make(): Int = 9\n\
             }\n\
         }",
    );
    let (app_source, app_file) = parsed(
        &mut sources,
        "app.ko",
        "package app\n\
         import lib.Counter\n\
         import lib.Counter as AliasCounter\n\
         import lib.Host\n\
         class Caller {\n\
             fun fromMethod(): Int = Counter.ping(7)\n\
         }\n\
         fun bare(): Int = Counter.ping(1)\n\
         fun aliased(): Int = AliasCounter.ping(2)\n\
         fun grouped(): Int = (Counter).ping(3)\n\
         fun qualified(): Int = lib.Counter.ping(4)\n\
         fun overloaded(): Int = Counter.open(5) + Counter.open(\"ok\")\n\
         fun companionCall(): Int = Host.make() + lib.Host.make()",
    );
    let (name_environment, type_environment) = standard_environments();
    let forward = [
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib_file),
        SourceUnitInput::new("root", "app/app.ko", app_source, &app_file),
    ];
    let reverse = [forward[1], forward[0]];

    for inputs in [forward, reverse] {
        let names = validated_names(&sources, &inputs, &name_environment);
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
            .expect("cross-package singleton member calls must not fail with missing declaration");
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());

        let app_unit = source_unit(&names, app_source);
        let counter_decl = declaration(&names, "Counter");
        let counter_type = typed
            .signatures()
            .declaration(counter_decl)
            .expect("Counter declaration signature")
            .ty();
        let caller_decl = declaration(&names, "Caller");
        let caller_type = typed
            .signatures()
            .declaration(caller_decl)
            .expect("Caller declaration signature")
            .ty();

        for call_text in [
            "Counter.ping(7)",
            "Counter.ping(1)",
            "AliasCounter.ping(2)",
            "(Counter).ping(3)",
            "lib.Counter.ping(4)",
            "Counter.open(5)",
            "Counter.open(\"ok\")",
        ] {
            let call_expr = expression_with_text(&sources, &app_file, call_text);
            let call_id = UnitExpressionId::new(app_unit, call_expr);
            let descriptor = typed
                .call(call_id)
                .unwrap_or_else(|| panic!("expected call descriptor for {call_text}"));
            let receiver = descriptor
                .receiver()
                .unwrap_or_else(|| panic!("expected receiver for {call_text}"));
            assert_eq!(receiver.mode(), ParameterMode::Borrow, "{call_text}");
            assert_eq!(receiver.ty(), counter_type, "{call_text}");
            assert_ne!(receiver.ty(), caller_type, "{call_text}");
            let UnitCallReceiverOrigin::Expression(receiver_id) = receiver.origin() else {
                panic!("expected explicit receiver expression for {call_text}");
            };
            assert_eq!(
                typed.expression_type(receiver_id),
                Some(counter_type),
                "{call_text}"
            );
            if matches!(
                call_text,
                "Counter.ping(7)"
                    | "Counter.ping(1)"
                    | "AliasCounter.ping(2)"
                    | "Counter.open(5)"
                    | "Counter.open(\"ok\")"
            ) {
                let receiver_span = app_file
                    .ast()
                    .expressions()
                    .get(receiver_id.expression())
                    .expect("receiver AST node")
                    .span();
                let value_ref = names
                    .names()
                    .references()
                    .iter()
                    .find(|reference| {
                        reference.source_unit() == app_unit
                            && reference.span() == receiver_span
                            && reference.namespace()
                                == Some(lang_frontend::name_resolution::Namespace::Value)
                    })
                    .unwrap_or_else(|| {
                        panic!("expected ObjectValue Namespace::Value reference for {call_text}")
                    });
                let UnitReferenceTarget::Declaration(value_decl) = value_ref.target() else {
                    panic!("expected Declaration target for {call_text}: {value_ref:?}");
                };
                assert_eq!(
                    names.names().index().declarations()[value_decl.index()].kind(),
                    lang_frontend::name_resolution::SymbolKind::ObjectValue,
                    "{call_text}"
                );
            }
        }

        for companion_text in ["Host.make()", "lib.Host.make()"] {
            let call_expr = expression_with_text(&sources, &app_file, companion_text);
            let descriptor = typed
                .call(UnitExpressionId::new(app_unit, call_expr))
                .unwrap_or_else(|| {
                    panic!("expected companion call descriptor for {companion_text}")
                });
            assert!(descriptor.receiver().is_none(), "{companion_text}");
        }

        let validated = typed
            .validate()
            .expect("clean cross-package singleton calls validate");
        lang_frontend::type_checking::complete_compilation_unit_types(
            &sources,
            &inputs,
            &names,
            &type_environment,
            validated.types(),
        )
        .expect("final admission accepts bare imported singleton member calls");
    }
}

#[test]
fn bare_singleton_calls_resolve_inherited_interface_defaults_and_reject_private_or_missing() {
    let mut sources = SourceMap::new();
    let (lib_source, lib_file) = parsed(
        &mut sources,
        "lib.ko",
        "package lib\n\
         public interface Root<T> {\n\
             fun echo(value: T): T = value\n\
         }\n\
         public interface Base: Root<Int> {\n\
             fun greet(): Int = 42\n\
         }\n\
         public object Counter: Base {\n\
             fun localUse(): Int = Counter.greet() + Counter.echo(7)\n\
             private fun hidden(): Int = 9\n\
         }",
    );
    let (app_source, app_file) = parsed(
        &mut sources,
        "app.ko",
        "package app\n\
         import lib.Counter\n\
         fun crossUse(): Int = Counter.greet() + Counter.echo(5)\n\
         fun qualifiedUse(): Int = lib.Counter.greet()",
    );
    let (name_environment, type_environment) = standard_environments();
    let forward = [
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib_file),
        SourceUnitInput::new("root", "app/app.ko", app_source, &app_file),
    ];
    let reverse = [forward[1], forward[0]];

    for inputs in [forward, reverse] {
        let names = validated_names(&sources, &inputs, &name_environment);
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
            .expect("inherited interface defaults on named singletons type check");
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());

        let lib_unit = source_unit(&names, lib_source);
        let app_unit = source_unit(&names, app_source);
        let counter_type = typed
            .signatures()
            .declaration(declaration(&names, "Counter"))
            .expect("Counter signature")
            .ty();

        for (unit, file, call_text) in [
            (lib_unit, &lib_file, "Counter.greet()"),
            (lib_unit, &lib_file, "Counter.echo(7)"),
            (app_unit, &app_file, "Counter.greet()"),
            (app_unit, &app_file, "Counter.echo(5)"),
            (app_unit, &app_file, "lib.Counter.greet()"),
        ] {
            let call_expr = expression_with_text(&sources, file, call_text);
            let descriptor = typed
                .call(UnitExpressionId::new(unit, call_expr))
                .unwrap_or_else(|| panic!("expected call descriptor for {call_text}"));
            let receiver = descriptor
                .receiver()
                .unwrap_or_else(|| panic!("expected receiver for {call_text}"));
            assert_eq!(receiver.mode(), ParameterMode::Borrow, "{call_text}");
            assert_eq!(receiver.ty(), counter_type, "{call_text}");
        }

        let validated = typed.validate().expect("clean inherited singleton calls");
        lang_frontend::type_checking::complete_compilation_unit_types(
            &sources,
            &inputs,
            &names,
            &type_environment,
            validated.types(),
        )
        .expect("final admission accepts inherited singleton interface calls");
    }

    // Negative controls: private and missing members on a singleton with supertypes stay rejected.
    let (bad_private_source, bad_private_file) = parsed(
        &mut sources,
        "bad_private.ko",
        "package bad\nimport lib.Counter\nfun fail(): Int = Counter.hidden()",
    );
    let private_inputs = [
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib_file),
        SourceUnitInput::new(
            "root",
            "bad/bad_private.ko",
            bad_private_source,
            &bad_private_file,
        ),
    ];
    let private_names = validated_names(&sources, &private_inputs, &name_environment);
    let private_typed =
        check_compilation_unit_types(&sources, &private_inputs, &private_names, &type_environment)
            .expect("private singleton member remains recoverable");
    assert_eq!(
        private_typed
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0080"]
    );

    let (bad_missing_source, bad_missing_file) = parsed(
        &mut sources,
        "bad_missing.ko",
        "package bad\nimport lib.Counter\nfun fail(): Int = Counter.missing()",
    );
    let missing_inputs = [
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib_file),
        SourceUnitInput::new(
            "root",
            "bad/bad_missing.ko",
            bad_missing_source,
            &bad_missing_file,
        ),
    ];
    let missing_names = validated_names(&sources, &missing_inputs, &name_environment);
    let missing_typed =
        check_compilation_unit_types(&sources, &missing_inputs, &missing_names, &type_environment)
            .expect("missing singleton member remains recoverable");
    let err = lang_frontend::type_checking::complete_compilation_unit_types(
        &sources,
        &missing_inputs,
        &missing_names,
        &type_environment,
        &missing_typed,
    )
    .expect_err("missing member on singleton with supertypes must fail final admission");
    let lang_frontend::type_checking::FinalTypeAdmissionError::Diagnostics(diagnostics) = err
    else {
        panic!("expected user diagnostics for missing singleton member, got {err:?}");
    };
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code().to_string() == "L0165"),
        "{diagnostics:?}"
    );
}

//! 可信 receiver 类型选择；合法来源证明允许 Phase 3 owned 交付。
use lang_frontend::{
    lexer::lex,
    parser::{Item, parse_file},
    source::{SourceId, SourceMap},
    type_checking::{IntrinsicTypeConstructor, UnitTypeRefId, standard_environments},
};

#[test]
fn extension_receiver_type_uses_the_callable_type_parameter_scope() {
    let mut sources = SourceMap::new();
    let source = sources
        .add_source(
            "receiver.ko",
            "borrow fun <T> List<T>.prefix(count: Int): View<T> from this",
        )
        .unwrap();
    let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    let receiver = parsed
        .ast()
        .items()
        .iter()
        .find_map(|(_, node)| match node.payload() {
            Item::Function {
                extension_receiver: Some(receiver),
                ..
            } => Some(*receiver),
            _ => None,
        })
        .unwrap();
    let (names_env, types_env) = standard_environments();
    let inputs = [SourceUnitInput::memory_document(source, &parsed)];
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env).unwrap();
    assert!(names.diagnostics().is_empty(), "{:?}", names.diagnostics());
    let names = names.validate().unwrap();
    let source_unit = names.names().index().source_units()[0].id();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types_env).unwrap();
    assert!(
        typed
            .diagnostics()
            .iter()
            .any(|d| d.code().to_string() == "L0176")
    );
    let ty = typed
        .type_ref_type(UnitTypeRefId::new(source_unit, receiver.type_ref))
        .unwrap();
    assert!(
        matches!(typed.types().get(ty), Some(UnitTypeKind::Intrinsic {
        constructor: IntrinsicTypeConstructor::List,
        arguments,
    }) if arguments.len() == 1 && matches!(typed.types().get(arguments[0]), Some(UnitTypeKind::TypeParameter(_))))
    );
}

#[test]
fn receiver_inference_preserves_pending_explicit_type_arguments() {
    use lang_frontend::type_checking::{
        DeferredReason, FinalTypeAdmissionError, UnitExpressionId, complete_compilation_unit_types,
    };

    for (argument, count, partial_receiver, diagnostic) in [
        ("Unbound", "1", false, None),
        ("Unbound", "true", false, Some("L0084")),
        ("Long", "1", false, Some("L0140")),
        ("Int", "1", false, None),
        ("Phantom<Int>", "1", true, None),
        ("Int", "1", true, Some("L0140")),
    ] {
        let call = format!("xs.prefix<{argument}>({count})");
        let entry = if partial_receiver {
            format!(
                "fun entry(): Unit {{ val xs: List<Phantom<Unbound>>? = null; if (xs != null) {{ borrow val result = {call} }} }}"
            )
        } else {
            format!("fun entry(xs: List<Int>): Unit {{ borrow val result = {call} }}")
        };
        let mut sources = SourceMap::new();
        let source = sources
            .add_source(
                "koven/algorithms/ranges.ko",
                format!(
                    "package koven.algorithms\n\
                 class Phantom<T>(val marker: Int)\n\
                 borrow fun <T> List<T>.prefix(count: Int): View<T> from this\n\
                 {entry}"
                ),
            )
            .unwrap();
        let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
        assert!(
            parsed.diagnostics().is_empty(),
            "{:?}",
            parsed.diagnostics()
        );
        let (mut environment, mut types) = standard_environments();
        environment.declare_type("Unbound").unwrap();
        types
            .authorize_range_extension_source(&sources, source)
            .unwrap();

        for input in [
            SourceUnitInput::memory_document(source, &parsed),
            SourceUnitInput::new("koven-std", "koven/algorithms/ranges.ko", source, &parsed),
        ] {
            let inputs = [input];
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
                .unwrap()
                .validate()
                .unwrap();
            let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
            let (expression, _) = parsed
                .ast()
                .expressions()
                .iter()
                .find(|(_, node)| sources.slice(node.span()) == Ok(call.as_str()))
                .unwrap();
            let id =
                UnitExpressionId::new(names.names().index().source_units()[0].id(), expression);
            assert_eq!(
                typed
                    .diagnostics()
                    .iter()
                    .map(|d| d.code().to_string())
                    .collect::<Vec<_>>(),
                diagnostic.into_iter().collect::<Vec<_>>(),
                "{call}",
            );
            if argument == "Int" && !partial_receiver {
                assert!(typed.call(id).is_some(), "{call}");
            } else {
                assert!(typed.call(id).is_none(), "{call}");
                if diagnostic.is_none() {
                    assert_eq!(
                        typed
                            .expression_type(id)
                            .and_then(|ty| typed.types().get(ty)),
                        Some(&UnitTypeKind::Deferred(DeferredReason::Call)),
                        "{call}"
                    );
                }
                let result =
                    complete_compilation_unit_types(&sources, &inputs, &names, &types, &typed);
                let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) = result else {
                    panic!("{call}: {result:?}");
                };
                assert!(
                    diagnostics
                        .iter()
                        .any(|d| { d.code().to_string() == diagnostic.unwrap_or("L0165") }),
                    "{call}: {diagnostics:?}"
                );
            }
        }
    }
}

use lang_frontend::{
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    type_checking::{
        BorrowReturnOrigin, CompilationUnitTypes, ParameterMode, RangeSourceKind, UnitCallTarget,
        UnitCallableTarget, UnitTypeKind, check_compilation_unit_types,
    },
};

fn checked(
    text: &str,
    producer: bool,
    extension: bool,
) -> (SourceMap, SourceId, CompilationUnitTypes) {
    let mut sources = SourceMap::new();
    let logical = if text.starts_with("package koven\n") {
        "koven/Main.ko"
    } else {
        "koven/algorithms/ranges.ko"
    };
    let text = if text.starts_with("package ") {
        text.to_owned()
    } else {
        format!("package koven.algorithms\n{text}")
    };
    let source = sources
        .add_source("koven-std/koven/algorithms/ranges.ko", text)
        .unwrap();
    let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    let (environment, mut types) = standard_environments();
    if producer {
        types.authorize_range_source(&sources, source).unwrap();
    }
    if extension {
        types
            .authorize_range_extension_source(&sources, source)
            .unwrap();
    }
    let inputs = [SourceUnitInput::new("koven-std", logical, source, &parsed)];
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment).unwrap();
    assert!(names.diagnostics().is_empty(), "{:?}", names.diagnostics());
    let names = names.validate().unwrap();
    let unit = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
    (sources, source, unit)
}

fn extension_count(unit: &CompilationUnitTypes) -> usize {
    unit.signatures()
        .declarations()
        .iter()
        .filter_map(|d| d.callable())
        .filter(|c| c.range_extension().is_some())
        .count()
}

#[test]
fn receiver_authority_is_independent_owned_and_deduplicated() {
    let mut sources = SourceMap::new();
    let trusted = sources.add_source("trusted.ko", "").unwrap();
    let forged = sources
        .add_source("koven-std/koven/algorithms/ranges.ko", "")
        .unwrap();
    let mut foreign = SourceMap::new();
    let other_owner = foreign.add_source("trusted.ko", "").unwrap();
    let (_, mut environment) = standard_environments();
    assert!(
        environment
            .authorize_range_extension_source(&sources, other_owner)
            .is_err()
    );
    environment
        .authorize_range_extension_source(&sources, trusted)
        .unwrap();
    environment
        .authorize_range_extension_source(&sources, trusted)
        .unwrap();
    assert!(environment.is_authorized_range_extension_source(trusted));
    assert!(!environment.is_authorized_range_source(trusted));
    assert!(!environment.is_authorized_range_extension_source(forged));
    assert!(!environment.is_authorized_range_extension_source(other_owner));
    environment
        .authorize_range_source(&sources, forged)
        .unwrap();
    assert!(!environment.is_authorized_range_extension_source(forged));
}

#[test]
fn trusted_binding_keeps_canonical_callable_receiver_and_contract_spans() {
    let (sources, source, unit) = checked(
        "borrow fun <T> List<T>.renamed(count: Int): View<T> from this",
        false,
        true,
    );
    assert_eq!(extension_count(&unit), 1);
    let callable = unit
        .signatures()
        .declarations()
        .iter()
        .find_map(|d| d.callable())
        .unwrap();
    let binding = callable.range_extension().unwrap();
    assert_eq!(binding.callable(), callable.target());
    assert!(matches!(
        binding.callable(),
        UnitCallableTarget::Declaration(_)
    ));
    assert_eq!(binding.source(), source);
    assert_eq!(binding.receiver_type(), callable.receiver().unwrap().ty());
    assert_eq!(binding.source_kind(), RangeSourceKind::List);
    assert_eq!(binding.receiver_mode(), ParameterMode::Borrow);
    assert_eq!(binding.origin(), BorrowReturnOrigin::Receiver);
    assert_eq!(sources.slice(binding.receiver_span()).unwrap(), "List<T>");
    assert_eq!(sources.slice(binding.from_span()).unwrap(), "from");
    assert_eq!(sources.slice(binding.source_span()).unwrap(), "this");
    assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
    assert!(unit.validate().is_ok());
}

#[test]
fn list_and_view_select_distinct_canonical_bindings_and_infer_string_and_move_only() {
    for element in ["String", "MoveOnly"] {
        let text = format!(
            "class MoveOnly(val value: Int) {{}}\nborrow fun <T> List<T>.prefix(count: Int): View<T> from this\nborrow fun <U> View<U>.prefix(count: Int): View<U> from this\nfun useList(xs: List<{element}>): Unit {{ borrow val part = xs.prefix(1) }}\nfun useView(xs: View<{element}>): Unit {{ borrow val part = xs.prefix(1) }}"
        );
        let (_, _, unit) = checked(&text, false, true);
        assert_eq!(extension_count(&unit), 2);
        assert!(
            unit.diagnostics().is_empty(),
            "{element}: {:?}",
            unit.diagnostics()
        );
        let calls: Vec<_> = unit
            .calls()
            .iter()
            .filter(|c| c.receiver().is_some())
            .collect();
        assert_eq!(calls.len(), 2, "{element}: {:?}", unit.diagnostics());
        assert_ne!(calls[0].target(), calls[1].target());
        for call in calls {
            assert!(matches!(call.target(), UnitCallTarget::Declaration(_)));
            let args = call.instance().type_arguments();
            assert_eq!(args.len(), 1);
            assert!(
                matches!(unit.types().get(call.return_type()), Some(UnitTypeKind::Intrinsic { constructor: IntrinsicTypeConstructor::View, arguments }) if arguments == args)
            );
            assert!(call.range_construction().is_none());
        }
        assert!(unit.validate().is_ok());
    }
}

#[test]
fn producer_authority_and_std_spelling_do_not_upgrade_to_receiver_authority() {
    for producer in [false, true] {
        let text = "package koven\nborrow fun <T> List<T>.prefix(count: Int): View<T> from this\nfun use(xs: List<String>): Unit { borrow val part = xs.prefix(1) }";
        let (_, _, unit) = checked(text, producer, false);
        assert_eq!(extension_count(&unit), 0);
        assert!(unit.calls().iter().all(|c| c.receiver().is_none()));
    }
}

#[test]
fn ordinary_invalid_receiver_declarations_never_publish_bindings() {
    for text in [
        "own fun <T> List<T>.prefix(count: Int): View<T> from this",
        "borrow fun <T> Array<T>.prefix(count: Int): View<T> from this",
        "borrow fun <T> List<T>.prefix(source: List<T>): View<T> from source",
        "borrow fun List<String>.prefix(count: Int): View<Int> from this",
        "class List<T>() {}\nborrow fun <T> List<T>.prefix(count: Int): View<T> from this",
        "class View<T>() {}\nborrow fun <T> List<T>.prefix(count: Int): View<T> from this",
    ] {
        let (_, _, unit) = checked(text, true, true);
        assert_eq!(extension_count(&unit), 0, "{text}");
        assert!(
            unit.diagnostics()
                .iter()
                .any(|d| d.code().to_string() == "L0164")
        );
    }
}

#[test]
fn explicit_type_arguments_must_agree_with_the_actual_receiver_element() {
    let (_, _, unit) = checked(
        "borrow fun <T> List<T>.prefix(count: Int): View<T> from this\nfun use(xs: List<String>): Unit { borrow val part = xs.prefix<Int>(1) }",
        false,
        true,
    );
    assert!(
        unit.calls().iter().all(|c| c.receiver().is_none()),
        "{:?}",
        unit.diagnostics()
    );
    assert!(
        unit.diagnostics()
            .iter()
            .any(|d| d.code().to_string() != "L0164")
    );
}

fn checked_unit_sources(
    standard_text: &str,
    application_text: &str,
    authorize_standard: bool,
) -> CompilationUnitTypes {
    let mut sources = SourceMap::new();
    let standard = sources.add_source("loaded.ko", standard_text).unwrap();
    let application = sources.add_source("app.ko", application_text).unwrap();
    let parsed = [standard, application]
        .map(|id| parse_file(&sources, &lex(&sources, id).unwrap()).unwrap());
    assert!(parsed.iter().all(|p| p.diagnostics().is_empty()));
    let (environment, mut types) = standard_environments();
    if authorize_standard {
        types
            .authorize_range_extension_source(&sources, standard)
            .unwrap();
    }
    let package = standard_text
        .lines()
        .next()
        .unwrap()
        .strip_prefix("package ")
        .unwrap()
        .replace('.', "/");
    let standard_path = format!("{package}/Loaded.ko");
    let inputs = [
        SourceUnitInput::new("std", &standard_path, standard, &parsed[0]),
        SourceUnitInput::new("app", "app/Main.ko", application, &parsed[1]),
    ];
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .unwrap()
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
    if let Ok(validated) = typed.clone().validate() {
        let owned = lang_frontend::ownership_checking::check_compilation_unit_ownership(
            &sources, &inputs, &names, &types, &validated,
        )
        .unwrap();
        // These signature-only fixtures have no producer body or caller source proof.
        assert!(owned.borrow_results().bindings().is_empty());
        assert!(owned.borrow_results().range_return_origins().is_empty());
        assert!(
            owned.validate().is_err(),
            "signature selection cannot deliver owned capability"
        );
    }
    typed
}

#[test]
fn unit_import_alias_wildcard_and_same_package_reuse_existing_visibility() {
    for (package, imports, spelling) in [
        ("trusted", "import trusted.prefix", "prefix"),
        ("trusted", "import trusted.prefix as first", "first"),
        ("trusted", "import trusted.*", "prefix"),
        ("app", "", "prefix"),
    ] {
        let standard = format!(
            "package {package}\nborrow fun <T> List<T>.prefix(count: Int): View<T> from this"
        );
        let application = format!(
            "package app\n{imports}\nfun use(xs: List<String>): Unit {{ borrow val part = xs.{spelling}(1) }}"
        );
        let unit = checked_unit_sources(&standard, &application, true);
        assert!(
            unit.diagnostics().is_empty(),
            "{imports}: {:?}",
            unit.diagnostics()
        );
        let call = unit
            .calls()
            .iter()
            .find(|c| c.receiver().is_some())
            .unwrap();
        let UnitCallTarget::Declaration(id) = call.target() else {
            panic!("canonical declaration")
        };
        let callable = unit
            .signatures()
            .declaration(id)
            .unwrap()
            .callable()
            .unwrap();
        assert_eq!(callable.name(), "prefix");
        assert_eq!(
            callable.range_extension().unwrap().callable(),
            UnitCallableTarget::Declaration(id)
        );
        assert_eq!(call.instance().type_arguments().len(), 1);
        assert!(unit.validate().is_ok());
    }
}

#[test]
fn invisible_extensions_stay_hidden_and_locals_do_not_shadow_visible_ones() {
    let standard = "package trusted\nborrow fun <T> List<T>.prefix(count: Int): View<T> from this";
    let hidden = checked_unit_sources(
        standard,
        "package app\nfun use(xs: List<String>): Unit { borrow val part = xs.prefix(1) }",
        true,
    );
    assert!(hidden.calls().iter().all(|c| c.receiver().is_none()));
    // Unselected ordinary member lookup remains Deferred in the type product.
    // The helper also verifies that ownership cannot publish backend capability.
    assert!(hidden.validate().is_ok());

    // Guide v0.100：同名 local 不遮蔽已 import 或同文件可见的扩展。
    let imported = checked_unit_sources(
        standard,
        "package app\nimport trusted.prefix\nfun use(xs: List<String>): Unit { val prefix = 0; borrow val part = xs.prefix(1) }",
        true,
    );
    let (_, _, same_file) = checked(
        "borrow fun <T> List<T>.prefix(count: Int): View<T> from this\nfun use(xs: List<String>): Unit { val prefix = 0; borrow val part = xs.prefix(1) }",
        false,
        true,
    );
    for unit in [imported, same_file] {
        assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
        assert!(unit.calls().iter().any(|c| c.receiver().is_some()));
    }
}

#[test]
fn trusted_authority_does_not_spread_to_a_foreign_declaration_in_the_same_unit() {
    let standard = "package trusted\nborrow fun <T> List<T>.prefix(count: Int): View<T> from this";
    let application = "package app\nborrow fun <T> List<T>.prefix(count: Int): View<T> from this\nfun use(xs: List<String>): Unit { borrow val part = xs.prefix(1) }";
    let unit = checked_unit_sources(standard, application, true);
    assert_eq!(
        unit.signatures()
            .declarations()
            .iter()
            .filter_map(|d| d.callable())
            .filter(|c| c.range_extension().is_some())
            .count(),
        1
    );
    assert!(unit.calls().iter().all(|c| c.receiver().is_none()));
}

#[test]
fn a_receiver_extension_cannot_be_called_as_an_unbound_top_level_function() {
    let (_, _, unit) = checked(
        "borrow fun <T> List<T>.prefix(count: Int): View<T> from this\nfun use(): Unit { borrow val part = prefix<String>(1) }",
        false,
        true,
    );
    assert!(
        unit.calls().iter().all(|c| !matches!(
            c.result_source(),
            lang_frontend::type_checking::CallableResultSource::Carrier(_)
        )),
        "{:?}",
        unit.diagnostics()
    );
}

#[test]
fn duplicate_receiver_shapes_still_reject_alpha_equivalent_declarations() {
    let (_, _, unit) = checked(
        "borrow fun <T> List<T>.prefix(count: Int): View<T> from this\nborrow fun <U> List<U>.prefix(other: Int): View<U> from this",
        false,
        true,
    );
    assert!(
        unit.diagnostics()
            .iter()
            .any(|d| d.code().to_string() == "L0097"),
        "{:?}",
        unit.diagnostics()
    );
}

#[test]
fn trusted_unit_receiver_publishes_qualified_ownership_facts() {
    use lang_frontend::{
        analysis::{UnitSourceDescriptor, analyze_unit_names},
        ownership_checking::{UnitLoanTarget, check_compilation_unit_ownership},
        type_checking::complete_compilation_unit_types,
    };
    let mut sources = SourceMap::new();
    let source = sources
        .add_source(
            "loaded.ko",
            "borrow fun <T> List<T>.prefix(count: Int): View<T> from this = rangeView(this, 0, 0)",
        )
        .unwrap();
    let (environment, mut types) = standard_environments();
    types.authorize_range_source(&sources, source).unwrap();
    types
        .authorize_range_extension_source(&sources, source)
        .unwrap();
    let snapshot = analyze_unit_names(
        sources,
        vec![UnitSourceDescriptor::memory_document(source)],
        environment,
    )
    .unwrap();
    let inputs = snapshot.inputs();
    let names = snapshot.validated_names().expect("trusted receiver names");
    let raw = check_compilation_unit_types(snapshot.sources(), &inputs, names, &types).unwrap();
    assert!(raw.diagnostics().is_empty(), "{:?}", raw.diagnostics());
    let complete =
        complete_compilation_unit_types(snapshot.sources(), &inputs, names, &types, &raw)
            .expect("trusted receiver final qualification");
    assert!(complete.is_same_analysis(&raw));
    let typed = raw.validate().expect("trusted receiver basic capability");
    let owned =
        check_compilation_unit_ownership(snapshot.sources(), &inputs, names, &types, &typed)
            .unwrap();
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
    let [returned] = owned.borrow_results().range_return_origins() else {
        panic!("exactly one actual receiver return")
    };
    let UnitLoanTarget::Place(root) = returned.origin() else {
        panic!("the return must retain the actual receiver place")
    };
    let root = root.root();
    let receiver = &names.names().source_units()[root.source_unit().index()]
        .resolution()
        .symbols()[root.symbol().index()];
    assert!(receiver.is_synthetic());
    assert_eq!(receiver.name(), "this");
    assert_eq!(receiver.span().source_id(), source);
    assert_eq!(returned.declaration_span().source_id(), source);
    assert!(owned.is_compatible_with(&typed));
    owned.validate().expect("trusted receiver owned capability");
}

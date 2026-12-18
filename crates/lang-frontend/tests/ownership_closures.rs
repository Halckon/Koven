//! SPEC-0032 closure capture identity and Transferability fact tests.

use std::{fs, path::Path};

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{NameEnvironment, NameResolution, SymbolId, UnitReferenceTarget},
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, Transferability,
        UnitClosureCaptureSource, UnitDropPoint, UnitDropTarget, UnitLoanTarget,
    },
    parser::{Expression, ParsedFile},
    source::SourceMap,
    type_checking::{
        BuiltinType, Capability, EnvironmentFunction, EnvironmentFunctionEffect,
        EnvironmentParameter, EnvironmentType, IntrinsicTypeConstructor, ParameterMode,
        TypeEnvironment, UnitExpressionId, UnitTypeKind,
    },
};

#[path = "support/parser_test_assertions.rs"]
mod parser_test_assertions;

use parser_test_assertions::parse_file_twice;

#[path = "ownership_closures/callable_provenance.rs"]
mod callable_provenance;

#[path = "ownership_closures/exclusive_lifetime.rs"]
mod exclusive_lifetime;

#[path = "ownership_closures/capability_unit.rs"]
mod capability_unit;

#[path = "ownership_closures/shared_lifetime_unit.rs"]
mod shared_lifetime_unit;

#[path = "ownership_closures/parameter_modes_unit.rs"]
mod parameter_modes_unit;

#[path = "ownership_closures/capture_identity_unit.rs"]
mod capture_identity_unit;

#[path = "ownership_closures/capture_replacement.rs"]
mod capture_replacement;

#[path = "support/borrow_rejection_unit.rs"]
mod borrow_rejection_unit;

#[path = "support/nullable_ownership_unit.rs"]
mod unit;

fn analyzed_unit(
    text: &str,
    rooted: bool,
) -> lang_frontend::ownership_checking::CompilationUnitOwnership {
    borrow_rejection_unit::checked(text, "closures.ko", rooted, environments()).1
}

fn unit_codes(owned: &lang_frontend::ownership_checking::CompilationUnitOwnership) -> Vec<String> {
    owned
        .diagnostics()
        .iter()
        .map(|d| d.code().to_string())
        .collect()
}

const BUILTINS: [BuiltinType; 16] = [
    BuiltinType::Byte,
    BuiltinType::Short,
    BuiltinType::Int,
    BuiltinType::Long,
    BuiltinType::UByte,
    BuiltinType::UShort,
    BuiltinType::UInt,
    BuiltinType::ULong,
    BuiltinType::Float,
    BuiltinType::Double,
    BuiltinType::Boolean,
    BuiltinType::Char,
    BuiltinType::String,
    BuiltinType::Unit,
    BuiltinType::Nothing,
    BuiltinType::Any,
];

fn environments() -> (NameEnvironment, TypeEnvironment) {
    let mut names = NameEnvironment::new();
    let builtins = BUILTINS.map(|builtin| {
        (
            names.declare_type(builtin.name()).expect("builtin"),
            builtin,
        )
    });
    let capabilities = [
        (
            names.declare_type("Copyable").expect("Copyable"),
            Capability::Copyable,
        ),
        (
            names.declare_type("Transferable").expect("Transferable"),
            Capability::Transferable,
        ),
    ];
    let containers = [
        (
            names.declare_type("Box").expect("Box"),
            IntrinsicTypeConstructor::Box,
        ),
        (
            names.declare_type("Rc").expect("Rc"),
            IntrinsicTypeConstructor::Rc,
        ),
        (
            names.declare_type("Array").expect("Array"),
            IntrinsicTypeConstructor::Array,
        ),
        (
            names.declare_type("List").expect("List"),
            IntrinsicTypeConstructor::List,
        ),
        (
            names.declare_type("MutableList").expect("MutableList"),
            IntrinsicTypeConstructor::MutableList,
        ),
    ];
    let mut types = TypeEnvironment::new(&names);
    for (symbol, builtin) in builtins {
        types
            .bind_builtin(symbol, builtin)
            .expect("builtin binding");
    }
    for (symbol, capability) in capabilities {
        types
            .bind_capability(symbol, capability)
            .expect("capability binding");
    }
    for (symbol, constructor) in containers {
        types
            .bind_intrinsic(symbol, constructor)
            .expect("intrinsic binding");
    }
    (names, types)
}

fn cross_thread_environments() -> (NameEnvironment, TypeEnvironment) {
    let mut names = NameEnvironment::new();
    let builtins = BUILTINS.map(|builtin| {
        (
            names.declare_type(builtin.name()).expect("builtin"),
            builtin,
        )
    });
    let dispatch = names.declare_function("dispatch").expect("dispatch");
    let mut types = TypeEnvironment::new(&names);
    for (symbol, builtin) in builtins {
        types
            .bind_builtin(symbol, builtin)
            .expect("builtin binding");
    }
    types
        .bind_function(
            dispatch,
            EnvironmentFunction {
                parameters: vec![EnvironmentParameter {
                    mode: ParameterMode::Value,
                    ty: EnvironmentType::Function {
                        move_only: true,
                        parameters: Vec::new(),
                        return_type: Box::new(EnvironmentType::Builtin(BuiltinType::Unit)),
                    },
                }],
                return_type: EnvironmentType::Builtin(BuiltinType::Unit),
                effects: vec![EnvironmentFunctionEffect::CrossThreadTransfer { parameter: 0 }],
            },
        )
        .expect("dispatch binding");
    (names, types)
}

fn symbol(names: &NameResolution, name: &str) -> SymbolId {
    names
        .symbols()
        .iter()
        .find(|symbol| symbol.name() == name)
        .unwrap_or_else(|| panic!("missing symbol {name}"))
        .id()
}

fn lambdas(parsed: &ParsedFile) -> Vec<ExpressionId> {
    let mut lambdas = parsed
        .ast()
        .expressions()
        .iter()
        .filter_map(|(id, node)| {
            matches!(node.payload(), Expression::Lambda { .. }).then_some((node.span().start(), id))
        })
        .collect::<Vec<_>>();
    lambdas.sort_by_key(|(start, _)| *start);
    lambdas.into_iter().map(|(_, id)| id).collect()
}

#[test]
fn implicit_it_is_a_value_parameter_and_never_a_capture() {
    let text = "class Resource {}\n\
                fun useResource(own item: Resource): Unit {}\n\
                fun apply(callback: (own Resource) -> Unit): Unit {}\n\
                fun use(): Unit {\n\
                    apply {\n\
                        val first = useResource(it)\n\
                        val second = useResource(it)\n\
                    }\n\
                }";
    parameter_modes_unit::check(text, &[("it", ParameterMode::Value)], &["L0131"]);
}

#[test]
fn implicit_borrow_and_inout_match_explicit_parameter_ownership() {
    let text = "class Resource {}\n\
                fun inspect(item: Resource): Unit {}\n\
                fun use(): Unit {\n\
                    val implicitBorrow: (borrow Resource) -> Unit = { val read = inspect(it) }\n\
                    val explicitBorrow: (borrow Resource) -> Unit = { item -> val read = inspect(item) }\n\
                    val implicitInout: (inout Int) -> Unit = { it = 2 }\n\
                    val explicitInout: (inout Int) -> Unit = { item -> item = 2 }\n\
                }";
    parameter_modes_unit::check(
        text,
        &[
            ("it", ParameterMode::Borrow),
            ("item", ParameterMode::Borrow),
            ("it", ParameterMode::Inout),
            ("item", ParameterMode::Inout),
        ],
        &[],
    );
}

#[test]
fn unqualified_field_reference_normalizes_to_this_capture() {
    let text = "class Counter(val count: Int) {\n\
                    fun reader() { val closure: () -> Unit = { val result = count } }\n\
                }";
    let escaping =
        "class Counter(val count: Int) { fun reader(): () -> Unit = { val result = count } }";
    for (_, owned, lambdas) in capture_identity_unit::checked(text) {
        assert_eq!(lambdas.len(), 1);
        let captures = owned.captures_of(lambdas[0]).copied().collect::<Vec<_>>();
        assert_eq!(captures.len(), 1);
        assert_eq!(
            captures[0].source(),
            lang_frontend::ownership_checking::UnitClosureCaptureSource::This
        );
        assert_eq!(captures[0].mode(), ClosureCaptureMode::Shared);
    }
    for rooted in [false, true] {
        assert_eq!(unit_codes(&analyzed_unit(escaping, rooted)), ["L0137"]);
    }
}

#[test]
fn shared_this_capture_loans_receiver_fields_until_last_closure_use() {
    let text = "fun run(action: () -> Unit): Unit {}\n\
                class Counter(var count: Int) {\n\
                    fun conflict(): Unit {\n\
                        val closure: () -> Unit = { val result = count }\n\
                        count = 2\n\
                        val invoked = run(closure)\n\
                    }\n\
                }";
    // The original default-Borrow receiver cannot mutate at all. Inout
    // permits mutation, so a failure there isolates the live capture loan.
    let inout = text.replace("fun conflict()", "inout fun conflict()");
    let after = inout.replace(
        "count = 2\nval invoked = run(closure)",
        "val invoked = run(closure)\ncount = 2",
    );
    assert_ne!(
        inout, after,
        "positive control must move the write after use"
    );
    for rooted in [false, true] {
        for (text, code) in [(text, "L0134"), (inout.as_str(), "L0135")] {
            let (sources, _, owned) = unit::checked(text, "closures.ko", rooted, environments());
            assert_eq!(unit_codes(&owned), [code], "{:?}", owned.diagnostics());
            let conflict = owned.diagnostics()[0].primary_span();
            let assignment = text.find("count = 2").unwrap();
            assert_eq!(conflict.start(), assignment);
            assert_eq!(sources.slice(conflict), Ok("count"));
        }
        let (_, _, owned) = unit::checked(&after, "closures.ko", rooted, environments());
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.validate().is_ok());
    }
}

#[test]
fn transferability_is_structural_and_independent_from_copyability() {
    let text = "value class Point(val x: Int)\n\
                class Packet(val point: Point)\n\
                class CallbackBox(val callback: () -> Unit)\n\
                enum class Choice { Value(packet: Packet), Empty }\n\
                fun <T : Transferable, U> abilities(\n\
                    packet: Packet, callback: CallbackBox, text: String, maybe: Packet?,\n\
                    packets: List<Packet>, callbacks: List<CallbackBox>, shared: Rc<Packet>, action: () -> Unit,\n\
                    choice: Choice, proven: T, unknown: U, top: Any\n\
                ): Unit {}";
    capability_unit::structural(text);
}

#[test]
fn move_capture_consumes_owner_and_rejects_borrowed_or_this_sources() {
    for rooted in [false, true] {
        let moved = "class Resource {}\n\
                 fun inspect(item: Resource): Unit {}\n\
                 fun consume(own item: Resource): Unit {\n\
                     val closure: move () -> Unit = move { val read = inspect(item) }\n\
                     val after = inspect(item)\n\
                 }";
        assert_eq!(unit_codes(&analyzed_unit(moved, rooted)), ["L0131"]);

        let borrowed = "class Resource {}\n\
                    fun inspect(item: Resource): Unit {}\n\
                    fun invalid(item: Resource): Unit {\n\
                        val closure: move () -> Unit = move { val read = inspect(item) }\n\
                    }";
        let borrowed = analyzed_unit(borrowed, rooted);
        assert_eq!(unit_codes(&borrowed), ["L0138"]);
        assert!(borrowed.captures().is_empty());

        let receiver = "class Counter(val count: Int) {\n\
                        fun invalid(): move () -> Unit = move { val read = count }\n\
                    }";
        assert_eq!(unit_codes(&analyzed_unit(receiver, rooted)), ["L0138"]);
    }
}

#[test]
fn captures_cannot_supply_exclusive_inout_receivers_or_arguments() {
    for rooted in [false, true] {
        let owned = analyzed_unit(
            "class Cell(var n: Int) { inout fun set(): Unit { n = 1 } }\nfun run(): Unit { val cell = Cell(0)\nval f: () -> Unit = { cell.set() } }",
            rooted,
        );
        assert_eq!(owned.diagnostics().len(), 1, "{:?}", owned.diagnostics());
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135");

        let owned = analyzed_unit(
            "fun mutate(inout n: Int): Unit { n = 1 }\nfun run(): Unit { var n = 0\nval f: () -> Unit = { mutate(&n) } }",
            rooted,
        );
        assert_eq!(owned.diagnostics().len(), 1, "{:?}", owned.diagnostics());
        assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135");

        let text = "class Cell(var n: Int) { inout fun set(): Unit { n = 1 } }
                    fun run(): Unit {
                        val cell = Cell(0)
                        val f: move () -> Unit = move {
                            val snapshot = cell.n
                            cell.set()
                        }
                    }";
        let (sources, _, owned) = unit::checked(text, "closures.ko", rooted, environments());
        assert_eq!(unit_codes(&owned), ["L0135"], "{:?}", owned.diagnostics());
        let diagnostic = &owned.diagnostics()[0];
        assert_eq!(
            diagnostic.message(),
            "captured bindings are immutable in v1 closures"
        );
        let span = diagnostic.primary_span();
        assert_eq!(span.start(), text.find("cell.set()").unwrap());
        assert_eq!(sources.slice(span), Ok("cell"));
        assert!(owned.validate().is_err());
    }
}

#[test]
fn implicit_member_call_captures_this_instead_of_creating_a_capture_free_closure() {
    for (_, owned, _) in capture_identity_unit::checked(
        "class Counter(var n: Int) { borrow fun read(): Int = n\nborrow fun keep(): Unit { val f: () -> Unit = { val x = read() } } }",
    ) {
        assert!(owned.captures().iter().any(|capture| {
            capture.source() == lang_frontend::ownership_checking::UnitClosureCaptureSource::This
                && capture.mode() == ClosureCaptureMode::Shared
        }));
    }
    for rooted in [false, true] {
        let owned = analyzed_unit(
            "class Counter(var n: Int) { borrow fun read(): Int = n\nborrow fun escape(): () -> Unit = { val x = read() } }",
            rooted,
        );
        assert_eq!(unit_codes(&owned), ["L0137"]);

        let owned = analyzed_unit(
            "class Counter(var n: Int) { borrow fun read(): Int = n\nborrow fun bad(): Unit { val f: move () -> Unit = move { val x = read() } } }",
            rooted,
        );
        assert_eq!(unit_codes(&owned), ["L0138"]);

        let owned = analyzed_unit(
            "class Resource { own fun consume(): Unit {}\nown fun bad(): Unit { val f: () -> Unit = { consume() } } }",
            rooted,
        );
        assert_eq!(unit_codes(&owned), ["L0133"]);
    }
}

#[test]
fn shared_capture_moves_are_rejected_and_copyable_exclusive_assignments_are_admitted() {
    for rooted in [false, true] {
        let moved = "class Resource {}\n\
                 fun take(own item: Resource): Unit {}\n\
                 fun invalid(own item: Resource): Unit {\n\
                     val closure: () -> Unit = { val moved = take(item) }\n\
                 }";
        assert_eq!(unit_codes(&analyzed_unit(moved, rooted)), ["L0133"]);

        let assigned = "fun invalid(): Unit {\n\
                        var number = 1\n\
                        val closure: () -> Unit = { number = 2 }\n\
                    }";
        let owned = analyzed_unit(assigned, rooted);
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert_eq!(owned.captures().len(), 1);
        assert_eq!(owned.captures()[0].borrow_kind(), Some(LoanKind::Exclusive));
        assert_eq!(
            owned.closures()[0].transferability(),
            Transferability::NotTransferable
        );
        assert!(owned.validate().is_ok());
    }
}

#[test]
fn shared_capture_loan_ends_after_the_closure_last_use() {
    let passing = "class Resource {}\n\
                   fun inspect(item: Resource): Unit {}\n\
                   fun run(action: () -> Unit): Unit {}\n\
                   fun take(own item: Resource): Unit {}\n\
                   fun released(own item: Resource): Unit {\n\
                       val closure: () -> Unit = { val read = inspect(item) }\n\
                       val invoked = run(closure)\n\
                       val moved = take(item)\n\
                   }";

    let failing = "class Resource {}\n\
                   fun inspect(item: Resource): Unit {}\n\
                   fun run(action: () -> Unit): Unit {}\n\
                   fun take(own item: Resource): Unit {}\n\
                   fun conflict(own item: Resource): Unit {\n\
                       val closure: () -> Unit = { val read = inspect(item) }\n\
                       val moved = take(item)\n\
                       val invoked = run(closure)\n\
                   }";

    let dropping = "class Resource {}\n\
                    fun inspect(item: Resource): Unit {}\n\
                    fun run(action: () -> Unit): Unit {}\n\
                    fun releaseOnly(own item: Resource): Unit {\n\
                        val closure: () -> Unit = { val read = inspect(item) }\n\
                        val invoked = run(closure)\n\
                    }";
    shared_lifetime_unit::check(passing, failing, dropping);
}

#[test]
fn borrowed_closure_may_stay_local_but_cannot_escape() {
    for rooted in [false, true] {
        let text = "class Resource {}\n\
                fun inspect(item: Resource): Unit {}\n\
                fun deliver(own callback: () -> Unit): Unit {}\n\
                fun returnIt(own item: Resource): () -> Unit {\n\
                    val closure: () -> Unit = { val read = inspect(item) }\n\
                    return closure\n\
                }\n\
                fun passIt(own item: Resource): Unit {\n\
                    val closure: () -> Unit = { val read = inspect(item) }\n\
                    val sent = deliver(closure)\n\
                }";
        assert_eq!(unit_codes(&analyzed_unit(text, rooted)), ["L0137", "L0137"]);
    }
}

#[test]
fn only_compiler_bound_cross_thread_effect_requires_transferability() {
    let external = "class Local(val callback: () -> Unit)\nfun observe(item: Local): Unit {}\n\
                    fun invalid(own local: Local): Unit {\n\
                        val sent = dispatch(move { observe(local) })\n\
                    }\n\
                    fun empty(): Unit { val sent = dispatch(move {}) }\n\
                    fun opaque(own callback: move () -> Unit): Unit {\n\
                        val sent = dispatch(callback)\n\
                    }";
    let source_same_name = "class Local(val callback: () -> Unit)\nfun observe(item: Local): Unit {}\n\
                            fun dispatch(own callback: move () -> Unit): Unit {}\n\
                            fun ordinary(own local: Local): Unit {\n\
                                val sent = dispatch(move { observe(local) })\n\
                            }";
    capability_unit::cross_thread(external, source_same_name);
}

#[test]
fn checked_in_phase3_closure_fixtures_execute_pass_and_fail_cases() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase3");
    for (directory, should_pass) in [("closure-pass", true), ("closure-fail", false)] {
        let files = fs::read_dir(root.join(directory))
            .expect("closure fixture directory")
            .map(|entry| entry.expect("closure fixture entry").path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "ko"))
            .collect::<Vec<_>>();
        assert_eq!(files.len(), 1, "zero or unexpected {directory} fixtures");
        for path in files {
            let text = fs::read_to_string(&path).expect("UTF-8 closure fixture");
            let expected = (!should_pass).then(|| {
                fs::read_to_string(path.with_extension("diag")).expect("diagnostic sidecar")
            });
            for rooted in [false, true] {
                let (sources, owned) =
                    borrow_rejection_unit::checked(&text, "closures.ko", rooted, environments());
                if let Some(expected) = &expected {
                    let actual = owned
                        .diagnostics()
                        .iter()
                        .map(|diagnostic| {
                            let span = diagnostic.primary_span();
                            assert_eq!(sources.source_name(span.source_id()), Ok("closures.ko"));
                            format!("{}\t{}\t{}", diagnostic.code(), span.start(), span.end())
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                        + "\n";
                    assert_eq!(&actual, expected, "{path:?} (rooted: {rooted})");
                } else {
                    assert!(
                        owned.diagnostics().is_empty(),
                        "{path:?} (rooted: {rooted})"
                    );
                }
            }
        }
    }
}

#[test]
fn ordinary_expected_move_literals_preserve_owned_capture_and_asap_drop() {
    let text = "fun apply(callback: (Int) -> Boolean): Unit {}\n\
                fun make(own returnedLabel: String): (Int) -> Boolean = move { returnedIndex -> returnedLabel == \"return\" && returnedIndex == 0 }\n\
                fun use(own localLabel: String, own argumentLabel: String): Unit {\n\
                    val contextual: (Int) -> Boolean = move { localIndex -> localLabel == \"local\" && localIndex == 0 }\n\
                    apply(contextual)\n\
                    apply(move { argumentIndex -> argumentLabel == \"argument\" && argumentIndex == 0 })\n\
                }";
    for rooted in [false, true] {
        let (sources, parsed, owned, names, typed) =
            unit::checked_with_evidence(text, "closures.ko", rooted, environments());
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
        assert!(owned.clone().validate().is_ok());
        let [entry] = names.names().source_units() else {
            panic!("one Unit source");
        };
        let unit = names.names().index().source_units()[0].id();
        let qualified_symbol = |name: &str| {
            let local = symbol(entry.resolution(), name);
            names
                .names()
                .references()
                .iter()
                .find_map(|reference| match reference.target() {
                    UnitReferenceTarget::Symbol(id)
                        if id.source_unit() == unit && id.symbol() == local =>
                    {
                        Some(*id)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing source-qualified reference to {name}"))
        };
        let lambdas = lambdas(&parsed)
            .into_iter()
            .map(|id| UnitExpressionId::new(unit, id))
            .collect::<Vec<_>>();
        assert_eq!(lambdas.len(), 3);
        assert_eq!(
            owned.loans().len(),
            2,
            "only synchronous callback arguments form loans; owned capture does not borrow its source"
        );
        for (lambda, name) in
            lambdas
                .iter()
                .copied()
                .zip(["returnedLabel", "localLabel", "argumentLabel"])
        {
            let source = qualified_symbol(name);
            let captures = owned.captures_of(lambda).collect::<Vec<_>>();
            assert_eq!(captures.len(), 1);
            assert_eq!(
                captures[0].source(),
                UnitClosureCaptureSource::Symbol(source)
            );
            assert_eq!(captures[0].mode(), ClosureCaptureMode::Owned);
            assert_eq!(captures[0].effect(), ClosureCaptureEffect::Move);
            assert_eq!(
                typed.types().types().get(captures[0].ty()),
                Some(&UnitTypeKind::Builtin(BuiltinType::String))
            );
            assert_eq!(
                typed.types().copyability(captures[0].ty()),
                lang_frontend::type_checking::Copyability::MoveOnly
            );
            assert!(
                !owned
                    .drops()
                    .iter()
                    .any(|drop| drop.target() == UnitDropTarget::Named(source)),
                "moving a String capture removes its source binding's drop obligation"
            );
            let capture_drops = owned
            .drops()
            .iter()
            .filter(|drop| {
                matches!(drop.target(),
            UnitDropTarget::Captured { closure, source: UnitClosureCaptureSource::Symbol(captured), .. }
                if closure == lambda && captured == source)
            })
            .collect::<Vec<_>>();
            if name == "returnedLabel" {
                assert!(
                    capture_drops.is_empty(),
                    "returned closure transfers its environment to the caller"
                );
            } else {
                assert_eq!(
                    capture_drops.len(),
                    1,
                    "each captured String drops once with its closure"
                );
                let UnitDropPoint::CallReturn(call) = capture_drops[0].point() else {
                    panic!("initializer closure must drop at its final synchronous call return");
                };
                let call_text = sources
                    .slice(
                        parsed
                            .ast()
                            .expressions()
                            .get(call.expression())
                            .expect("call")
                            .span(),
                    )
                    .expect("call text");
                let expected_call = if name == "localLabel" {
                    "apply(contextual)"
                } else {
                    "apply(move { argumentIndex -> argumentLabel == \"argument\" && argumentIndex == 0 })"
                };
                assert_eq!(
                    call_text, expected_call,
                    "capture cleanup belongs to its own final use"
                );
                let loan = owned
                    .loans()
                    .iter()
                    .find(|loan| loan.call() == call)
                    .expect("callback borrow");
                assert_eq!(loan.kind(), LoanKind::Shared);
                if name == "localLabel" {
                    assert!(
                        matches!(loan.target(), UnitLoanTarget::Place(place) if place.root() == qualified_symbol("contextual"))
                    );
                } else {
                    assert_eq!(loan.target(), &UnitLoanTarget::Temporary(lambda));
                }
                assert_eq!(
                    owned
                        .loans()
                        .iter()
                        .filter(|loan| loan.call() == call)
                        .count(),
                    1,
                    "one frontend loan descriptor belongs to this callback call"
                );
            }
        }
    }
}

#[test]
fn ordinary_expected_lambda_keeps_capture_escape_and_ownership_errors() {
    for rooted in [false, true] {
        for (text, expected) in [
            (
                "fun invalid(label: String): (Int) -> Boolean = { index -> label == \"shared\" && index == 0 }",
                "L0137",
            ),
            (
                "fun invalid(label: String): (Int) -> Boolean = move { index -> label == \"borrowed\" && index == 0 }",
                "L0138",
            ),
            (
                "fun invalid(own label: String): Unit { val f: (Int) -> Boolean = move { index -> label == \"owned\" && index == 0 }\nval after = label == \"after\" }",
                "L0131",
            ),
        ] {
            let owned = analyzed_unit(text, rooted);
            assert_eq!(unit_codes(&owned), [expected], "{text}");
            assert!(
                owned.captures().is_empty(),
                "ownership errors suppress executable capture facts"
            );
            assert!(owned.loans().is_empty());
            assert!(owned.drops().is_empty());
        }
    }
}

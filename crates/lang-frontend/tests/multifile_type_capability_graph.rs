//! SPEC-0197 compilation-unit capability、interface 与 inline layout graph 契约。

use lang_frontend::{
    diagnostic::Diagnostic,
    lexer::lex,
    name_resolution::{
        CompilationUnitNames, NameEnvironment, SourceUnitInput, index_compilation_unit,
        resolve_compilation_unit_names,
    },
    parser::{ParsedFile, parse_file},
    source::{SourceId, SourceMap},
    type_checking::{
        CompilationUnitTypes, FinalTypeAdmissionError, check_compilation_unit_types,
        collect_compilation_unit_signatures, complete_compilation_unit_types,
        standard_environments,
    },
};

fn parsed(sources: &mut SourceMap, name: &str, text: &str) -> (SourceId, ParsedFile) {
    let source = sources.add_source(name, text).expect("unique test source");
    let lexed = lex(sources, source).expect("lexing succeeds internally");
    let parsed = parse_file(sources, &lexed).expect("parsing succeeds internally");
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    (source, parsed)
}

fn names<'a>(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'a>],
    environment: &NameEnvironment,
) -> CompilationUnitNames {
    let index = index_compilation_unit(sources, inputs).expect("valid unit input");
    resolve_compilation_unit_names(sources, inputs, &index, environment)
        .expect("unit names resolve internally")
}

fn codes(diagnostics: &[Diagnostic]) -> Vec<String> {
    diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code().to_string())
        .collect()
}

fn primary_texts<'a>(sources: &'a SourceMap, diagnostics: &[Diagnostic]) -> Vec<&'a str> {
    diagnostics
        .iter()
        .map(|diagnostic| {
            sources
                .slice(diagnostic.primary_span())
                .expect("diagnostic span")
        })
        .collect()
}

#[test]
fn interfaces_are_rejected_in_cross_file_runtime_signature_positions() {
    let mut sources = SourceMap::new();
    let (protocol_id, protocol) = parsed(
        &mut sources,
        "protocol.ko",
        "package p\npublic interface Protocol",
    );
    let (api_id, api) = parsed(
        &mut sources,
        "api.ko",
        "package p\nvalue class Holder(val item: Protocol)\nfun use(input: Protocol): Protocol",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/protocol.ko", protocol_id, &protocol),
        SourceUnitInput::new("root", "p/api.ko", api_id, &api),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = names(&sources, &inputs, &name_environment)
        .validate()
        .expect("valid names");
    let signatures =
        collect_compilation_unit_signatures(&sources, &inputs, &names, &type_environment)
            .expect("signature collection succeeds");

    assert_eq!(codes(signatures.diagnostics()), ["L0094", "L0094", "L0094"]);
    assert_eq!(
        primary_texts(&sources, signatures.diagnostics()),
        ["Protocol", "Protocol", "Protocol"]
    );
    assert!(
        signatures
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.details().len() == 1)
    );
}

#[test]
fn inherited_interface_instances_reject_conflicting_invariant_arguments() {
    let mut sources = SourceMap::new();
    let (base_id, base) = parsed(
        &mut sources,
        "base.ko",
        "package p\ninterface Base<T>\ninterface ValidOnly { fun required(): Unit }\ninterface InvalidOnly { fun skipped(): Unit }",
    );
    let (left_id, left) = parsed(
        &mut sources,
        "left.ko",
        "package p\ninterface Left : Base<Int>, ValidOnly",
    );
    let (right_id, right) = parsed(
        &mut sources,
        "right.ko",
        "package p\ninterface Right : Base<String>, InvalidOnly",
    );
    let (both_id, both) = parsed(
        &mut sources,
        "both.ko",
        "package p\nclass Both : Left, Right",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/base.ko", base_id, &base),
        SourceUnitInput::new("root", "p/left.ko", left_id, &left),
        SourceUnitInput::new("root", "p/right.ko", right_id, &right),
        SourceUnitInput::new("root", "p/both.ko", both_id, &both),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = names(&sources, &inputs, &name_environment)
        .validate()
        .expect("valid names");
    let signatures =
        collect_compilation_unit_signatures(&sources, &inputs, &names, &type_environment)
            .expect("signature collection succeeds");

    assert_eq!(codes(signatures.diagnostics()), ["L0101", "L0095"]);
    assert_eq!(
        primary_texts(&sources, signatures.diagnostics()),
        ["Both", "Right"]
    );
    assert_eq!(signatures.diagnostics()[0].details().len(), 1);
    let requirement = signatures.diagnostics()[0]
        .details()
        .iter()
        .find_map(|detail| match detail {
            lang_frontend::diagnostic::DiagnosticDetail::Label(label) => {
                sources.slice(label.span()).ok()
            }
            lang_frontend::diagnostic::DiagnosticDetail::Note(_)
            | lang_frontend::diagnostic::DiagnosticDetail::Help(_) => None,
        })
        .expect("missing requirement label");
    assert_eq!(requirement, "required");
    let both = names
        .names()
        .index()
        .declarations()
        .iter()
        .find(|declaration| declaration.name() == "Both")
        .expect("Both declaration");
    let both = signatures
        .declaration(both.id())
        .and_then(|declaration| declaration.nominal())
        .expect("Both nominal signature");
    assert_eq!(both.direct_interfaces().len(), 1);
    assert_eq!(both.interfaces().len(), 3);
}

fn value_capability_entries(text: &str) -> (SourceMap, [CompilationUnitTypes; 2]) {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(&mut sources, "bounds.ko", text);
    let (environment, types) = standard_environments();
    let entries = [
        SourceUnitInput::memory_document(source, &file),
        SourceUnitInput::new("root", "bounds.ko", source, &file),
    ]
    .map(|input| {
        let inputs = [input];
        let names = names(&sources, &inputs, &environment).validate().unwrap();
        check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap()
    });
    (sources, entries)
}

#[test]
fn nullable_scalar_equatable_bounds_are_shared_by_signatures_and_constructions() {
    let (sources, entries) = value_capability_entries(
        r#"
        value class Item<T : Equatable>(val item: T)
        value class Ordered<T : Comparable>(val item: T)
        class Plain
        fun wrap(value: Int?): Item<Int?> = Item(value)
        fun explicit(): Item<Boolean?> = Item<Boolean?>(null)
        fun rejected(a: Item<Plain?>, b: Ordered<Char?>, c: Map<Int?, Int>): Unit {}
        fun <T> unproven(x: Item<T?>): Unit {}
        "#,
    );
    for typed in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0161"; 3]);
        assert_eq!(
            primary_texts(&sources, typed.diagnostics()),
            ["Plain?", "Char?", "T?"]
        );
        assert_eq!(typed.constructions().len(), 2);
    }
}

#[test]
fn object_and_view_equality_rejects_only_non_equatable_operands() {
    let (sources, entries) = value_capability_entries(
        r#"
        object Marker {}
        fun singleton(): Boolean = Marker == Marker
        fun optional(a: Marker?, b: Marker?): Boolean = a != b
        fun left(a: Marker?): Boolean = a == Marker
        fun right(a: Marker?): Boolean = Marker != a
        fun same(a: View<Int>, b: View<Int>): Boolean = a == b
        fun different(a: View<Int>, b: View<Int>): Boolean = b != a

        fun missing(a: Marker?): Boolean = ((null)) == a || a != null
        fun <T : Equatable> compared(a: T?, b: T?): Boolean = a == b
        fun <T : Hashable> hashed(a: T, b: T): Boolean = a != b
        fun <T : Comparable> ordered(a: T, b: T): Boolean = a == b
        "#,
    );
    for typed in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0085"; 6]);
        assert_eq!(
            primary_texts(&sources, typed.diagnostics()),
            ["==", "!=", "==", "!=", "==", "!="]
        );
    }
}

#[test]
fn when_selectors_must_be_comparable_but_can_still_test_for_null() {
    let (sources, entries) = value_capability_entries(
        r#"
        object Marker {}
        fun bad(): Int = when (Marker) { Marker -> 1; else -> 0 }
        fun views(a: View<Int>, b: View<Int>): Int = when (a) { b -> 1; else -> 0 }
        class Node {}
        fun mixed(subject: Node?): Int = when (subject) { null, Node() -> 1; else -> 0 }
        fun missing(x: Marker?): Boolean = when (x) { (null) -> true; else -> false }
        fun <T : Equatable> ok(x: T, y: T): Boolean = when (x) { y -> true; else -> false }
        "#,
    );
    for typed in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0107"; 3]);
        assert_eq!(
            primary_texts(&sources, typed.diagnostics()),
            ["Marker", "b", "Node()"]
        );
        for (diagnostic, subject) in typed.diagnostics().iter().zip(["Marker", "a", "subject"]) {
            let [lang_frontend::diagnostic::DiagnosticDetail::Label(label)] = diagnostic.details()
            else {
                panic!(
                    "each incomparable condition must identify the subject it was checked against"
                );
            };
            assert_eq!(sources.slice(label.span()), Ok(subject));
            assert!(label.span().end() <= diagnostic.primary_span().start());
        }
    }
}

#[test]
fn copyable_and_transferable_bounds_follow_cross_file_structural_types() {
    let mut sources = SourceMap::new();
    let (bounds_id, bounds) = parsed(
        &mut sources,
        "bounds.ko",
        "package p\nvalue class NeedsCopy<T: Copyable>(val item: T)\nvalue class NeedsTransfer<T: Transferable>(val item: T)",
    );
    let (models_id, models) = parsed(
        &mut sources,
        "models.ko",
        "package p\nvalue class CopyValue(val item: Int)\nclass Ref\nclass TransferRef(val text: String)",
    );
    let (api_id, api) = parsed(
        &mut sources,
        "api.ko",
        "package p\nfun inspect(okCopy: NeedsCopy<CopyValue>, badCopy: NeedsCopy<Ref>, okTransfer: NeedsTransfer<TransferRef>, badTransfer: NeedsTransfer<(Int) -> Int>): Unit",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/bounds.ko", bounds_id, &bounds),
        SourceUnitInput::new("root", "p/models.ko", models_id, &models),
        SourceUnitInput::new("root", "p/api.ko", api_id, &api),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = names(&sources, &inputs, &name_environment)
        .validate()
        .expect("valid names");
    let signatures =
        collect_compilation_unit_signatures(&sources, &inputs, &names, &type_environment)
            .expect("signature collection succeeds");

    assert_eq!(codes(signatures.diagnostics()), ["L0115", "L0141"]);
    assert_eq!(
        primary_texts(&sources, signatures.diagnostics()),
        ["Ref", "(Int) -> Int"]
    );
    assert!(signatures.clone().validate().is_err());
}

#[test]
fn known_capability_failure_survives_an_unbound_field() {
    let (mut name_environment, type_environment) = standard_environments();
    name_environment.declare_type("Unbound").unwrap();
    for (capability, field, bound_error) in [
        ("Copyable", "String", Some("L0115")),
        ("Copyable", "Int", None),
        ("Transferable", "Rc<Int>", Some("L0141")),
        ("Transferable", "String", None),
    ] {
        for argument in ["Unbound", "Int"] {
            let actual = format!("Payload<{argument}>");
            let mut sources = SourceMap::new();
            let (source, file) = parsed(
                &mut sources,
                "bounds.ko",
                &format!(
                    "value class Payload<A>(val pending: A, val known: {field})\n\
                     value class Needs<T: {capability}>(val item: T)\n\
                     fun <T: {capability}> take(): Int = 0\n\
                     fun signature(value: Needs<{actual}>): Int = 0\n\
                     fun local(): Unit {{ val item: Needs<{actual}> = error(\"unreachable\") }}\n\
                     fun call(): Int = take<{actual}>()"
                ),
            );
            for input in [
                SourceUnitInput::memory_document(source, &file),
                SourceUnitInput::new("root", "bounds.ko", source, &file),
            ] {
                let inputs = [input];
                let names = names(&sources, &inputs, &name_environment)
                    .validate()
                    .expect("valid names");
                let typed =
                    check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
                        .unwrap();
                let expected_bounds = bound_error
                    .map(|code| vec![(code.to_owned(), actual.as_str()); 3])
                    .unwrap_or_default();
                let observed_bounds = codes(typed.diagnostics())
                    .into_iter()
                    .zip(primary_texts(&sources, typed.diagnostics()))
                    .collect::<Vec<_>>();
                assert_eq!(observed_bounds, expected_bounds);
                let result = complete_compilation_unit_types(
                    &sources,
                    &inputs,
                    &names,
                    &type_environment,
                    &typed,
                );
                if bound_error.is_none() && argument == "Int" {
                    assert!(result.is_ok(), "{result:?}");
                    continue;
                }
                let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) = result else {
                    panic!("{result:?}");
                };
                let mut observed = codes(&diagnostics)
                    .into_iter()
                    .zip(primary_texts(&sources, &diagnostics))
                    .collect::<Vec<_>>();
                observed.sort();
                let mut expected = expected_bounds;
                if argument == "Unbound" {
                    expected.extend(vec![("L0165".to_owned(), "Unbound"); 3]);
                }
                assert_eq!(observed, expected);
            }
        }
    }
}

#[test]
fn callable_bounds_can_wait_for_unbound_fields_in_non_generic_types() {
    let (mut name_environment, type_environment) = standard_environments();
    name_environment.declare_type("Unbound").unwrap();
    for capability in ["Copyable", "Transferable"] {
        let mut sources = SourceMap::new();
        let (source, file) = parsed(
            &mut sources,
            "bounds.ko",
            &format!(
                "value class Payload(val item: Unbound)\n\
                 fun <T: {capability}> take(): Int = 0\n\
                 fun call(): Int = take<Payload>()"
            ),
        );
        let inputs = [SourceUnitInput::memory_document(source, &file)];
        let names = names(&sources, &inputs, &name_environment)
            .validate()
            .expect("valid names");
        let typed =
            check_compilation_unit_types(&sources, &inputs, &names, &type_environment).unwrap();
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.calls().is_empty());
        let result =
            complete_compilation_unit_types(&sources, &inputs, &names, &type_environment, &typed);
        let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) = result else {
            panic!("{result:?}");
        };
        assert_eq!(codes(&diagnostics), ["L0165", "L0165"]);
        assert_eq!(
            primary_texts(&sources, &diagnostics),
            ["Unbound", "take<Payload>()"]
        );
    }
}

#[test]
fn construction_bounds_separate_proven_failure_from_pending_fields() {
    let (mut name_environment, type_environment) = standard_environments();
    name_environment.declare_type("Unbound").unwrap();
    for (capability, field, code) in [
        ("Copyable", "String", "L0115"),
        ("Transferable", "Rc<Int>", "L0141"),
    ] {
        for (payload, actual, rejected) in [
            (
                format!("Payload<A>(val item: A, val known: {field})"),
                "Payload<Unbound>",
                true,
            ),
            ("Payload(val item: Unbound)".to_owned(), "Payload", false),
        ] {
            let mut sources = SourceMap::new();
            let call = format!("Needs<{actual}>(error(\"stop\"), keep())");
            let (source, file) = parsed(
                &mut sources,
                "construct.ko",
                &format!(
                    "value class {payload}\n\
                     class Needs<T: {capability}>(val item: T, val tail: Int)\n\
                     fun keep(): Int = 0\n\
                     fun run(): Unit {{ val result = {call} }}"
                ),
            );
            for input in [
                SourceUnitInput::memory_document(source, &file),
                SourceUnitInput::new("root", "construct.ko", source, &file),
            ] {
                let inputs = [input];
                let names = names(&sources, &inputs, &name_environment)
                    .validate()
                    .unwrap();
                let typed =
                    check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
                        .unwrap();
                assert!(typed.constructions().is_empty());
                assert!(typed.calls().iter().any(|descriptor| {
                    file.ast()
                        .expressions()
                        .get(descriptor.expression().expression())
                        .is_ok_and(|expr| sources.slice(expr.span()) == Ok("keep()"))
                }));
                let expected = rejected.then_some(code);
                assert_eq!(codes(typed.diagnostics()), expected.as_slice());
                let result = complete_compilation_unit_types(
                    &sources,
                    &inputs,
                    &names,
                    &type_environment,
                    &typed,
                );
                let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) = result else {
                    panic!("{result:?}");
                };
                if rejected {
                    assert_eq!(codes(&diagnostics), [code, "L0165"]);
                    assert_eq!(primary_texts(&sources, &diagnostics), [actual, "Unbound"]);
                } else {
                    assert_eq!(codes(&diagnostics), ["L0165", "L0165"]);
                    assert_eq!(primary_texts(&sources, &diagnostics), ["Unbound", &call]);
                }
            }
        }
    }
}

#[test]
fn inferred_construction_and_bare_enum_wait_for_structural_capability() {
    let (mut name_environment, type_environment) = standard_environments();
    name_environment.declare_type("Unbound").unwrap();
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "construct.ko",
        "value class Payload(val item: Unbound)\n\
         class Needs<T: Copyable>(val item: T)\n\
         enum class Maybe<T: Copyable> { Empty }\n\
         fun get(): Payload = error(\"stop\")\n\
         fun inferred(): Unit { val value = Needs(get()) }\n\
         fun bare(): Maybe<Payload> = Maybe.Empty",
    );
    let inputs = [SourceUnitInput::memory_document(source, &file)];
    let names = names(&sources, &inputs, &name_environment)
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment).unwrap();
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    assert!(typed.constructions().is_empty());
    let result =
        complete_compilation_unit_types(&sources, &inputs, &names, &type_environment, &typed);
    let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) = result else {
        panic!("{result:?}");
    };
    assert_eq!(codes(&diagnostics), ["L0165", "L0165", "L0165"]);
    assert_eq!(
        primary_texts(&sources, &diagnostics),
        ["Unbound", "Needs(get())", "Maybe.Empty"]
    );
}

#[test]
fn inferred_partial_constructor_still_checks_known_capability_failure() {
    let (mut name_environment, type_environment) = standard_environments();
    name_environment.declare_type("Unbound").unwrap();
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "construct.ko",
        "value class Payload<A>(val pending: A, val text: String)\n\
         class Needs<T: Copyable>(val item: T)\n\
         class Twice<T: Copyable>(val first: T, val second: T)\n\
         class Split<T: Copyable, U>(val item: T, val other: U)\n\
         fun run(value: Payload<Unbound>): Unit {\n\
             val result = Needs(value)\n\
             val constrained: Needs<Int> = Needs(value)\n\
             val repeated = Twice(value, value)\n\
             val separate = Split(\"text\", value)\n\
         }",
    );
    let inputs = [SourceUnitInput::memory_document(source, &file)];
    let names = names(&sources, &inputs, &name_environment)
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment).unwrap();
    assert!(typed.constructions().is_empty());
    // Guide 11（v0.57）：`Needs<Int>` 的 expected type 先定 `T = Int`，`value` 与参数类型不符报 L0084；
    // 其余三处无同 root expected type，由 operand 推导后报告 Copyable bound 失败。
    assert_eq!(
        codes(typed.diagnostics()),
        ["L0115", "L0084", "L0115", "L0115"]
    );
    assert_eq!(
        primary_texts(&sources, typed.diagnostics()),
        ["value", "value", "value", "\"text\""]
    );
    let result =
        complete_compilation_unit_types(&sources, &inputs, &names, &type_environment, &typed);
    let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) = result else {
        panic!("{result:?}");
    };
    assert_eq!(
        codes(&diagnostics),
        [
            "L0165", "L0115", "L0084", "L0115", "L0165", "L0115", "L0165"
        ]
    );
    assert_eq!(
        primary_texts(&sources, &diagnostics),
        [
            "Unbound", "value", "value", "value", "value", "\"text\"", "value"
        ]
    );
}

#[test]
fn rejected_bare_enum_bound_preserves_source_diagnostics() {
    let (name_environment, type_environment) = standard_environments();
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "construct.ko",
        "enum class Maybe<T: Copyable> { Empty }\n\
         fun bare(): Maybe<String> = Maybe.Empty",
    );
    let inputs = [SourceUnitInput::memory_document(source, &file)];
    let names = names(&sources, &inputs, &name_environment)
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment).unwrap();
    assert!(typed.constructions().is_empty());
    let result =
        complete_compilation_unit_types(&sources, &inputs, &names, &type_environment, &typed);
    let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) = result else {
        panic!("{result:?}");
    };
    assert_eq!(codes(&diagnostics), ["L0115", "L0115"]);
    assert_eq!(primary_texts(&sources, &diagnostics), ["String", "Empty"]);
}

#[test]
fn inline_value_and_enum_cycles_are_diagnosed_once_per_component() {
    let mut sources = SourceMap::new();
    let (a_id, a) = parsed(&mut sources, "a.ko", "package p\nvalue class A(val b: B)");
    let (b_id, b) = parsed(&mut sources, "b.ko", "package p\nvalue class B(val a: A)");
    let (loop_id, loop_file) = parsed(
        &mut sources,
        "loop.ko",
        "package p\nenum class Loop { Next(item: Loop) }\nclass Node(var next: Node?)\nvalue class Finite(val node: Node)",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/a.ko", a_id, &a),
        SourceUnitInput::new("root", "p/b.ko", b_id, &b),
        SourceUnitInput::new("root", "p/loop.ko", loop_id, &loop_file),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = names(&sources, &inputs, &name_environment)
        .validate()
        .expect("valid names");
    let signatures =
        collect_compilation_unit_signatures(&sources, &inputs, &names, &type_environment)
            .expect("signature collection succeeds");

    assert_eq!(codes(signatures.diagnostics()), ["L0116", "L0116"]);
    assert_eq!(
        primary_texts(&sources, signatures.diagnostics()),
        ["A", "Loop"]
    );
    assert!(signatures.clone().validate().is_err());
}

#[test]
fn structural_equality_rejects_only_required_fields_elements_and_variant_payloads() {
    let source = r#"class Item(val n: Int)
value class Direct(val item: Item)
value class Cell<T>(val item: T)
value class Wrapper<T>(val cell: Cell<List<T?>>)
value class Tag<T, U>(val tag: U)
enum class Choice<T> { Empty, Data(item: T) }
fun direct(x: Direct): Boolean = x == x
fun generic(x: Cell<Item>): Boolean = x != x
fun nested(x: Box<Wrapper<Item>>): Boolean = x == x
fun variant(x: Choice<Item>): Boolean = x != x
fun frozen(x: List<Item>): Boolean = x == x
fun fixed(x: Array<Cell<Item>>): Boolean = x != x
fun mutable(x: MutableList<Item?>): Boolean = x == x
fun repeat(x: Cell<Cell<Item>>): Boolean = x != x

fun phantom(x: Tag<Item, Float>): Boolean = x == x
fun shown(x: Choice<Double>): Boolean = x == x
fun nestedOk(x: Box<Wrapper<Int>>): Boolean = x == x
fun <T: Equatable> bounded(x: Cell<T>): Boolean = x == x
fun missing(x: Cell<Item>?): Boolean = x == null || null != x
"#;
    let (name_environment, type_environment) = standard_environments();
    let mut sources = SourceMap::new();
    let (id, file) = parsed(&mut sources, "eq.ko", source);
    for input in [
        SourceUnitInput::memory_document(id, &file),
        SourceUnitInput::new("root", "eq.ko", id, &file),
    ] {
        let inputs = [input];
        let names = names(&sources, &inputs, &name_environment)
            .validate()
            .unwrap();
        let typed =
            check_compilation_unit_types(&sources, &inputs, &names, &type_environment).unwrap();
        let diagnostics = typed.diagnostics();
        assert_eq!(codes(diagnostics), ["L0085"; 8], "{diagnostics:?}");
        assert_eq!(
            primary_texts(&sources, diagnostics),
            ["==", "!=", "==", "!=", "==", "!=", "==", "!="]
        );
    }
}

#[test]
fn structural_equality_stops_at_cycles_and_pending_fields_but_checks_other_branches() {
    let (mut name_environment, type_environment) = standard_environments();
    name_environment.declare_type("Unbound").unwrap();
    let mut sources = SourceMap::new();
    let (id, file) = parsed(
        &mut sources,
        "recursive.ko",
        r#"class Item(val id: Int)
enum class Chain<T> { Leaf(item: T), Link(next: Box<Chain<T>>) }
enum class Cycle<T> { End, Link(next: Box<Cycle<List<T>>>) }
value class Waiting(val unknown: Unbound)
value class Known(val item: Item, val unknown: Unbound)
fun legal(x: Chain<Int>): Boolean = x == x
fun unused(x: Cycle<Item>): Boolean = x == x
fun pending(x: Waiting): Boolean = x == x
fun bad(x: Chain<Item>): Boolean = x != x
fun certain(x: Known): Boolean = x == x
"#,
    );
    let inputs = [SourceUnitInput::memory_document(id, &file)];
    let names = names(&sources, &inputs, &name_environment)
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment).unwrap();
    assert_eq!(
        codes(typed.diagnostics()),
        ["L0085"; 2],
        "{:?}",
        typed.diagnostics()
    );
    assert_eq!(primary_texts(&sources, typed.diagnostics()), ["!=", "=="]);
}

#[test]
fn nullable_hashable_bound_follows_the_inner_type_in_both_units() {
    let (sources, entries) = value_capability_entries(
        r#"
        value class Key<T : Hashable>(val key: T)
        value class Nested(val key: Int?)
        fun wrap(value: Int?): Key<Int?> = Key(value)
        fun explicit(): Key<Int?> = Key<Int?>(null)
        fun nested(a: Map<Nested, Int>): Unit {}
        fun <T : Hashable> bounded(x: Key<T?>): Unit {}
        fun invalid(a: Key<Float?>): Unit {}
        fun <U> unproven(x: Key<U?>): Unit {}
        "#,
    );
    for typed in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0161"; 2]);
        assert_eq!(
            primary_texts(&sources, typed.diagnostics()),
            ["Float?", "U?"]
        );
        assert_eq!(typed.constructions().len(), 2);
    }
}

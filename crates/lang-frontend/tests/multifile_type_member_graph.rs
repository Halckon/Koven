//! SPEC-0197 compilation-unit member/interface contract graph。

use lang_frontend::{
    diagnostic::{Diagnostic, DiagnosticDetail},
    lexer::lex,
    name_resolution::{
        NameEnvironment, SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names,
    },
    parser::{ParsedFile, parse_file},
    source::{SourceId, SourceMap},
    type_checking::{
        BuiltinType, CompilationUnitSignatures, UnitTypeKind, collect_compilation_unit_signatures,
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

fn signatures(files: &[(&str, &str)]) -> (SourceMap, CompilationUnitSignatures) {
    signatures_with_authority(files, false)
}

/// `authorized` 模拟宿主对标准库源的授权；只有授权源才能声明 View 结果。
fn signatures_with_authority(
    files: &[(&str, &str)],
    authorized: bool,
) -> (SourceMap, CompilationUnitSignatures) {
    let mut sources = SourceMap::new();
    let parsed = files
        .iter()
        .map(|(path, text)| parsed(&mut sources, path, text))
        .collect::<Vec<_>>();
    let inputs = files
        .iter()
        .zip(&parsed)
        .map(|((path, _), (source, parsed))| SourceUnitInput::new("root", path, *source, parsed))
        .collect::<Vec<_>>();
    let (name_environment, mut type_environment) = standard_environments();
    if authorized {
        for (source, _) in &parsed {
            type_environment
                .authorize_range_source(&sources, *source)
                .expect("test source belongs to this map");
        }
    }
    let names = names(&sources, &inputs, &name_environment)
        .validate()
        .expect("valid compilation-unit names");
    let signatures =
        collect_compilation_unit_signatures(&sources, &inputs, &names, &type_environment)
            .expect("signature graph succeeds");
    (sources, signatures)
}

fn names<'a>(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'a>],
    environment: &NameEnvironment,
) -> lang_frontend::name_resolution::CompilationUnitNames {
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

fn diagnostic_spans<'a>(sources: &'a SourceMap, diagnostic: &Diagnostic) -> (&'a str, &'a str) {
    let primary = sources
        .slice(diagnostic.primary_span())
        .expect("primary span");
    let label = diagnostic
        .details()
        .iter()
        .find_map(|detail| match detail {
            DiagnosticDetail::Label(label) => sources.slice(label.span()).ok(),
            DiagnosticDetail::Note(_) | DiagnosticDetail::Help(_) => None,
        })
        .expect("related label");
    (primary, label)
}

#[test]
fn concrete_body_and_cross_file_interface_replacement_keep_l0098_l0099_spans() {
    let (sources, signatures) = signatures(&[
        (
            "p/base.ko",
            "package p\ninterface Base { fun act(input: Int): Int }",
        ),
        (
            "p/child.ko",
            "package p\ninterface Child : Base { fun act(input: Int): Long }",
        ),
        (
            "p/concrete.ko",
            "package p\nclass Concrete { fun absent(): Unit }",
        ),
    ]);

    assert_eq!(codes(signatures.diagnostics()), ["L0099", "L0098"]);
    assert_eq!(
        diagnostic_spans(&sources, &signatures.diagnostics()[0]),
        ("act", "act")
    );
    assert_eq!(
        diagnostic_spans(&sources, &signatures.diagnostics()[1]),
        ("absent", "Concrete")
    );
}

#[test]
fn override_errors_consume_the_same_shape_before_missing_requirement_checks() {
    let (_, signatures) = signatures(&[
        (
            "p/contract.ko",
            "package p\ninterface Required { fun run(input: Int): Int }",
        ),
        (
            "p/implementations.ko",
            "package p\n\
             class Missing : Required {}\n\
             class NeedsOverride : Required { fun run(input: Int): Int = 1 }\n\
             class BadReturn : Required { override fun run(input: Int): Long = 1L }\n\
             class Extra { override fun lone(): Unit {} }\n\
             class Hidden : Required { private override fun run(input: Int): Int = 1 }\n\
             class Good : Required { override fun run(borrow input: Int): Int = 1 }",
        ),
    ]);

    assert_eq!(
        codes(signatures.diagnostics()),
        ["L0101", "L0100", "L0100", "L0100", "L0100"]
    );
}

#[test]
fn generic_substitution_defaults_and_companion_members_preserve_instance_contracts() {
    let (_, signatures) = signatures(&[
        (
            "p/contracts.ko",
            "package p\n\
             interface Required<T> { fun apply(input: T): T }\n\
             interface Left { fun ping(): Int = 1 }\n\
             interface Right { fun ping(): Int = 2 }",
        ),
        (
            "p/implementations.ko",
            "package p\n\
             class Good<U> : Required<U> { override fun apply(input: U): U = input }\n\
             class Conflict : Left, Right {}\n\
             class CompanionOnly : Required<Int> {\n\
                 companion { fun apply(input: Int): Int = input }\n\
             }",
        ),
    ]);

    assert_eq!(codes(signatures.diagnostics()), ["L0102", "L0101"]);
}

#[test]
fn instance_and_companion_callable_shapes_use_distinct_scopes() {
    let (_, signatures) = signatures(&[(
        "p/scoped.ko",
        "package p\n\
         class Scoped {\n\
             fun same(input: Int): Unit {}\n\
             companion { fun same(input: Int): Unit {} }\n\
         }",
    )]);

    assert!(
        signatures.diagnostics().is_empty(),
        "{:?}",
        signatures.diagnostics()
    );
    let scoped = signatures
        .declarations()
        .iter()
        .find_map(|declaration| declaration.nominal())
        .expect("Scoped nominal");
    assert_eq!(scoped.members().len(), 1);
    assert_eq!(scoped.companion_members().len(), 1);
    assert_eq!(scoped.members()[0].name(), "same");
    assert_eq!(scoped.companion_members()[0].name(), "same");
}

#[test]
fn delegation_validation_suppresses_derivative_missing_member_diagnostics() {
    let (sources, signatures) = signatures(&[
        (
            "p/contracts.ko",
            "package p\n\
             interface Draw { fun draw(): Unit }\n\
             interface OtherContract { fun draw(): Unit }\n\
             interface Sink<T> { fun send(input: T): Unit }\n\
             class Renderer : Draw { override fun draw(): Unit {} }\n\
             class IntSink : Sink<Int> { override fun send(input: Int): Unit {} }\n\
             class Other {}",
        ),
        (
            "p/delegates.ko",
            "package p\n\
             class Mutable(var renderer: Renderer) : Draw by renderer {}\n\
             class Wrong(val other: Other) : OtherContract by other {}\n\
             class Valid(val sink: IntSink) : Sink<Int> by sink {}",
        ),
    ]);

    assert_eq!(codes(signatures.diagnostics()), ["L0103", "L0104"]);
    let [plan] = signatures.delegations() else {
        panic!("expected exactly one valid delegation plan");
    };
    let owner = signatures
        .declaration(plan.owner())
        .and_then(|declaration| declaration.nominal())
        .expect("delegation owner nominal");
    assert_eq!(plan.interface(), owner.direct_interfaces()[0]);
    assert_eq!(plan.target(), owner.fields()[0].symbol());
    let Some(UnitTypeKind::Nominal { arguments, .. }) = signatures.types().get(plan.interface())
    else {
        panic!("delegated interface must retain its nominal instance");
    };
    assert_eq!(arguments.len(), 1);
    assert_eq!(
        signatures.types().get(arguments[0]),
        Some(&UnitTypeKind::Builtin(BuiltinType::Int))
    );
    assert_eq!(sources.slice(plan.by_span()).expect("by span"), "by");
    assert_eq!(
        sources
            .slice(plan.delegation_span())
            .expect("delegation span"),
        "by sink"
    );
}

#[test]
fn rejected_duplicate_hierarchy_edge_cannot_supply_a_delegate() {
    let (_, signatures) = signatures(&[
        (
            "p/contracts.ko",
            "package p\n\
             interface Draw { fun draw(): Unit }\n\
             class Renderer : Draw { override fun draw(): Unit {} }",
        ),
        (
            "p/duplicate.ko",
            "package p\n\
             class Duplicate(val renderer: Renderer) : Draw, Draw by renderer {}",
        ),
    ]);

    assert_eq!(codes(signatures.diagnostics()), ["L0101", "L0095"]);
}

#[test]
fn multiple_delegates_and_delegate_plus_foreign_default_emit_l0105() {
    let (sources, signatures) = signatures(&[
        (
            "p/contracts.ko",
            "package p\n\
             interface Draw { fun act(): Unit }\n\
             interface Reset { fun act(): Unit }\n\
             interface Default { fun act(): Unit {} }\n\
             class Drawer : Draw { override fun act(): Unit {} }\n\
             class Resetter : Reset { override fun act(): Unit {} }",
        ),
        (
            "p/delegates.ko",
            "package p\n\
             class Two(val draw: Drawer, val reset: Resetter)\n\
                 : Draw by draw, Reset by reset {}\n\
             class Mixed(val draw: Drawer) : Draw by draw, Default {}\n\
             class Resolved(val draw: Drawer, val reset: Resetter)\n\
                 : Draw by draw, Reset by reset { override fun act(): Unit {} }",
        ),
    ]);

    assert_eq!(codes(signatures.diagnostics()), ["L0105", "L0105"]);
    for diagnostic in signatures.diagnostics() {
        assert_eq!(
            sources
                .slice(diagnostic.primary_span())
                .expect("L0105 primary"),
            "by"
        );
        assert_eq!(diagnostic.details().len(), 2);
    }
}

/// 调用方经接口上界只检查接口签名，实现或子接口改变类型参数上界会绕过 Copyable/Transferable。
#[test]
fn replacements_must_keep_type_parameter_bounds() {
    let (sources, signatures) = signatures(&[
        (
            "p/contracts.ko",
            "package p\n\
             interface Named<A> { fun name(): Int }\n\
             interface Free { fun <T> take(own x: T): Int }\n\
             interface Copy { fun <T : Copyable> take(own x: T): Int }\n\
             interface Bound<A> { fun <T : Named<A>> take(own x: T): Int }",
        ),
        (
            "q/implementations.ko",
            "package q\n\
             import p.*\n\
             class Tighter : Free { override fun <T : Transferable> take(own x: T): Int = 1 }\n\
             class Looser : Copy { override fun <T> take(own x: T): Int = 1 }\n\
             class WrongArgument : Bound<Int> { override fun <T : Named<Long>> take(own x: T): Int = 1 }\n\
             class Both : Free, Copy { override fun <T> take(own x: T): Int = 1 }\n\
             interface Child : Free { fun <T : Equatable> take(own x: T): Int = 1 }\n\
             class ExplicitAny : Free { override fun <U : Any> take(own x: U): Int = 1 }\n\
             class Renamed : Copy { override fun <U : Copyable> take(own x: U): Int = 1 }\n\
             class Substituted : Bound<Int> { override fun <U : Named<Int>> take(own x: U): Int = 1 }\n\
             class Generic<B> : Bound<B> { override fun <U : Named<B>> take(own x: U): Int = 1 }",
        ),
    ]);

    let mut actual = codes(signatures.diagnostics());
    actual.sort();
    assert_eq!(actual, ["L0099", "L0100", "L0100", "L0100", "L0100"]);
    for diagnostic in signatures.diagnostics() {
        let (primary, label) = diagnostic_spans(&sources, diagnostic);
        assert!(matches!(primary, "override" | "take"), "{primary}");
        assert_eq!(label, "take");
    }
}

/// 结果来源决定调用方对哪个 owner 建立 loan；按参数位置而非参数名比较。
#[test]
fn replacements_must_keep_borrow_result_sources() {
    let (sources, signatures) = signatures(&[
        (
            "p/contracts.ko",
            "package p\n\
             class Node(val value: Int)\n\
             interface Pick { fun pick(a: Node, b: Node): borrow Node from a = a }\n\
             interface Owned { fun pick(a: Node, b: Node): Node }\n\
             interface Named { fun name(): Node }",
        ),
        (
            "p/implementations.ko",
            "package p\n\
             class OtherSource : Pick { override fun pick(a: Node, b: Node): borrow Node from b = b }\n\
             class NowOwned : Pick { override fun pick(a: Node, b: Node): Node = Node(1) }\n\
             class NowBorrowed : Owned { override fun pick(a: Node, b: Node): borrow Node from a = a }\n\
             class FromThis(val node: Node) : Named {\n\
                 override fun name(): borrow Node from this = this.node\n\
             }\n\
             interface Child : Pick { fun pick(a: Node, b: Node): borrow Node from b = b }\n\
             class SamePosition : Pick { override fun pick(b: Node, a: Node): borrow Node from b = b }",
        ),
    ]);

    let mut actual = codes(signatures.diagnostics());
    actual.sort();
    assert_eq!(actual, ["L0099", "L0100", "L0100", "L0100", "L0100"]);
    for diagnostic in signatures.diagnostics() {
        let (primary, label) = diagnostic_spans(&sources, diagnostic);
        assert!(matches!(primary, "override" | "pick"), "{primary}");
        assert!(matches!(label, "pick" | "name"), "{label}");
    }
}

/// 新交付的 View 同样受来源约束；换来源或换成独立结果都会让调用方保护错误的列表。
#[test]
fn replacements_must_keep_carrier_result_sources() {
    let (_, signatures) = signatures_with_authority(
        &[(
            "p/carrier.ko",
            "package p\n\
         interface Window { fun view(a: List<Int>, b: List<Int>): View<Int> from a = a.slice(0..<1) }\n\
         class Same : Window { override fun view(x: List<Int>, y: List<Int>): View<Int> from x = x.slice(0..<1) }\n\
         class Other : Window { override fun view(a: List<Int>, b: List<Int>): View<Int> from b = b.slice(0..<1) }",
        )],
        true,
    );

    assert_eq!(codes(signatures.diagnostics()), ["L0100"]);
}

/// `(own T) -> R` 与 `(T) -> R` 是不同函数类型；shape 忽略模式，合同不能忽略。
#[test]
fn replacements_must_keep_function_type_parameter_modes() {
    let (_, signatures) = signatures(&[(
        "p/functions.ko",
        "package p\n\
         class Node(val value: Int)\n\
         interface Consume { fun run(f: (own Node) -> Int): Int }\n\
         interface Make { fun make(): (own Node) -> Int }\n\
         class Borrowing : Consume { override fun run(f: (Node) -> Int): Int = 1 }\n\
         class Returning : Make { override fun make(): (Node) -> Int = { node -> node.value } }\n\
         class Exact : Consume { override fun run(f: (own Node) -> Int): Int = f(Node(1)) }\n\
         interface Read { fun run(f: (Node) -> Int): Int }\n\
         class ExplicitBorrow : Read { override fun run(f: (borrow Node) -> Int): Int = 1 }",
    )]);

    assert_eq!(codes(signatures.diagnostics()), ["L0100", "L0100"]);
}

/// 委托生成项沿用接口合同；多来源菱形不能用带另一上界的默认体满足抽象要求。
#[test]
fn delegation_and_diamond_defaults_use_the_full_contract() {
    let (_, signatures) = signatures(&[(
        "p/diamond.ko",
        "package p\n\
         interface Root { fun <T : Copyable> take(own x: T): Int }\n\
         interface Loose { fun <T> take(own x: T): Int = 1 }\n\
         class Target : Root { override fun <T : Copyable> take(own x: T): Int = 1 }\n\
         class Delegating(val target: Target) : Root by target {}\n\
         class Mixed : Root, Loose {}",
    )]);

    assert_eq!(codes(signatures.diagnostics()), ["L0101"]);
    let [plan] = signatures.delegations() else {
        panic!("expected one delegation plan");
    };
    assert_eq!(plan.forwarders().len(), 1);
    assert!(plan.forwarders()[0].implementation().is_some());
}

/// 上界或来源子句自身已有诊断时，不再对同一成员追加合同不符。
#[test]
fn diagnosed_contract_parts_do_not_cascade() {
    let (_, signatures) = signatures(&[(
        "p/recovery.ko",
        "package p\n\
         class Node(val value: Int)\n\
         interface BadBound { fun <T : Node> take(own x: T): Int }\n\
         class ImplementsBadBound : BadBound { override fun <T> take(own x: T): Int = 1 }\n\
         interface BadSource { fun pick(own a: Node): borrow Node from a }\n\
         class ImplementsBadSource : BadSource { override fun pick(own a: Node): Node = a }",
    )]);

    let mut actual = codes(signatures.diagnostics());
    actual.sort();
    assert_eq!(actual, ["L0092", "L0162"]);
}

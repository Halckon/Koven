//! 残缺源码的 Unit 恢复分析必须返回部分事实，不能变成内部错误（SPEC-1335 P2）。

use lang_frontend::{
    analysis::{UnitNameSnapshot, UnitSourceDescriptor, analyze_unit_names, analyze_unit_recovery},
    ownership_checking::CompilationUnitOwnership,
    source::SourceMap,
    type_checking::{BuiltinType, CompilationUnitTypes, UnitTypeKind, standard_environments},
};

/// 类型或所有权内部错误直接使测试失败；残缺源码也不得取得可执行资格。
fn recover(
    text: &str,
) -> (
    UnitNameSnapshot,
    CompilationUnitTypes,
    CompilationUnitOwnership,
) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("untitled:Damaged", text).unwrap();
    let (names, environment) = standard_environments();
    let snapshot = analyze_unit_names(
        sources,
        vec![UnitSourceDescriptor::memory_document(source)],
        names,
    )
    .unwrap_or_else(|error| panic!("name analysis failed for {text:?}: {error}"));
    assert!(snapshot.validated_names().is_none(), "{text:?}");
    let (typed, owned) = analyze_unit_recovery(&snapshot, &environment)
        .unwrap_or_else(|error| panic!("recovery failed for {text:?}: {error}"));
    assert!(typed.clone().validate().is_err(), "{text:?}");
    assert!(owned.clone().validate().is_err(), "{text:?}");
    (snapshot, typed, owned)
}

fn name_codes(text: &str) -> Vec<String> {
    recover(text)
        .0
        .names()
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code().to_string())
        .collect()
}

fn assert_reports(text: &str, code: &str) {
    let codes = name_codes(text);
    assert!(
        codes.iter().any(|actual| actual == code),
        "{text:?}: {codes:?}"
    );
}

#[test]
fn lambda_inside_discarded_syntax_is_not_a_missing_capture_scope() {
    assert_reports("fun t(): Unit { f{}else }", "L0013");
    assert_reports("fun f() { ({}else", "L0013");
    assert_reports("fun String.f() = {this}", "L0021");
    assert_reports(
        "class C { fun f() { g { this::1 { this } else } } }",
        "L0013",
    );
}

#[test]
fn rejected_member_declarations_keep_the_rest_of_the_class_analyzed() {
    for text in [
        "class{class",
        "class A { class B {} }",
        "class A { object B { fun f(): Int = 1 } }",
        "class A { val x: Int = 1 }",
        "interface I { val x: Int }",
        "class A { companion { val x = 1\ncompanion { class B } } }",
    ] {
        assert_reports(text, "L0077");
    }
    // 被拒绝成员的名称不再缺少类型；同类中其余成员仍取得签名。
    let (_, typed, _) = recover(
        "class A { val x: Int = 1\nclass B\nfun g(b: B): Int = x\nfun ok(own n: Int): Int = n }",
    );
    let nominal = typed
        .signatures()
        .declarations()
        .iter()
        .find_map(|declaration| declaration.nominal())
        .unwrap();
    assert_eq!(nominal.members().len(), 2);
    assert!(nominal.fields().is_empty());
}

#[test]
fn unnamed_payload_keeps_the_types_of_its_named_neighbours() {
    assert_reports("enum e{r(public", "L0019");
    assert_reports("value class V(val : Int)", "L0019");
    let (snapshot, typed, _) = recover("enum class E { A(val x: Int, val : Int, val y: String) }");
    let case = typed
        .signatures()
        .declarations()
        .iter()
        .find_map(|declaration| declaration.nominal())
        .map(|nominal| nominal.enum_cases()[0].clone())
        .unwrap();
    let payloads = case
        .payloads()
        .iter()
        .map(|field| (field.name().to_owned(), typed.types().get(field.ty())))
        .collect::<Vec<_>>();
    assert_eq!(
        payloads,
        [
            (
                "x".to_owned(),
                Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            ),
            (
                "y".to_owned(),
                Some(&UnitTypeKind::Builtin(BuiltinType::String))
            ),
        ],
        "{:?}",
        snapshot.names().diagnostics()
    );
}

#[test]
fn unfinished_types_after_a_rejection_have_no_move_or_copy_effect() {
    assert_reports("class Shape fun(s Shape)=when{*s.r}is", "L0058");
    assert_reports("val top top", "L0020");
    // 按值实参走独立的交付路径，须单独覆盖。
    assert_reports(
        "interface P\nfun g(own p: P): Unit {}\nfun d(own p: P): Unit { missing\ng(p) }",
        "L0080",
    );
    assert_reports("fun f(): Unit { missing!! }", "L0080");
    assert_reports(
        "interface P\nfun d(p: P): Unit { missing\nval x = p }",
        "L0080",
    );
}

#[test]
fn an_independent_function_still_gets_ownership_diagnostics() {
    let (_, _, owned) = recover(
        "fun take(own s: String): Unit {}\n\
         class A { val x: Int = 1 }\n\
         fun run(own s: String): Unit { take(s)\ntake(s) }",
    );
    assert_eq!(owned.diagnostics().len(), 1, "{:?}", owned.diagnostics());
}

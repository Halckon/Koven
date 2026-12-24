//! SPEC-1330 复审回归：`this` 的条件消费与按值交付、闭包环境 loan 经借用结果和循环回边的存活。

use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{
        CompilationUnitOwnership, OwnershipDeferredReason, UnitValueDeliveryKind,
        UnitValueDeliverySource, check_compilation_unit_ownership,
    },
    parser::parse_file,
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

struct Checked {
    owned: CompilationUnitOwnership,
    /// 每条诊断的错误码与 primary 源码片段。
    diagnostics: Vec<(String, String)>,
}

fn analyze(text: &str) -> Checked {
    let mut sources = SourceMap::new();
    let source = sources.add_source("main.ko", text).unwrap();
    let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
    assert!(
        parsed.diagnostics().is_empty(),
        "{text}: {:?}",
        parsed.diagnostics()
    );
    let inputs = [SourceUnitInput::new("root", "main.ko", source, &parsed)];
    let (name_environment, type_environment) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_environment)
        .unwrap()
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .unwrap()
        .validate()
        .unwrap();
    let owned =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .unwrap_or_else(|error| panic!("{text}: {error}"));
    let diagnostics = owned
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code().to_string(),
                sources
                    .slice(diagnostic.primary_span())
                    .unwrap()
                    .to_string(),
            )
        })
        .collect();
    Checked { owned, diagnostics }
}

fn accepts(text: &str) {
    let checked = analyze(text);
    assert_eq!(checked.diagnostics, [], "{text}");
    assert!(
        checked.owned.deferred().is_empty(),
        "{text}: {:?}",
        checked.owned.deferred()
    );
}

fn rejects(text: &str, expected: &[(&str, &str)]) {
    let checked = analyze(text);
    let actual = checked
        .diagnostics
        .iter()
        .map(|(code, primary)| (code.as_str(), primary.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(actual, expected, "{text}");
}

fn defers_resource(text: &str) {
    let checked = analyze(text);
    assert_eq!(checked.diagnostics, [], "{text}");
    assert!(
        checked
            .owned
            .deferred()
            .iter()
            .any(|fact| fact.reason() == OwnershipDeferredReason::ResourceLifetime),
        "部分路径消费资源 this 后没有唯一析构点，必须拒绝: {text}"
    );
}

const CONDITIONAL_CONSUMERS: [&str; 4] = [
    "if (flag) { this.finish() }; tick()",
    "if (flag) { finish() } else { tick() }; tick()",
    "when (flag) { true -> { this.finish() }\n else -> { tick() } }; tick()",
    "val done = flag && this.check(); tick()",
];

fn receiver(resource: &str, body: &str) -> String {
    format!(
        "fun tick(): Unit {{}}\n\
         class Guard {{ deinit() {{}} }}\n\
         {resource}\n\
         own fun finish(): Unit {{}}\n\
         own fun check(): Boolean = true\n\
         own fun run(flag: Boolean): Unit {{ {body} }} }}"
    )
}

#[test]
fn partially_consumed_resource_this_is_deferred_like_a_named_owner() {
    for resource in [
        "class A { deinit() {}",
        "class A(val guard: Guard) {",
        "fun use(): Unit { A<Guard>(Guard()).run(true) }\nclass A<T>(val value: T) {",
        "enum class A { One(guard: Guard), Nil;",
    ] {
        for body in CONDITIONAL_CONSUMERS {
            defers_resource(&receiver(resource, body));
        }
    }
    // 具名 owner 的对照：两者必须同规则。
    defers_resource(
        "class A { deinit() {} }\nfun tick(): Unit {}\nfun eat(own a: A): Unit {}\n\
         fun run(own a: A, flag: Boolean): Unit { if (flag) { eat(a) }; tick() }",
    );
}

#[test]
fn interface_default_this_is_deferred_only_when_an_implementor_holds_a_resource() {
    let program = |implementor: &str| {
        format!(
            "fun tick(): Unit {{}}\nclass Guard {{ deinit() {{}} }}\n\
             interface Finish {{ own fun finish(): Unit\n\
             own fun run(flag: Boolean): Unit {{ if (flag) {{ this.finish() }}; tick() }} }}\n\
             {implementor}\n override own fun finish(): Unit {{}} }}"
        )
    };
    defers_resource(&program("class A : Finish { deinit() {}"));
    defers_resource(&program("class A(val guard: Guard) : Finish {"));
    // 无关的资源 class 不影响纯内存实现。
    accepts(&program("class A(val name: String) : Finish {"));
}

/// 泛型接收者按实际实例判定：无关资源不影响纯内存实例，资源实例或无法列举的实例仍须拒绝。
#[test]
fn generic_this_is_classified_by_its_instances() {
    let program = |uses: &str| {
        format!(
            "fun tick(): Unit {{}}\nclass Guard {{ deinit() {{}} }}\n\
             class A<T>(val value: T) {{\n own fun finish(): Unit {{}}\n\
             own fun run(flag: Boolean): Unit {{ if (flag) {{ this.finish() }}; tick() }} }}\n{uses}"
        )
    };
    accepts(&program(
        "fun main(): Unit { A<Int>(1).run(true); A<String>(\"a\").run(false) }",
    ));
    // 从未实例化的模板不会运行，不能让整个编译单元被拒绝。
    accepts(&program(""));
    defers_resource(&program("fun main(): Unit { A<Guard>(Guard()).run(true) }"));
    defers_resource(&program(
        "fun <U> go(own value: U): Unit { A<U>(value).run(true) }\n\
         fun main(): Unit { go<Guard>(Guard()) }",
    ));
}

#[test]
fn balanced_or_pure_memory_this_keeps_a_static_drop_plan() {
    for body in CONDITIONAL_CONSUMERS {
        accepts(&receiver("class A(val name: String) {", body));
    }
    for body in [
        "if (flag) { this.finish() } else { this.finish() }; tick()",
        "if (flag) { this.finish(); return }; tick()",
        "if (flag) { tick() }; tick()",
    ] {
        accepts(&receiver("class A { deinit() {}", body));
    }
    // 整个编译单元没有资源来源时，泛型模板也是纯内存。
    accepts(
        "fun tick(): Unit {}\nclass A<T>(val value: T) {\n own fun finish(): Unit {}\n\
         own fun run(flag: Boolean): Unit { if (flag) { this.finish() }; tick() } }",
    );
}

const EAT: &str = "fun eat(own a: A): Unit {}\nfun look(a: A): Unit {}\n";

#[test]
fn this_is_moved_as_a_whole_by_an_own_argument() {
    for argument in ["this", "(this)", "a = this"] {
        let text = format!(
            "class A(val name: String) {{ own fun run(): Unit {{ eat({argument}) }} }}\n{EAT}"
        );
        let checked = analyze(&text);
        assert_eq!(checked.diagnostics, [], "{text}");
        let [delivery] = checked.owned.value_deliveries() else {
            panic!("{text}: {:?}", checked.owned.value_deliveries());
        };
        assert_eq!(delivery.kind(), UnitValueDeliveryKind::Move);
        assert!(matches!(
            delivery.source(),
            UnitValueDeliverySource::This(_)
        ));
        assert_eq!(delivery.place(), None);
    }
    let copied = analyze(
        "value class A(val code: Int) { fun run(): Unit { eat(this); eat(this) } }\nfun eat(own a: A): Unit {}",
    );
    assert_eq!(copied.diagnostics, []);
    assert!(
        copied
            .owned
            .value_deliveries()
            .iter()
            .all(|delivery| delivery.kind() == UnitValueDeliveryKind::Copy)
    );
}

#[test]
fn this_own_argument_enforces_receiver_ownership() {
    let program = |method: &str| {
        format!(
            "class A(val name: String) {{ {method} }}\n{EAT}fun two(own a: A, own b: A): Unit {{}}"
        )
    };
    for body in [
        "eat(this); eat(this)",
        "two(this, this)",
        "eat(this); look(this)",
    ] {
        rejects(
            &program(&format!("own fun run(): Unit {{ {body} }}")),
            &[("L0131", "this")],
        );
    }
    rejects(
        &program("own fun run(flag: Boolean): Unit { while (flag) { eat(this) } }"),
        &[("L0131", "this")],
    );
    for method in ["fun run()", "inout fun run()"] {
        rejects(
            &program(&format!("{method}: Unit {{ eat(this) }}")),
            &[("L0133", "this")],
        );
    }
    defers_resource(&format!(
        "class A {{ deinit() {{}}\n own fun run(flag: Boolean): Unit {{ if (flag) {{ eat(this) }}; look2() }} }}\n{EAT}fun look2(): Unit {{}}"
    ));
}

const VIEW: &str = "fun view(borrow f: () -> Int): borrow () -> Int from f = f\n\
                    fun call(borrow f: () -> Int): Int = f()\n";

#[test]
fn a_borrowed_closure_result_keeps_the_captured_loan() {
    for body in [
        "borrow val g = view(f); a = 5; println(\"${g()}\")",
        "borrow val g = view((f)); a = 5; println(\"${g()}\")",
        "borrow val g = view(f); borrow val h = view(g); a = 5; println(\"${h()}\")",
        "val k: () -> Int = { f() }; borrow val g = view(k); a = 5; println(\"${g()}\")",
        "borrow val g = f; a = 5; println(\"${g()}\")",
    ] {
        rejects(
            &format!("{VIEW}fun run(): Unit {{ var a = 1; val f: () -> Int = {{ a }}; {body} }}"),
            &[("L0135", "a")],
        );
    }
    rejects(
        "class A(val name: String)\nfun eat(own a: A): Unit {}\n\
         fun view(borrow f: () -> Unit): borrow () -> Unit from f = f\n\
         fun run(own a: A): Unit { val f: () -> Unit = { println(a.name) }; borrow val g = view(f); eat(a); g() }",
        &[("L0135", "a")],
    );
}

/// 独占环境的借用结果尚不支持：每种写法都必须以 L0164 拒绝，且不因同一根因级联 L0135。
#[test]
fn an_exclusive_environment_behind_a_borrow_result_is_rejected_once() {
    for source in ["view(f)", "view((f))", "view(k)"] {
        let text = format!(
            "{VIEW}fun run(): Unit {{ var a = 1; val f: () -> Int = {{ a = 2; 3 }}; \
             val k: () -> Int = {{ f() }}; borrow val g = {source}; a = 5; println(\"${{g()}}\") }}"
        );
        let checked = analyze(&text);
        assert!(!checked.diagnostics.is_empty(), "{text}");
    }
    rejects(
        &format!(
            "{VIEW}fun run(): Unit {{ var a = 1; val f: () -> Int = {{ a = 2; 3 }}; borrow val g = view(f); a = 5; println(\"${{g()}}\") }}"
        ),
        &[("L0164", "f")],
    );
}

#[test]
fn the_captured_loan_ends_with_the_borrowed_closure_result() {
    for body in [
        "borrow val g = view(f); println(\"${g()}\")",
        "borrow val g = view(f); println(\"${g()}\"); a = 5",
        "block { borrow val g = view(f); println(\"${g()}\") }; a = 5",
        "println(\"${call(view(f))}\"); a = 5",
        "println(\"${call(f)}\"); a = 5",
        "println(\"${f()}\"); a = 5",
    ] {
        let text =
            format!("{VIEW}fun run(): Unit {{ var a = 1; val f: () -> Int = {{ a }}; {body} }}");
        assert_eq!(analyze(&text).diagnostics, [], "{text}");
    }
}

fn looped(setup: &str, body: &str) -> String {
    format!(
        "fun bump(inout x: Int): Boolean {{ x = x + 1; return x < 4 }}\n\
         fun run(flag: Boolean, own other: () -> Int): Unit {{\n\
         var a = 0; var i = 0; var g: () -> Int = {setup}\n{body}\n}}"
    )
}

#[test]
fn a_capture_carried_over_a_backedge_conflicts_with_the_next_iteration() {
    for (body, access) in [
        (
            "while (i < 3) { i = i + 1; a = a + 10; println(\"${g()}\"); g = { a } }",
            "a",
        ),
        (
            "for (n in 1..3) { a = a + 10; println(\"${g()}\"); g = { a } }",
            "a",
        ),
        (
            "loop { a = a + 10; println(\"${g()}\"); g = { a }; if (flag) { continue }; break }",
            "a",
        ),
        (
            "while (i < 3) { i = i + 1; println(\"${g()}\"); g = { i } }",
            "i",
        ),
        ("while (bump(&a)) { println(\"${g()}\"); g = { a } }", "&"),
        (
            "while (i < 3) { i = i + 1; val h = g; g = { 0 }; a = a + 1; println(\"${h()}\"); g = { a } }",
            "a",
        ),
        // 第二轮的 break 仍持有第一轮的环境。
        (
            "loop { if (i > 0) { break }; i = 1; g = { a } }\n a = 5; println(\"${g()}\")",
            "a",
        ),
    ] {
        rejects(&looped("{ 100 }", body), &[("L0135", access)]);
    }
    // 入口闭包来源未知时只作保守拒绝。
    rejects(
        &looped(
            "other",
            "for (n in 1..3) { a = a + 10; println(\"${g()}\"); g = { a } }",
        ),
        &[("L0164", "a")],
    );
}

#[test]
fn a_receiver_capture_carried_over_a_backedge_conflicts() {
    rejects(
        "class C(var n: Int) { inout fun run(): Unit { var g: () -> Int = { 100 }; var i = 0\n\
         while (i < 3) { i = i + 1; this.n = this.n + 1; println(\"${g()}\"); g = { this.n } } } }",
        &[("L0135", "this.n")],
    );
}

#[test]
fn loops_without_a_conflicting_carried_capture_stay_accepted() {
    for body in [
        "while (i < 3) { i = i + 1; println(\"${g()}\"); g = { a } }",
        "for (n in 1..3) { println(\"${g()}\"); g = { a } }",
        // 旧环境在本轮写入前已经结束。
        "while (i < 3) { i = i + 1; println(\"${g()}\"); a = a + 1; g = { a } }",
        "while (i < 3) { i = i + 1; a = a + 1; g = { a } }\n println(\"${g()}\")",
        "while (i < 3) { i = i + 1; g = { 0 }; a = a + 1; println(\"${g()}\"); g = { a } }",
        // 闭包不跨回边。
        "while (i < 3) { i = i + 1; val h: () -> Int = { a }; println(\"${h()}\"); a = a + 1 }",
        "while (i < 3) { i = i + 1; g = { a }; println(\"${g()}\"); a = a + 1 }",
        "loop { g = { a }; break }\n println(\"${g()}\"); a = 5",
    ] {
        let text = looped("{ 100 }", body);
        assert_eq!(analyze(&text).diagnostics, [], "{text}");
    }
}

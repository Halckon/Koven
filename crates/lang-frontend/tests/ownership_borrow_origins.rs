//! 普通借用实际来源与 owned 交付拒绝的 MemoryDocument/Rooted Unit 证据。
use lang_frontend::{
    lexer::lex,
    name_resolution::{
        CompilationUnitNames, SourceUnitInput, index_compilation_unit,
        resolve_compilation_unit_names,
    },
    ownership_checking::{
        CompilationUnitOwnership, check_compilation_unit_ownership,
        kernel_projection::{Projection, project_function},
    },
    parser::{SyntaxAst, parse_file},
    source::SourceMap,
    type_checking::{CompilationUnitTypes, check_compilation_unit_types, standard_environments},
};
use lang_frontend_kernel::{Failure, input::Span};

fn checked(text: &str) -> [CompilationUnitOwnership; 2] {
    checked_with(text, |_, _, _| ()).map(|(_, owned)| owned)
}

fn checked_with<T>(
    text: &str,
    project: impl Fn(&SyntaxAst, &CompilationUnitNames, &CompilationUnitTypes) -> T,
) -> [(T, CompilationUnitOwnership); 2] {
    let mut sources = SourceMap::new();
    let source = sources.add_source("borrow_origins.ko", text).unwrap();
    let file = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
    assert!(file.diagnostics().is_empty(), "{:?}", file.diagnostics());
    let (environment, types) = standard_environments();
    [false, true].map(|rooted| {
        let inputs = [if rooted {
            SourceUnitInput::new("root", "borrow_origins.ko", source, &file)
        } else {
            SourceUnitInput::memory_document(source, &file)
        }];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let [indexed] = index.source_units() else {
            panic!("one original source")
        };
        assert_eq!(indexed.source_id(), source);
        match (rooted, indexed.key()) {
            (false, lang_frontend::name_resolution::SourceUnitKey::MemoryDocument) => {}
            (
                true,
                lang_frontend::name_resolution::SourceUnitKey::Rooted { root, logical_path },
            ) => {
                assert_eq!(root.as_str(), "root");
                assert_eq!(logical_path.as_str(), "borrow_origins.ko");
            }
            _ => panic!("requested entry identity"),
        }
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        let typed = typed.validate().unwrap();
        let projected = project(file.ast(), names.names(), typed.types());
        let owned =
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
        (projected, owned)
    })
}

fn shadow(text: &str) -> [(Result<Projection, String>, CompilationUnitOwnership); 2] {
    checked_with(text, |ast, names, typed| {
        let bad = names
            .index()
            .declarations()
            .iter()
            .find(|d| d.name() == "bad")
            .unwrap();
        project_function(text, ast, names, typed, bad)
    })
}

fn assert_locations(diagnostic: &lang_frontend::diagnostic::Diagnostic, span: Span, origin: Span) {
    use lang_frontend::diagnostic::DiagnosticDetail;
    let primary = diagnostic.primary_span();
    assert_eq!((primary.start(), primary.end()), (span.start, span.end));
    assert!(diagnostic.details().iter().any(|detail| {
        let DiagnosticDetail::Label(label) = detail else {
            return false;
        };
        label.span().source_id() == primary.source_id()
            && (label.span().start(), label.span().end()) == (origin.start, origin.end)
    }));
}

fn assert_local_rejection(text: &str, expression: &str) {
    let declared = text.find("a: Box1").unwrap();
    let start = text.rfind(expression).unwrap();
    let span = Span {
        start,
        end: start + expression.len(),
    };
    let conflict = Span {
        start: declared,
        end: declared + 1,
    };
    for (projection, owned) in shadow(text) {
        let [diagnostic] = owned.diagnostics() else {
            panic!("unexpected diagnostics: {:?}", owned.diagnostics());
        };
        assert_eq!(diagnostic.code().to_string(), "L0162");
        assert_locations(diagnostic, span, conflict);
        assert!(owned.borrow_return_origins().is_empty());
        let projection = projection.unwrap();
        assert!(projection.single().is_err(), "单图不可丢失可达的来源拒绝");
        assert_eq!(
            projection.check(),
            Err(Failure::Reject {
                code: "L0162",
                local: 1,
                span,
                conflict: Some(conflict),
            })
        );
    }
}

const PREFIX: &str = "class Box1(val v: String)\n\
    class Wrap(val inner: Box1)\n\
    fun pred(value: Int): Boolean = true\n\
    fun pick(aux: Box1, source: Box1): borrow String from source = source.v\n\
    fun copyOf(x: Box1): Box1 = Box1(\"z\")\n\
    fun takeWrap(own x: Wrap): Box1 = Box1(\"z\")\n\
    fun take(own x: Box1) {}\n";

#[test]
fn shadow_rejects_an_owned_local_at_the_complete_return_and_declared_parameter() {
    assert_local_rejection(
        include_str!("../../../conformance/probes/z23_neg_borrow_escape.ko"),
        "b.v",
    );
    assert_local_rejection(
        &format!(
            "{PREFIX}fun bad(a: Box1, flag: Boolean): borrow String from a {{ val b = Box1(\"x\"); if (flag) {{ return b.v }}; return a.v }}"
        ),
        "b.v",
    );
    for (declaration, expression) in [
        (r#"val a = Box1("x")"#, "(a.v)"),
        (r#"var b = (Box1("x"))"#, "(pick(source = b, aux = a))"),
        (r#"val b = Wrap(Box1("x"))"#, "((b).inner).v"),
    ] {
        let text = format!(
            "{PREFIX}fun bad(a: Box1): borrow String from a {{ {declaration}; return {expression} }}"
        );
        assert_local_rejection(&text, expression);
    }
}

#[test]
fn shadow_local_respects_actual_source_reachability_and_read_priority() {
    for body in ["return pick(source = a, aux = b)", "return a.v; return b.v"] {
        let text = format!(
            "{PREFIX}fun bad(a: Box1): borrow String from a {{ val b = Box1(\"x\"); {body} }}"
        );
        for (projection, owned) in shadow(&text) {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert_eq!(projection.unwrap().check(), Ok(()), "{body}");
        }
    }
    for (setup, expression) in [
        ("take(b)", "b.v"),
        ("take(b)", "pick(source = b, aux = a)"),
        ("take(b)", "pick(source = (b), aux = a)"),
        ("take(b)", "(b).v"),
        (
            r#"val w = Wrap(Box1("x")); takeWrap(w)"#,
            "pick(source = w.inner, aux = copyOf(w.inner))",
        ),
        ("take(b)", "pick(source = (b), aux = copyOf(b))"),
        ("take(c)", "pick(source = b, aux = (c))"),
        ("take(b)", "pick(source = c, aux = (b))"),
        ("take(b)", "pick(source = a, aux = (b))"),
    ] {
        let text = format!(
            "{PREFIX}fun bad(a: Box1, own c: Box1): borrow String from a {{ val b = Box1(\"x\"); {setup}; return {expression} }}"
        );
        for (projection, owned) in shadow(&text) {
            let verdict = projection.unwrap().check();
            let Err(Failure::Reject {
                code: "LOAN_UNAVAILABLE",
                span,
                ..
            }) = verdict
            else {
                panic!("应先拒绝读取已移出的局部 {expression}: {verdict:?}");
            };
            let primary = owned
                .diagnostics()
                .iter()
                .find(|d| d.code().to_string() == "L0131")
                .unwrap()
                .primary_span();
            assert_eq!(
                (span.start, span.end),
                (primary.start(), primary.end()),
                "{expression}: {verdict:?}"
            );
        }
    }
}

#[test]
fn shadow_nested_move_keeps_the_complete_reserved_argument_as_its_conflict() {
    let text = format!(
        "{PREFIX}fun bad(a: Box1): borrow String from a {{ val w = Wrap(Box1(\"x\")); return pick(source = w.inner, aux = takeWrap(w)) }}"
    );
    for (projection, owned) in shadow(&text) {
        let verdict = projection.unwrap().check();
        let Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            span,
            conflict: Some(origin),
            ..
        }) = verdict
        else {
            panic!("{verdict:?}, {:?}", owned.diagnostics());
        };
        assert_eq!(&text[origin.start..origin.end], "w.inner");
        let diagnostic = owned
            .diagnostics()
            .iter()
            .find(|d| d.code().to_string() == "L0135")
            .unwrap();
        assert_locations(diagnostic, span, origin);
    }
}

#[test]
fn shadow_local_requires_proven_control_flow_before_rejecting_a_return() {
    for body in [
        "if (flag && pred(return a.v)) { return b.v }; return a.v",
        "when (flag) { true -> { return a.v }; false -> { return a.v } }; return b.v",
    ] {
        let text = format!(
            "{PREFIX}fun bad(a: Box1, flag: Boolean): borrow String from a {{ val b = Box1(\"x\"); {body} }}"
        );
        for (projection, owned) in shadow(&text) {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert_eq!(
                projection.err().as_deref(),
                Some("general: borrowed result without a proven source"),
                "{body}"
            );
        }
    }
    // 穷尽后的 else 不进入投影，余下路径均来自声明的形参。
    let text = format!(
        "{PREFIX}fun bad(a: Box1, flag: Boolean): borrow String from a {{ val b = Box1(\"x\"); \
        when (flag) {{ true -> {{}}; false -> {{}}; else -> {{ return b.v }} }}; return a.v }}"
    );
    for (projection, owned) in shadow(&text) {
        assert!(owned.diagnostics().is_empty());
        assert_eq!(projection.unwrap().check(), Ok(()));
    }
}

#[test]
fn a_closed_capture_cannot_be_reused_on_a_conservative_when_edge() {
    // 嵌套 when 的类型事实结束了持有，但普通控制流可能保留一个语法出口。
    // 该出口不能借用已关闭的捕获，也不能删掉同形状的其他普通访问。
    for control in [
        "when (flag) { (when { true -> { return a.n }; else -> false }) -> { g() } }",
        "when (when { true -> { return a.n }; else -> false }) { true -> { g() } }",
    ] {
        let text = format!(
            "class R(val n: Int)\nfun take(own x: R) {{}}\n\
             fun bad(a: R, own c: R, flag: Boolean): borrow Int from a {{ \
             val g = {{ c.n }}; take(c); {control}; return a.n }}"
        );
        for (projection, owned) in shadow(&text) {
            assert!(owned.diagnostics().is_empty());
            assert_eq!(
                projection.err().as_deref(),
                Some("general: reachable use after closure hold ended")
            );
        }
    }
}

#[test]
fn shadow_local_return_does_not_treat_element_or_size_arguments_as_stable_fields() {
    for (function, codes) in [
        (
            "fun takeList(own xs: List<Box1>) {}\n\
          fun bad(a: Box1, own xs: List<Box1>): borrow String from a { val b = Box1(\"x\"); takeList(xs); return pick(source = b, aux = xs[0]) }",
            &["L0162", "L0131"][..],
        ),
        (
            "fun pickSize(n: Int, own x: List<Int>, source: Box1): borrow String from source = source.v\n\
          fun bad(a: Box1, own xs: List<Int>): borrow String from a { val b = Box1(\"x\"); return pickSize(xs.size, xs, b) }",
            &["L0162"][..],
        ),
    ] {
        for (projection, owned) in shadow(&format!("{PREFIX}{function}")) {
            let actual: Vec<_> = owned
                .diagnostics()
                .iter()
                .map(|d| d.code().to_string())
                .collect();
            assert_eq!(actual, codes, "{function}");
            assert_eq!(
                projection.err().as_deref(),
                Some("general: borrowed result without a proven source"),
                "{function}"
            );
        }
    }
    // 保留原有的形参转发范围。
    let text = format!(
        "{PREFIX}fun bad(a: Box1, xs: List<Box1>): borrow String from a = pick(source = a, aux = xs[0])"
    );
    for (projection, owned) in shadow(&text) {
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert_eq!(projection.unwrap().check(), Ok(()));
    }
}

#[test]
fn shadow_unproven_aliases_and_untracked_locals_stay_outside_the_comparison() {
    for function in [
        "fun bad(a: Box1): borrow String from a { borrow val b = a; return b.v }",
        "fun bad(a: Box1): borrow String from a { borrow val b = pick(a, a); return b }",
        "fun bad(a: Box1): borrow String from a { borrow val b = a; return pick(a, b) }",
        "fun bad(a: Box1, xs: List<Box1>): borrow String from a { borrow val b = xs[0]; return b.v }",
        "fun bad(a: Box1): borrow String from a { val b = a; return b.v }",
        "fun bad(a: Int): borrow String from a { val b = Box1(\"x\"); return b.v }",
        "fun bad(a: Box1): borrow Int from a { val b = 1; return b }",
        "class R(val n: Int)\nfun view(x: Int?, own y: R, z: R): borrow Int from z = z.n\nfun bad(a: R, own c: R): borrow Int from a { val b = R(1); return view(c.n, c, b) }",
    ] {
        for (projection, _) in shadow(&format!("{PREFIX}{function}")) {
            assert_eq!(
                projection.err().as_deref(),
                Some("general: borrowed result without a proven source"),
                "{function}"
            );
        }
    }
}

#[test]
fn direct_projected_nullable_and_named_wrapper_returns_publish_actual_origins() {
    for (text, count) in [
        ("fun <T> view(source: T): borrow T from source = source", 1),
        (
            "fun view(source: String): borrow String from source = source",
            1,
        ),
        (
            "fun view(source: String?): borrow String? from source = source",
            1,
        ),
        (
            "class Record(val text: String)\nfun view(source: Record): borrow String from source = source.text",
            1,
        ),
        (
            "fun view(aux: Int, source: String): borrow String from source = source\nfun wrap(source: String): borrow String from source = view(source = source, aux = 0)",
            2,
        ),
    ] {
        for unit in checked(text) {
            assert!(
                unit.diagnostics().is_empty(),
                "{text}: {:?}",
                unit.diagnostics()
            );
            assert_eq!(unit.borrow_return_origins().len(), count);
            assert!(unit.deferred().is_empty());
        }
    }
}

#[test]
fn unproved_caller_bodyless_and_conditional_paths_remain_closed() {
    for text in [
        "fun view(source: String): borrow String from source = source\nfun run(source: String) { view(source) }",
        "fun view(source: String): borrow String from source",
        "fun view(source: String, flag: Boolean): borrow String from source = if (flag) { source } else { source }",
    ] {
        for unit in checked(text) {
            assert!(
                unit.diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == "L0164"),
                "{text}: {:?}",
                unit.diagnostics()
            );
            assert!(unit.borrow_return_origins().is_empty());
            assert!(unit.drops().is_empty());
        }
    }
}

#[test]
fn foreign_local_temporary_and_wrong_wrapper_sources_are_rejected_atomically() {
    for text in [
        "fun view(source: String, other: String): borrow String from source = other",
        "fun view(source: String): borrow String from source = \"temporary\"",
        "fun view(source: String): borrow String from source { val local = \"local\"; return local }",
        "fun view(aux: String, source: String): borrow String from source = source\nfun wrap(source: String, other: String): borrow String from source = view(source = other, aux = source)",
        "fun view(source: String): borrow String from source = source\nfun wrap(source: String): borrow String from source = view(\"temporary\")",
    ] {
        for unit in checked(text) {
            assert!(
                unit.diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == "L0162"),
                "{text}: {:?}",
                unit.diagnostics()
            );
            assert!(unit.borrow_return_origins().is_empty());
        }
    }
}

#[test]
fn owned_binding_return_and_argument_reject_borrow_results_even_when_copyable() {
    for body in [
        "fun run(source: Int) { val item = view(source); observe(item) }",
        "fun run(source: Int): Int = view(source)",
        "fun run(source: Int) { observe(view(source)) }",
    ] {
        let text = format!(
            "fun view(source: Int): borrow Int from source = source\nfun observe(own item: Int) {{}}\n{body}"
        );
        for unit in checked(&text) {
            assert!(
                unit.diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == "L0163"),
                "{body}: {:?}",
                unit.diagnostics()
            );
            assert!(unit.borrow_return_origins().is_empty());
        }
    }
}

#[test]
fn source_and_owned_delivery_diagnostics_preserve_real_primary_and_origin_labels() {
    use lang_frontend::diagnostic::DiagnosticDetail;
    for (text, code, primary, label) in [
        (
            "fun view(source: String, other: String): borrow String from source = other",
            "L0162",
            "other",
            "source",
        ),
        (
            "fun view(source: Int): borrow Int from source = source\nfun observe(own item: Int) {}\nfun run(source: Int) { observe(view(source)) }",
            "L0163",
            "view(source)",
            "borrow",
        ),
    ] {
        for unit in checked(text) {
            {
                let diagnostics = unit.diagnostics();
                let diagnostic = diagnostics
                    .iter()
                    .find(|d| d.code().to_string() == code)
                    .unwrap();
                let span = diagnostic.primary_span();
                assert_eq!(&text[span.start()..span.end()], primary);
                assert!(
                    diagnostic.details().iter().any(|detail| {
                        let DiagnosticDetail::Label(detail) = detail else {
                            return false;
                        };
                        let span = detail.span();
                        &text[span.start()..span.end()] == label
                    }),
                    "{diagnostic:?}"
                );
            }
        }
    }
}

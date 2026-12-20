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

#[path = "ownership_borrow_origins/indexed_fields.rs"]
mod indexed_fields;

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
    assert_rejected_origin(text, expression, 1);
}

fn assert_rejected_origin(text: &str, expression: &str, local: usize) {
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
                local,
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
fn shadow_owned_call_results_are_independent_even_when_arguments_alias_the_source() {
    for (initializer, expression) in [
        ("copyOf(a)", "(b.v)"),
        ("copyOf(copyOf(a))", "b.v"),
        ("(copyOf(x = a))", "pick(source = b, aux = a)"),
        ("both(n = 1, y = a, x = a)", "b.v"),
    ] {
        let text = format!(
            "{PREFIX}fun both(x: Box1, n: Int, y: Box1): Box1 = copyOf(x)\n\
             fun bad(a: Box1): borrow String from a {{ val b = {initializer}; return {expression} }}"
        );
        assert_local_rejection(&text, expression);
    }
}

#[test]
fn shadow_borrowed_calls_cannot_establish_local_ownership() {
    let text = format!(
        "{PREFIX}fun bad(a: Box1): borrow String from a {{ val b = pick(a, a); return b }}"
    );
    for (projection, owned) in shadow(&text) {
        assert!(
            owned
                .diagnostics()
                .iter()
                .any(|d| d.code().to_string() == "L0163")
        );
        assert_eq!(
            projection.err().as_deref(),
            Some("general: borrowed call result outside a proven return")
        );
    }
}

#[test]
fn shadow_plain_string_storage_cannot_supply_a_parameter_borrow() {
    for initializer in [r#""""#, r#"("文本")"#] {
        let text = format!(
            "{PREFIX}fun bad(a: Box1): borrow String from a {{ val b = {initializer}; return (b) }}"
        );
        assert_local_rejection(&text, "(b)");
    }
}

#[test]
fn shadow_local_respects_actual_source_reachability_and_read_priority() {
    for body in [
        "return pick(source = a, aux = b)",
        "val d = copyOf(a); return pick(aux = d, source = a)",
        "return a.v; return b.v",
    ] {
        let text = format!(
            "{PREFIX}fun bad(a: Box1): borrow String from a {{ val b = Box1(\"x\"); {body} }}"
        );
        for (projection, owned) in shadow(&text) {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert_eq!(projection.unwrap().check(), Ok(()), "{body}");
        }
    }
    for (setup, expression) in [
        ("val d = copyOf(a); take(d)", "d.v"),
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
fn shadow_indexed_auxiliary_keeps_the_selected_borrow_source() {
    for (container, expression) in [
        ("List", "pick(source = b, aux = xs[0])"),
        ("MutableList", "(pick(aux = ((xs)[(0)]), source = (b)))"),
        ("Array", "pick(xs[i], b)"),
    ] {
        let text = format!(
            "{PREFIX}fun bad(a: Box1, xs: {container}<Box1>, i: Int): borrow String from a {{ val b = copyOf(a); return {expression} }}"
        );
        assert_rejected_origin(&text, expression, 2);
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
fn shadow_indexed_return_checks_moved_operands_in_source_order_before_the_origin() {
    for (setup, expression, moved) in [
        (
            r#"val b = Box1("x")"#,
            "pick(source = b, aux = xs[0])",
            "xs",
        ),
        ("val b = copyOf(a); take(b)", "pick((xs)[0], b)", "xs"),
        (
            "val b = copyOf(a); take(b)",
            "pick(source = (b), aux = xs[0])",
            "b",
        ),
    ] {
        let text = format!(
            "{PREFIX}fun takeList(own xs: List<Box1>) {{}}\n\
             fun bad(a: Box1, own xs: List<Box1>): borrow String from a {{ {setup}; takeList(xs); return {expression} }}"
        );
        for (projection, owned) in shadow(&text) {
            let codes: Vec<_> = owned
                .diagnostics()
                .iter()
                .map(|d| d.code().to_string())
                .collect();
            if setup.contains("take(b)") {
                assert_eq!(codes, ["L0162", "L0131", "L0131"]);
            } else {
                assert_eq!(codes, ["L0162", "L0131"]);
            }
            let first = owned.diagnostics()[1].primary_span();
            assert_eq!(&text[first.start()..first.end()], moved);
            let verdict = projection.unwrap().check();
            let Err(Failure::Reject {
                code: "LOAN_UNAVAILABLE",
                span,
                ..
            }) = verdict
            else {
                panic!("{expression}: {verdict:?}");
            };
            assert_eq!((span.start, span.end), (first.start(), first.end()));
        }
    }
}

#[test]
fn shadow_indexed_return_preserves_only_the_existing_constructor_fallbacks() {
    // 借用别名和按值复制都没有独立的元素借用。仅保留原有构造初值的来源证明。
    for (parameter, setup, expression) in [
        ("List<Box1>", "borrow val y = xs; ", "pick(y[0], b)"),
        ("List<Int>", "", "copyAux(xs[0], b)"),
    ] {
        let text = format!(
            "{PREFIX}fun copyAux(own aux: Int, source: Box1): borrow String from source = source.v\n\
             fun bad(a: Box1, xs: {parameter}): borrow String from a {{ val b = Box1(\"x\"); {setup}return {expression} }}"
        );
        assert_rejected_origin(&text, expression, 2);
        for (projection, _) in shadow(&text.replace("Box1(\"x\")", "copyOf(a)")) {
            assert_eq!(
                projection.err().as_deref(),
                Some("general: borrowed result without a proven source"),
                "{expression}"
            );
        }
    }
}

#[test]
fn shadow_indexed_return_requires_a_direct_unconverted_shared_auxiliary() {
    for function in [
        "fun bad(a: Box1, flag: Boolean, xs: List<Box1>): borrow String from a { borrow val y = xs; val b = copyOf(a); if (flag) { return pick(y[0], a) }; return b.v }",
        "fun bad(a: Box1, xs: List<Box1>): borrow String from a = pick(aux = a, source = xs[0])",
        "fun next(): Int = 0\nfun bad(a: Box1, xs: List<Box1>): borrow String from a { val b = copyOf(a); return pick(xs[next()], b) }",
        "fun bad(a: Box1, xs: List<List<Box1>>): borrow String from a { val b = copyOf(a); return pick(xs[0][0], b) }",
        "fun bad(a: Box1, xs: List<Box1>): borrow String from a { val b = Box1(\"x\"); return pick(copyOf(xs[0]), b) }",
        "fun bad(a: Box1, xs: List<Box1>): borrow String from a { val b = copyOf(a); borrow val y = pick(xs[0], a); return b.v }",
        "fun bump(inout aux: Box1, s: Box1): borrow String from s = s.v\nfun bad(a: Box1, inout xs: MutableList<Box1>): borrow String from a { val b = copyOf(a); return bump(&xs[0], b) }",
        "fun nullable(aux: Box1?, s: Box1): borrow String from s = s.v\nfun bad(a: Box1, xs: List<Box1>): borrow String from a { val b = copyOf(a); return nullable(xs[0], b) }",
        "fun ownAux(own aux: Box1, s: Box1): borrow String from s = s.v\nfun bad(a: Box1, xs: List<Box1>): borrow String from a { val b = copyOf(a); return ownAux(xs[0], b) }",
        "fun pickSize(n: Int, own x: List<Int>, source: Box1): borrow String from source = source.v\n\
         fun bad(a: Box1, own xs: List<Int>): borrow String from a { val b = Box1(\"x\"); return pickSize(xs.size, xs, b) }",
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
fn shadow_indexed_return_requires_precise_member_receiver_reads() {
    let methods = "class Box1(val v: String) { fun read(): Int = 1 }\n\
        fun pick(aux: Box1, source: Box1): borrow String from source = source.v\n\
        fun copyOf(x: Box1): Box1 = Box1(\"z\")\n\
        fun takeList(own xs: List<Box1>) {}\nfun take(own x: Box1) {}\n\
        fun takeString(own z: String) {}\nfun takeMaybe(own z: List<Box1>?) {}\n\
        fun takeMap(own z: Map<Int, Int>) {}\n";
    for (prefix, parameters, setup, first, comparable) in [
        (
            methods,
            "own z: String",
            "takeString(z); z.length; val b = copyOf(a)",
            "z",
            false,
        ),
        (
            methods,
            "own z: List<Box1>?",
            "takeMaybe(z); z?.size; val b = copyOf(a)",
            "z",
            false,
        ),
        (
            methods,
            "own c: Box1",
            "take(c); c::read; val b = copyOf(a)",
            "c",
            false,
        ),
        (
            methods,
            "own c: Box1",
            "take(c); val m = (c)::read; val b = copyOf(a)",
            "c",
            false,
        ),
        (
            methods,
            "own c: Box1",
            "take(c); ((c)); val b = copyOf(a)",
            "c",
            true,
        ),
        (
            methods,
            "own z: Map<Int, Int>",
            "takeMap(z); z.size; val b = copyOf(a)",
            "z",
            true,
        ),
        (
            methods,
            "own c: Box1",
            "takeList(xs); xs.size; val b = copyOf(a)",
            "xs",
            true,
        ),
        (
            PREFIX,
            "own w: Wrap",
            "takeWrap(w); val b = copyOf((w).inner)",
            "inner",
            false,
        ),
        (
            PREFIX,
            "own w: Wrap",
            "takeWrap(w); (w).inner; val b = copyOf(a)",
            "inner",
            false,
        ),
        (
            PREFIX,
            "own w: Wrap",
            "takeWrap(w); val b = copyOf((w.inner))",
            "inner",
            true,
        ),
        (
            methods,
            "own c: Box1",
            "val b = copyOf(a); takeList(xs); xs[0].read()",
            "xs",
            false,
        ),
        (
            methods,
            "own c: Box1",
            "val b = copyOf(a); take(c); (c).read()",
            "c",
            false,
        ),
        (
            methods,
            "own c: Box1",
            "val b = copyOf(a); take(c); c.read()",
            "c",
            true,
        ),
    ] {
        let text = format!(
            "{prefix}fun bad(a: Box1, own xs: List<Box1>, {parameters}): borrow String from a {{ {setup}; return pick(xs[0], b) }}"
        );
        for (projection, owned) in shadow(&text) {
            let diagnostic = &owned.diagnostics()[0];
            assert_eq!(diagnostic.code().to_string(), "L0131");
            let primary = diagnostic.primary_span();
            assert_eq!(&text[primary.start()..primary.end()], first);
            if comparable {
                let verdict = projection.unwrap().check();
                let Err(Failure::Reject {
                    code: "LOAN_UNAVAILABLE",
                    span,
                    ..
                }) = verdict
                else {
                    panic!("{setup}: {verdict:?}");
                };
                assert_eq!((span.start, span.end), (primary.start(), primary.end()));
            } else {
                assert_eq!(
                    projection.err().as_deref(),
                    Some("general: borrowed result without a proven source"),
                    "{setup}"
                );
            }
        }
    }
}

#[test]
fn shadow_indexed_return_does_not_hide_a_borrowed_fields_conflict_on_value_delivery() {
    use lang_frontend::diagnostic::DiagnosticDetail;

    let pick = "pick(xs[0], b)";
    let named = "pick(source = (b), aux = xs[0])";
    for (callee, args, borrowed, result) in [
        ("x: Box1, own y: Box1", "w.inner, w.inner", "w.inner", pick),
        (
            "own y: Box1, x: Box1",
            "x=(w.inner), y=(w).inner",
            "(w.inner)",
            named,
        ),
        (
            "x: Box1, z: Box1, own y: Box1",
            "((w).inner), w.inner, (w.inner)",
            "((w).inner)",
            pick,
        ),
    ] {
        let text = format!(
            "{PREFIX}fun left({callee}): Box1 = Box1(\"v\")\n\
             fun bad(a: Box1, xs: List<Box1>, own w: Wrap): borrow String from a {{ \
             val b = left({args}); return {result} }}"
        );
        let at = |start, len| Span {
            start,
            end: start + len,
        };
        let field = at(text.rfind("inner").unwrap(), "inner".len());
        let loan = at(text.find(borrowed).unwrap(), borrowed.len());
        let returned = at(text.rfind(result).unwrap(), result.len());
        let source = at(text.find("a: Box1").unwrap(), 1);
        for (projection, owned) in shadow(&text) {
            let [first, origin] = owned.diagnostics() else {
                panic!("{:?}", owned.diagnostics());
            };
            assert_eq!(first.code().to_string(), "L0135");
            assert_locations(first, field, loan);
            let Some(DiagnosticDetail::Label(label)) = first.details().first() else {
                panic!("缺少首个冲突借用来源 {first:?}");
            };
            assert_eq!(label.message(), "conflicting loan starts here");
            assert_eq!(
                (label.span().start(), label.span().end()),
                (loan.start, loan.end)
            );
            assert_eq!(origin.code().to_string(), "L0162");
            assert_locations(origin, returned, source);
            let projection = projection.unwrap();
            assert!(projection.single().is_err(), "不能丢弃来源错误");
            assert_eq!(
                projection.check(),
                Err(Failure::Reject {
                    code: "LOAN_CONFLICT",
                    local: 2,
                    span: field,
                    conflict: Some(loan),
                })
            );
        }
    }
}

#[test]
fn shadow_indexed_return_keeps_unproven_initializer_holds_out_of_scope() {
    for setup in [
        "val b = make(xs, consumeList(xs))",
        "val hold = { xs.size }; val b = consumeList(xs); hold()",
    ] {
        let text = format!(
            "{PREFIX}fun consumeList(own x: List<Box1>): Box1 = Box1(\"x\")\n\
             fun make(x: List<Box1>, y: Box1): Box1 = Box1(\"y\")\n\
             fun bad(a: Box1, xs: List<Box1>): borrow String from a {{ {setup}; return pick(xs[0], b) }}"
        );
        for (projection, owned) in shadow(&text) {
            let first = &owned.diagnostics()[0];
            assert_eq!(first.code().to_string(), "L0133");
            let span = first.primary_span();
            assert_eq!(&text[span.start()..span.end()], "xs");
            assert_eq!(
                projection.err().as_deref(),
                Some("general: borrowed result without a proven source"),
                "{setup}"
            );
        }
    }
}

#[test]
fn shadow_indexed_return_does_not_mask_moved_or_borrowed_roots_with_a_conflict() {
    let probe = "fun probe(source: Box1, aux: Box1, own x: List<Box1>, keep: List<Box1>): borrow String from source = source.v";
    for (declaration, body, codes) in [
        (
            probe,
            "own xs: List<Box1>): borrow String from a { val b = copyOf(a); take(b); borrow val live = xs; return probe(b, xs[0], xs, live) }",
            &["L0162", "L0131", "L0135"][..],
        ),
        (
            probe,
            "xs: List<Box1>): borrow String from a { val b = copyOf(a); borrow val live = xs; return probe(b, xs[0], xs, live) }",
            &["L0162", "L0133"][..],
        ),
        (
            "fun consumeList(own x: List<Box1>): Box1 = Box1(\"x\")\nfun probe(source: Box1, aux: Box1, extra: Box1): borrow String from source = source.v",
            "xs: List<Box1>): borrow String from a { val b = copyOf(a); return probe(b, xs[0], consumeList(xs)) }",
            &["L0162", "L0133"][..],
        ),
    ] {
        let text = format!("{PREFIX}{declaration}\nfun bad(a: Box1, {body}");
        for (projection, owned) in shadow(&text) {
            let actual: Vec<_> = owned
                .diagnostics()
                .iter()
                .map(|d| d.code().to_string())
                .collect();
            assert_eq!(actual, codes);
            let first = owned.diagnostics()[1].primary_span();
            assert_eq!(
                &text[first.start()..first.end()],
                if codes[1] == "L0131" { "b" } else { "xs" }
            );
            assert_eq!(
                projection.err().as_deref(),
                Some("general: borrowed result without a proven source"),
                "{body}"
            );
        }
    }
}

#[test]
fn shadow_initializer_keeps_the_first_moved_argument_before_an_inner_call() {
    for (initializer, comparable) in [("make(c, copyOf(d))", true), ("copyOf((c))", false)] {
        let text = format!(
            "{PREFIX}fun make(x: Box1, y: Box1): Box1 = copyOf(x)\n\
             fun bad(a: Box1, own c: Box1, own d: Box1): borrow String from a {{ take(c); take(d); val b = {initializer}; return b.v }}"
        );
        for (projection, owned) in shadow(&text) {
            let first = owned
                .diagnostics()
                .iter()
                .find(|d| d.code().to_string() == "L0131")
                .unwrap()
                .primary_span();
            assert_eq!(&text[first.start()..first.end()], "c");
            if !comparable {
                assert_eq!(
                    projection.err().as_deref(),
                    Some("general: borrowed result without a proven source")
                );
                continue;
            }
            let verdict = projection.unwrap().check();
            let Err(Failure::Reject {
                code: "LOAN_UNAVAILABLE",
                span,
                ..
            }) = verdict
            else {
                panic!("{verdict:?}");
            };
            assert_eq!((span.start, span.end), (first.start(), first.end()));
        }
    }
}

fn assert_unproven_initializer(text: &str) {
    for (projection, owned) in shadow(text) {
        let [diagnostic] = owned.diagnostics() else {
            panic!("unexpected diagnostics: {:?}", owned.diagnostics());
        };
        assert_eq!(diagnostic.code().to_string(), "L0162");
        let span = diagnostic.primary_span();
        assert_eq!(&text[span.start()..span.end()], "b.v");
        assert_eq!(
            projection.err().as_deref(),
            Some("general: borrowed result without a proven source"),
            "{text}"
        );
    }
}

#[test]
fn shadow_implicit_field_conversions_cannot_extend_the_borrow_of_a_moved_owner() {
    for setup in [
        "val b = copyOf(make(c.n, c))",
        "val inner = make(c.n, c); val b = copyOf(inner)",
    ] {
        let text = format!(
            "{PREFIX}class R(val n: Int)\nfun make(n: Int?, own x: R): Box1 = Box1(\"x\")\n\
             fun bad(a: Box1, own c: R): borrow String from a {{ {setup}; return b.v }}"
        );
        assert_unproven_initializer(&text);
    }
}

#[test]
fn shadow_owned_initializers_do_not_extend_size_reads_through_a_later_move() {
    for setup in [
        "val b = make(xs.size, xs)",
        "val b = copyOf((make(xs.size, xs)))",
        "val b = make(n = (xs.size), x = xs)",
        "val inner = make(xs.size, xs); val b = copyOf(inner)",
        "val b = copyOf(a); make(xs.size, xs)",
    ] {
        let text = format!(
            "{PREFIX}fun make(n: Int, own x: List<Int>): Box1 = Box1(\"x\")\n\
             fun bad(a: Box1, own xs: List<Int>): borrow String from a {{ {setup}; return b.v }}"
        );
        assert_unproven_initializer(&text);
    }
}

#[test]
fn shadow_unproven_aliases_and_untracked_locals_stay_outside_the_comparison() {
    for function in [
        r#"fun bad(a: Box1): borrow String from a { val b = "${1}"; return b }"#,
        "fun bad(a: Box1, xs: List<Box1>): borrow String from a { val b = copyOf(xs[0]); return b.v }",
        "fun bad(a: Box1, make: (Box1) -> Box1): borrow String from a { val b = make(a); return b.v }",
        "class Factory { fun make(): Box1 = Box1(\"x\") }\nfun bad(a: Box1, f: Factory): borrow String from a { val b = f.make(); return b.v }",
        "fun bad(a: Box1): borrow Box1? from a { val b: Box1? = copyOf(a); return b }",
        "fun bad(a: Box1): borrow String? from a { val b: String? = \"x\"; return b }",
        "fun copyNullable(x: Box1?): Box1 = Box1(\"x\")\nfun bad(a: Box1): borrow String from a { val b = copyNullable(a); return b.v }",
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

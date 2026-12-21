//! SPEC-1093：不能因字段交付必定失败而漏掉此前的错误或最后一次嵌套访问。
use super::{PRE, call_graph, check_first, host, project, project_function};
use lang_frontend::diagnostic::DiagnosticDetail;
use lang_frontend_kernel::{
    Failure, graph,
    input::{Input, Mode, Op},
    ownership::{linear_diagnostics, unique_prior_move},
};

fn source(body: &str) -> String {
    format!(
        "{PRE}fun send(own a: Holder, own b: Res, n: Int) {{}}\n\
         fun put(inout a: Res, own b: Res, n: Int) {{}}\n\
         fun read(x: Res): Int = x.id\n\
         fun set(inout x: Res): Int = x.id\n\
         fun drain(own x: Res): Int = x.id\n\
         fun peek(h: Holder): Int = h.n\n\
         fun consume(own x: Holder): Int = 1\n\
         fun tap(inout x: Holder): Int = 1\n\
         fun named(own b: Res, n: Int, own a: Holder) {{}}\n\
         fun lead(x: Holder, own a: Holder, own b: Res, n: Int) {{}}\n\
         fun offset(x: Int, own a: Holder, own b: Res, n: Int) {{}}\n\
         fun take(own a: Holder, own b: Res, z: Res) {{}}\n\
         fun alias(r: Res): borrow Res from r = r\n\
         fun optional(x: Int?): Int = 1\n\
         fun gone(own h: Holder) {{}}\n\
         fun f(own h: Holder, own q: Holder) {{ {body} }}"
    )
}

fn check_accesses(input: &Input, source: &str, modes: [Mode; 3], selected: &str, span: &str) {
    let mut accesses = Vec::new();
    for step in &input.blocks[input.entry].statements {
        if let Op::CallUnit {
            callee, arguments, ..
        } = &step.op
        {
            for (param, arg) in input.callees[*callee].iter().zip(arguments) {
                accesses.push((param.mode, arg));
            }
        }
    }
    assert_eq!(
        accesses.iter().map(|(mode, _)| *mode).collect::<Vec<_>>(),
        modes
    );
    let end = accesses[2].1;
    assert_eq!(end.local, accesses[1].1.local);
    assert_eq!(&source[end.span.start..end.span.end], span);
    let name = end.name.unwrap_or(end.span);
    assert_eq!(&source[name.start..name.end], selected);
    let declaration = end.field.map(|place| place.field.span);
    assert_eq!(
        declaration.map(|s| &source[s.start..s.end]),
        (selected != "h").then_some(selected)
    );
    // 组合权限只适用于判定，不能成为资源清理或整根移出身份的证据。
    assert!(matches!(
        graph::validate(input.clone()),
        Err(Failure::Unsupported(_))
    ));
    assert!(matches!(
        unique_prior_move(input),
        Err(Failure::Unsupported(_))
    ));
}

#[test]
fn a_failed_field_delivery_keeps_the_last_access_and_every_prior_error() -> Result<(), String> {
    for (prefix, first_mode) in [("send(h", Mode::Own), ("put(&h.left", Mode::Inout)] {
        for field in ["h.left", "h.right"] {
            for (last, mode, selected, span) in [
                ("read(h.left)", Mode::Shared, "left", "h.left"),
                ("read(h.right)", Mode::Shared, "right", "h.right"),
                ("set(&h.left)", Mode::Inout, "left", "&"),
                ("set(&h.right)", Mode::Inout, "right", "&"),
                ("peek(h)", Mode::Shared, "h", "h"),
                ("drain(h.left)", Mode::Own, "left", "left"),
                // 括号不改变整根交付或独占的目标。共享借用仍以完整实参为来源。
                ("consume(h)", Mode::Own, "h", "h"),
                ("consume((h))", Mode::Own, "h", "h"),
                ("consume(((h)))", Mode::Own, "h", "h"),
                ("tap(&h)", Mode::Inout, "h", "&"),
                ("tap(&(h))", Mode::Inout, "h", "&"),
                ("tap(&((h)))", Mode::Inout, "h", "&"),
                ("peek(((h)))", Mode::Shared, "h", "((h))"),
                ("read((h.left))", Mode::Shared, "left", "(h.left)"),
            ] {
                let call = format!("{prefix}, {field}, {last})");
                let source = source(&call);
                call_graph::with_source(&source, |unit| {
                    let body = unit.function("f")?;
                    let facts = body.facts();
                    let projection = project_function(
                        &source,
                        facts.ast,
                        facts.names,
                        facts.typed,
                        body.declaration(),
                    )
                    .map_err(|reason| format!("{call}: {reason}"))?;
                    let input = projection.single()?;
                    check_accesses(
                        input,
                        &source,
                        [first_mode, Mode::Own, mode],
                        selected,
                        span,
                    );
                    let errors = linear_diagnostics(input).map_err(|e| format!("{call}: {e:?}"))?;
                    let owned = unit.observe()?;
                    let diagnostics = owned.diagnostics();
                    assert!(!errors.is_empty(), "{call}");
                    assert_eq!(errors.len(), diagnostics.len(), "{call}");
                    for (actual, expected) in errors.iter().zip(diagnostics) {
                        assert_eq!(actual.span, host::bytes(expected.primary_span()), "{call}");
                        let (code, origin) = match actual.code {
                            "LOAN_UNAVAILABLE" | "MOVE_UNAVAILABLE" => ("L0131", actual.prior_move),
                            "LOAN_CONFLICT" => ("L0135", actual.conflict),
                            "MOVE_COMPONENT" => ("L0132", None),
                            "LOAN_IMMUTABLE" => ("L0134", None),
                            _ => panic!("{call}: {actual:?}"),
                        };
                        assert_eq!(code, expected.code().to_string(), "{call}");
                        if matches!(code, "L0131" | "L0135") {
                            let Some(DiagnosticDetail::Label(label)) = expected.details().first()
                            else {
                                panic!("{call}: {expected:?}");
                            };
                            let role = if code == "L0131" {
                                "value was moved here"
                            } else {
                                "conflicting loan starts here"
                            };
                            assert_eq!(label.message(), role, "{call}");
                            assert_eq!(origin, Some(host::bytes(label.span())), "{call}");
                        }
                    }
                    let first = errors[0];
                    assert_eq!(
                        projection.check(),
                        Err(Failure::Reject {
                            code: first.code,
                            local: first.local,
                            span: first.span,
                            conflict: first.conflict,
                        }),
                        "{call}"
                    );
                    Ok(())
                })?;
            }
        }
    }
    Ok(())
}

#[test]
fn source_order_and_the_earliest_unavailable_root_take_precedence() -> Result<(), String> {
    for (body, expected) in [
        (
            "named(a=h, b=h.right, n=peek(h))",
            ("L0131", "MOVE_UNAVAILABLE"),
        ),
        (
            "gone(q); lead(q, h, h.left, peek(h))",
            ("L0131", "LOAN_UNAVAILABLE"),
        ),
        (
            "borrow val x = h.left; put(&h.left, h.right, peek(h)); read(x)",
            ("L0135", "LOAN_CONFLICT"),
        ),
        (
            "put(a = &(h).left, b = (h.left), n = read(x = (h).right))",
            ("L0135", "LOAN_CONFLICT"),
        ),
        (
            "send((h), (h).right, ((read(h.left))))",
            ("L0131", "MOVE_UNAVAILABLE"),
        ),
        (
            "gone(h); send(h, h.left, read(h.right))",
            ("L0131", "MOVE_UNAVAILABLE"),
        ),
        (
            "gone(h); put(&h.left, h.right, set(&h.left))",
            ("L0131", "LOAN_UNAVAILABLE"),
        ),
        (
            "put(&h.fixed, h.right, peek(h))",
            ("L0134", "LOAN_IMMUTABLE"),
        ),
    ] {
        check_first(&source(body), body, Some(expected))?;
    }
    Ok(())
}

#[test]
fn unrelated_moves_and_nontail_calls_do_not_admit_cross_call_aliases() {
    for body in [
        "offset(0, h, h.left, peek(h))",
        "take(h, h.left, alias(h.left))",
        "send(h, h.left, optional(h.n))",
        "send(h, q.left, read(h.left))",
        "put(&h.left, q.right, set(&h.left))",
        "put(a = &h.left, n = read(h.left), b = h.right)",
        "send(h, h.left, read(h.left) + peek(h))",
        "put(&h.left, h.right, if (true) { read(h.left) } else 0)",
    ] {
        assert_eq!(
            project(&source(body), "f").err().as_deref(),
            Some("general: operand touches a root reserved by the same call"),
            "{body}"
        );
    }
}

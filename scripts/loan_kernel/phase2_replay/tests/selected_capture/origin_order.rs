//! 合流后的首个冲突必须同时匹配实际操作和第一条正式诊断的借用来源。
use super::{
    REPEAT, ShadowOutcome, call_graph, compare, host, kernel_verdicts, project_function, unproven,
};
use lang_frontend::diagnostic::{Diagnostic, DiagnosticDetail};
use lang_frontend_kernel::Failure;

fn source(yes: &str, no: &str, reverse_declarations: bool) -> String {
    let original =
        "val onLeft: () -> Unit = { emit(a) }\n    val onRight: () -> Unit = { emit(b) }";
    let left = format!("val onLeft: () -> Unit = {{ {yes} }}");
    let right = format!("val onRight: () -> Unit = {{ {no} }}");
    let order = if reverse_declarations {
        [right, left]
    } else {
        [left, right]
    };
    let probe = REPEAT
        .replace(
            original,
            &format!("val c = Payload(\"third\")\n    {}", order.join("\n    ")),
        )
        .replace("val a =", "var a =")
        .replace("val b =", "var b =");
    format!(
        "fun take(own p: Payload) {{}}\nfun write(inout p: Payload) {{}}\nfun pair(own x: Payload, own y: Payload) {{}}\n{probe}"
    )
}

fn before_call(source: &str, access: &str) -> String {
    source.replace(
        "invoke(times, selected)",
        &format!("{access}\n    invoke(times, selected)"),
    )
}

/// 由源中的指定声明和第一次引用定位期望值。任何同码、同类型或同名的后续错误都不能替代。
fn conflict(
    input: &str,
    holder: &str,
    root: &str,
    access: &str,
    primary: &str,
) -> Result<(), String> {
    let declaration = input.find(holder).unwrap();
    let (start, len) = if holder == "borrow val held" {
        (declaration, "borrow".len())
    } else {
        let first = input[declaration..].lines().next().unwrap();
        (
            declaration + first.find(&format!("emit({root})")).unwrap() + "emit(".len(),
            root.len(),
        )
    };
    let site = input.find(access).unwrap() + access.rfind(primary).unwrap();
    call_graph::with_source(input, |unit| {
        let body = unit.function("probe")?;
        let f = body.facts();
        let projected = project_function(input, f.ast, f.names, f.typed, body.declaration())?;
        let verdict = projected.check();
        let owned = unit.observe()?;
        assert!(owned.deferred().is_empty());
        let first = owned
            .diagnostics()
            .first()
            .ok_or("missing formal conflict")?;
        let Some(DiagnosticDetail::Label(label)) = first.details().first() else {
            return Err("missing formal origin".into());
        };
        assert_eq!(first.code().to_string(), "L0135");
        assert_eq!(label.message(), "conflicting loan starts here");
        assert_eq!(first.primary_span().source_id(), f.ast.source_id());
        assert_eq!(label.span().source_id(), f.ast.source_id());
        assert_eq!(
            (first.primary_span().start(), first.primary_span().end()),
            (site, site + primary.len()),
            "{input}"
        );
        assert_eq!(
            (label.span().start(), label.span().end()),
            (start, start + len),
            "{input}"
        );
        let Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            span,
            conflict: Some(origin),
            ..
        }) = verdict
        else {
            panic!("unexpected verdict {verdict:?} for {input}");
        };
        assert_eq!(
            (span, origin),
            (host::bytes(first.primary_span()), host::bytes(label.span())),
            "{input}"
        );
        Ok(())
    })
}

#[test]
fn both_paths_reject_the_same_move_or_exclusive_access_in_either_declaration_order()
-> Result<(), String> {
    for (yes, no, roots) in [
        ("emit(a)", "emit(a)", &["a"][..]),
        ("emit(a); emit(b)", "emit(b); emit(c)", &["b"]),
        ("emit(a); emit(b)", "emit(b); emit(a)", &["a", "b"]),
    ] {
        for reverse in [true, false] {
            let original = source(yes, no, reverse);
            let swapped = original.replace("onLeft else onRight", "onRight else onLeft");
            for (text, holder) in [(&original, "val onLeft"), (&swapped, "val onRight")] {
                for &root in roots {
                    for (site, primary) in [
                        (format!("take({root})"), root),
                        (format!("write(&{root})"), "&"),
                    ] {
                        conflict(&before_call(text, &site), holder, root, &site, primary)?;
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn earlier_common_loans_precede_the_true_capture_and_later_ones_survive_return()
-> Result<(), String> {
    for reverse in [true, false] {
        let original = source("emit(a); emit(b)", "emit(b); emit(a)", reverse);
        let before_right = if reverse {
            "borrow val held"
        } else {
            "val onLeft"
        };
        for (before, expected) in [
            ("val onRight", before_right),
            ("val onLeft", "borrow val held"),
            ("val selected", "val onLeft"),
        ] {
            let input = original
                .replace(before, &format!("borrow val held = a\n    {before}"))
                .replace(
                    "invoke(times, selected)",
                    "invoke(times, selected)\n    emit(held)",
                );
            conflict(
                &before_call(&input, "take(a)"),
                expected,
                "a",
                "take(a)",
                "a",
            )?;
            let after = input.replace("emit(held)", "write(&a)\n    emit(held)");
            conflict(&after, "borrow val held", "a", "write(&a)", "&")?;
        }
    }
    Ok(())
}

#[test]
fn other_accesses_keep_their_own_diagnostics_and_lifetimes() -> Result<(), String> {
    let text = source("emit(a); emit(b)", "emit(b); emit(a)", true);
    let before = before_call(&text, "write(&b)\n    take(a)");
    conflict(&before, "val onLeft", "b", "write(&b)", "&")?;
    let pair = before_call(&text, "pair(b, a)");
    conflict(&pair, "val onLeft", "b", "pair(b, a)", "b")?;
    let normal = text.replace(
        "invoke(times, selected)",
        "invoke(times, selected)\n    write(&b)",
    );
    compare(&normal, "probe", None)?;
    let dead = text.replace(
        "val selected",
        "take(b)\n    when { true -> return }\n    val selected",
    );
    unproven(&dead, Some("L0131"))?;
    Ok(())
}

#[test]
fn an_arm_specific_rejection_is_not_a_witness_for_the_shared_access() -> Result<(), String> {
    let text = source("emit(a); emit(c)", "emit(a)", true);
    // 只有真臂仍借用 c，原有拒绝按它自己的来源对照。
    let single = before_call(&text, "take(c)");
    conflict(&single, "val onLeft", "c", "take(c)", "c")?;
    // 这次两臂均拒绝，但首错的实参不同。不能借后一处的来源重排前一处。
    unproven(&before_call(&single, "take(a)"), Some("L0135"))?;
    let before = text.replace("val selected", "take(a)\n    val selected");
    conflict(&before, "val onRight", "a", "take(a)", "a")?;
    unproven(&before_call(&before, "take(a)"), Some("L0135"))?;
    let body = before_call(&text.replace("emit(c)", "take(c)"), "take(a)");
    compare(&body, "probe", Some("L0133"))
}

#[test]
fn unproven_owners_loops_and_nested_calls_preserve_the_boundary() -> Result<(), String> {
    let shared = before_call(&source("emit(a)", "emit(a)", true), "take(a)");
    for other in [
        shared
            .replace("val onRight", "borrow val tag = a.marker\n    val onRight")
            .replace(
                "invoke(times, selected)",
                "invoke(times, selected)\n    println(tag)",
            ),
        shared
            .replace(
                "val onRight",
                "borrow val t = a\n    borrow val tag = t\n    val onRight",
            )
            .replace(
                "invoke(times, selected)",
                "invoke(times, selected)\n    emit(tag)",
            ),
        shared.replace("val selected", "loop { break }\n    val selected"),
        shared.replace(
            "invoke(times, selected)",
            "invoke(times, selected)\n    loop { break }",
        ),
        shared.replacen("emit(a)", "invoke(1, { emit(a) })", 1),
    ] {
        unproven(&other, Some("L0135"))?;
    }
    Ok(())
}

fn with_view(yes: &str, no: &str, reversed: bool, access: &str) -> String {
    let input = before_call(&source(yes, no, reversed), access)
        .replace("invoke(times, selected)", "selected()")
        .replace(r#"println("owners ${a.marker}/${b.marker}")"#, "");
    format!("fun view(x: Payload): borrow Payload from x = x\n{input}")
}

/// 形成失败会回滚整个环境。L0164 之后的 L0135 才能区分有效和已回滚的捕获。
fn full_outcome(
    input: &str,
    check: impl FnOnce(&[Diagnostic]) -> Result<(), String>,
) -> Result<ShadowOutcome, String> {
    call_graph::with_source(input, |unit| {
        let f = unit.function("probe")?.facts();
        let shadow = kernel_verdicts(
            unit.snapshot.sources(),
            &unit.snapshot.inputs(),
            f.names,
            f.typed,
            &[f.ast.source_id()],
        );
        let owned = unit.observe()?;
        let diagnostics = owned.diagnostics();
        check(diagnostics)?;
        Ok(shadow
            .compare(diagnostics)
            .into_iter()
            .find(|row| row.name == "probe")
            .unwrap()
            .outcome)
    })
}

fn rollback_case(
    yes: &str,
    no: &str,
    reversed: bool,
    access: &str,
) -> Result<ShadowOutcome, String> {
    let input = with_view(yes, no, reversed, access);
    full_outcome(&input, |diagnostics| {
        let codes = diagnostics
            .iter()
            .map(|d| d.code().to_string())
            .collect::<Vec<_>>();
        if yes.contains("view(") && no.contains("view(") {
            assert_eq!(codes, ["L0164", "L0164"], "{input}");
        } else {
            assert_eq!(codes, ["L0164", "L0135"], "{input}");
            // 所有用例里仍然有效的环境借用 a。即使先交付 b，主区间也应落到 a 的访问。
            let primary = if access == "write(&a)" {
                access.find('&').unwrap()
            } else {
                access.find("take(a)").unwrap() + "take(".len()
            };
            let at = input.find(access).unwrap() + primary;
            let actual = diagnostics[1].primary_span();
            assert_eq!((actual.start(), actual.end()), (at, at + 1), "{input}");
            let holder = if yes.contains("view(") {
                "val onRight"
            } else {
                "val onLeft"
            };
            let start = input.find(holder).unwrap();
            let reference = start + input[start..].find("emit(a)").unwrap() + "emit(".len();
            let Some(DiagnosticDetail::Label(origin)) = diagnostics[1].details().first() else {
                return Err("missing surviving capture".into());
            };
            assert_eq!(origin.message(), "conflicting loan starts here");
            assert_eq!(
                (origin.span().start(), origin.span().end()),
                (reference, reference + 1)
            );
        }
        Ok(())
    })
}

#[test]
fn a_rolled_back_environment_cannot_supply_either_conflict_origin() -> Result<(), String> {
    for invalid in [
        "emit(view(a))",
        "emit(a); emit(view(a))",
        "emit(view(a)); emit(a)",
        "emit(a); emit(view(b))",
        "emit(view(b)); emit(a)",
        "emit((view(a)))",
    ] {
        for (yes, no) in [
            (invalid, "emit(a)"),
            ("emit(a)", invalid),
            (invalid, invalid),
        ] {
            for access in ["take(a)", "write(&a)"] {
                let outcome = rollback_case(yes, no, true, access)?;
                let expected = if yes == invalid && no == invalid {
                    matches!(outcome, ShadowOutcome::FrontendUnsupported)
                } else {
                    matches!(outcome, ShadowOutcome::OutOfScope { .. })
                };
                assert!(expected, "{yes} / {no} / {access}: {outcome:?}");
            }
        }
    }
    Ok(())
}

#[test]
fn an_ordered_conflict_keeps_its_existing_full_diagnostic_comparison() -> Result<(), String> {
    assert_eq!(
        rollback_case("emit(a)", "emit(view(a))", false, "take(a)")?,
        ShadowOutcome::Agree { rejected: true }
    );
    Ok(())
}

#[test]
fn forward_order_still_requires_the_actual_origin_to_be_formed() -> Result<(), String> {
    for invalid in [
        "emit(view(a))",
        "emit(a); emit(view(b))",
        "emit(view(b)); emit(a)",
        "invoke(1, { borrow val saved = view(a); emit(saved); emit(view(a)) })",
        "invoke(1, { borrow val saved = view(a); emit(saved) }); invoke(1, { emit(view(a)) })",
    ] {
        for access in ["take(a)", "write(&a)"] {
            let bad = rollback_case(invalid, "emit(a)", false, access)?;
            assert!(matches!(bad, ShadowOutcome::OutOfScope { .. }), "{bad:?}");
            let good = rollback_case("emit(a)", invalid, false, access)?;
            assert_eq!(good, ShadowOutcome::Agree { rejected: true });
        }
    }
    Ok(())
}

#[test]
fn losing_one_arm_cannot_move_the_primary_to_an_earlier_access() -> Result<(), String> {
    for (yes, no) in [("emit(a)", "emit(view(b))"), ("emit(view(b))", "emit(a)")] {
        for reversed in [true, false] {
            let bad = rollback_case(yes, no, reversed, "take(b); take(a)")?;
            assert!(matches!(bad, ShadowOutcome::OutOfScope { .. }), "{bad:?}");
            let good = rollback_case(yes, no, reversed, "take(a); take(b)")?;
            assert_eq!(good, ShadowOutcome::Agree { rejected: true });
            let only = with_view(yes, no, reversed, "take(b)");
            let lost = full_outcome(&only, |errors| {
                assert_eq!(errors.len(), 1);
                assert_eq!(errors[0].code().to_string(), "L0164");
                Ok(())
            })?;
            assert!(
                matches!(lost, ShadowOutcome::FrontendUnsupported),
                "{lost:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn unproven_capture_does_not_hide_other_earlier_errors_or_shared_reads() -> Result<(), String> {
    for (body, code) in [("take(a)", "L0133"), ("write(&a)", "L0135")] {
        let input = with_view("emit(view(a))", body, false, "take(a)");
        let actual = full_outcome(&input, |errors| {
            assert_eq!(
                errors
                    .iter()
                    .map(|e| e.code().to_string())
                    .collect::<Vec<_>>(),
                ["L0164", code]
            );
            assert!(errors[1].primary_span().start() < input.find("val selected").unwrap());
            Ok(())
        })?;
        assert_eq!(actual, ShadowOutcome::Agree { rejected: true });
    }
    let input = with_view("emit(view(a))", "emit(a)", false, "take(a)")
        .replace("val onLeft", "borrow val held = a\n    val onLeft")
        .replace("selected()", "selected()\n    emit(held)");
    let ordinary = full_outcome(&input, |errors| {
        assert_eq!(errors.len(), 2);
        assert_eq!(errors[0].code().to_string(), "L0164");
        assert_eq!(errors[1].code().to_string(), "L0135");
        let Some(DiagnosticDetail::Label(origin)) = errors[1].details().first() else {
            return Err("missing ordinary loan".into());
        };
        let start = input.find("borrow val held").unwrap();
        assert_eq!(origin.message(), "conflicting loan starts here");
        assert_eq!(
            (origin.span().start(), origin.span().end()),
            (start, start + "borrow".len())
        );
        Ok(())
    })?;
    assert_eq!(ordinary, ShadowOutcome::Agree { rejected: true });
    let read = with_view("emit(view(a))", "emit(a)", false, "emit(a)");
    let shared = full_outcome(&read, |errors| {
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code().to_string(), "L0164");
        Ok(())
    })?;
    assert_eq!(shared, ShadowOutcome::FrontendUnsupported);
    Ok(())
}

#[test]
fn a_verified_borrow_initializer_only_proves_its_own_call() -> Result<(), String> {
    let both = &[false, true][..];
    for (binding, orders) in [
        ("borrow val saved = view(a); emit(saved)", both),
        ("borrow val saved = ((view(a))); emit(saved)", both),
        ("borrow val saved = view(b); emit(saved); emit(a)", both),
        // 嵌套闭包只核对既有顺序，不作为两臂重排的见证。
        (
            "invoke(1, { invoke(1, { borrow val saved = ((view(a))); emit(saved) }) })",
            &[false],
        ),
        (
            "val g: () -> Unit = { borrow val saved = view(a); emit(saved) }; g()",
            &[false],
        ),
    ] {
        for (yes, no) in [
            (binding, "emit(a)"),
            ("emit(a)", binding),
            (binding, binding),
        ] {
            for &reversed in orders {
                let input = with_view(yes, no, reversed, "take(a)");
                let outcome = full_outcome(&input, |errors| {
                    let [error] = errors else {
                        return Err(format!("unexpected diagnostics: {errors:?}"));
                    };
                    assert_eq!(error.code().to_string(), "L0135");
                    let Some(DiagnosticDetail::Label(origin)) = error.details().first() else {
                        return Err("missing capture from checked binding".into());
                    };
                    let start = input.find("val onLeft").unwrap();
                    let at = start + input[start..].find("(a)").unwrap() + 1;
                    assert_eq!((origin.span().start(), origin.span().end()), (at, at + 1));
                    Ok(())
                })?;
                assert_eq!(outcome, ShadowOutcome::Agree { rejected: true }, "{input}");
            }
        }
        // 同名调用在局部初始化处得到的证明不能覆盖另一处嵌套实参。
        let mixed = format!("{binding}; emit(view(a))");
        let outcome = rollback_case(&mixed, "emit(a)", false, "take(a)")?;
        assert!(matches!(outcome, ShadowOutcome::OutOfScope { .. }));
    }
    Ok(())
}

#[test]
fn escaping_a_selection_checks_the_formation_that_the_verdict_uses() -> Result<(), String> {
    let valid = "emit(a)";
    let bound = "borrow val saved = (view(a)); emit(saved)";
    let nested = "invoke(1, { borrow val saved = view(a); emit(saved) })";
    let invalid = "emit(view(a))";
    for (early, late, survivor, excluded) in [
        (valid, invalid, Some(valid), true),
        (bound, invalid, Some(bound), true),
        (invalid, valid, Some(valid), false),
        (invalid, bound, Some(bound), false),
        (valid, bound, Some(bound), false),
        (valid, nested, Some(nested), false),
        ("take(a)", invalid, None, false),
    ] {
        for reversed in [false, true] {
            let (yes, no) = if reversed {
                (late, early)
            } else {
                (early, late)
            };
            let input = with_view(yes, no, reversed, "")
                .replace(
                    "fun probe(left: Boolean, times: Int): Unit",
                    "fun probe(left: Boolean, times: Int): () -> Unit",
                )
                .replace("selected()", "return selected");
            let outcome = full_outcome(&input, |errors| {
                let codes = errors
                    .iter()
                    .map(|e| e.code().to_string())
                    .collect::<Vec<_>>();
                if let Some(survivor) = survivor {
                    let expected = if early == invalid || late == invalid {
                        &["L0164", "L0137"][..]
                    } else {
                        &["L0137"]
                    };
                    assert_eq!(codes, expected, "{input}");
                    let escape = errors.last().unwrap();
                    let tail = input.find("return selected").unwrap() + "return ".len();
                    assert_eq!(
                        (escape.primary_span().start(), escape.primary_span().end()),
                        (tail, tail + "selected".len())
                    );
                    let [DiagnosticDetail::Label(origin)] = escape.details() else {
                        return Err("missing surviving formation".into());
                    };
                    let formed = format!("{{ {survivor} }}");
                    let start = input.find(&formed).unwrap();
                    assert_eq!(origin.message(), "borrowed closure formed here");
                    assert_eq!(
                        (origin.span().start(), origin.span().end()),
                        (start, start + formed.len())
                    );
                } else {
                    assert_eq!(codes, ["L0133", "L0164"]);
                }
                Ok(())
            })?;
            if excluded {
                assert!(
                    matches!(outcome, ShadowOutcome::OutOfScope { .. }),
                    "{outcome:?}"
                );
            } else {
                assert_eq!(outcome, ShadowOutcome::Agree { rejected: true }, "{input}");
            }
        }
    }
    Ok(())
}

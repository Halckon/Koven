//! Nullable alias diagnostics must not retain closure environments or source loans.
#[path = "support/borrow_rejection_unit.rs"]
mod borrow_rejection_unit;
#[path = "support/parser_test_assertions.rs"]
mod parser_test_assertions;
use lang_frontend::type_checking::standard_environments;

#[test]
fn immutable_nullable_aliases_preserve_borrowed_escape_sources() {
    let mut missing = Vec::new();
    for body in [
        "val optional = if (flag) f else null; return optional!!",
        "val optional = if (flag) null else f; return optional!!",
        "val optional = when (flag) { true -> f; else -> null }; return optional!!",
        "val optional = (if (flag) f else null); val alias = optional; return (alias)!!",
        "val optional = if (flag) { val local: () -> Unit = { read(xs) }; local } else null; return optional!!",
        "val optional = if (flag) { val local: () -> Unit = { read(xs) }; val wrapped: () -> Unit = move { local() }; wrapped } else null; return optional!!",
        "val optional = if (flag) { var local: () -> Unit = { read(xs) }; val wrapped: () -> Unit = move { local() }; local = {}; wrapped } else null; return optional!!",
    ] {
        let text = format!(
            "fun read(xs: List<Int>) {{}}\nfun run(own xs: List<Int>, flag: Boolean): () -> Unit {{ val f: () -> Unit = {{ read(xs) }}; {body} }}"
        );
        for rooted in [false, true] {
            let (sources, owned) =
                borrow_rejection_unit::checked(&text, "alias.ko", rooted, standard_environments());
            if !owned
                .diagnostics()
                .iter()
                .any(|d| d.code().to_string() == "L0137")
            {
                missing.push(format!("{body}/{rooted}: {:?}", owned.diagnostics()));
            }
            for diagnostic in owned
                .diagnostics()
                .iter()
                .filter(|d| d.code().to_string() == "L0137")
            {
                let expected = body.rsplit("return ").next().unwrap();
                assert_eq!(
                    sources.slice(diagnostic.primary_span()),
                    Ok(expected),
                    "{body}/{rooted}"
                );
            }
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

#[test]
fn nullable_alias_metadata_does_not_retain_resources_or_taint_other_bindings() {
    for text in [
        "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, flag: Boolean): () -> Unit { val f: () -> Unit = { read(xs) }; val optional = if (flag) { return ({}); f } else null; return optional!! }",
        "fun run(flag: Boolean) { while (flag) { var n = 1; val f: () -> Int = { n }; val optional = if (flag) f else null; n = 3; break } }",
        "fun run(flag: Boolean) { var n = 1; val f: () -> Int = { n }; val optional = if (flag) f else null; n = 3 }",
        "fun run(flag: Boolean): () -> Unit { val f: () -> Unit = {}; val optional = if (flag) f else null; val alias = optional; return alias!! }",
        "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, flag: Boolean): () -> Unit { val f: () -> Unit = { read(xs) }; val optional = if (flag) f else null; if (flag) { val optional = if (flag) ({}) else null; return optional!! }; return ({}) }",
    ] {
        for rooted in [false, true] {
            let (_, owned) =
                borrow_rejection_unit::checked(text, "alias.ko", rooted, standard_environments());
            assert!(
                owned.diagnostics().is_empty(),
                "{text}/{rooted}: {:?}",
                owned.diagnostics()
            );
            assert!(owned.validate().is_ok());
        }
    }
}

#[test]
fn existing_nonnullable_constant_branch_keeps_its_conservative_rejection() {
    let text = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>): () -> Unit { val f: () -> Unit = { read(xs) }; val optional = if (false) f else ({}); return optional }";
    for rooted in [false, true] {
        let (_, owned) =
            borrow_rejection_unit::checked(text, "alias.ko", rooted, standard_environments());
        assert!(
            owned
                .diagnostics()
                .iter()
                .any(|d| d.code().to_string() == "L0137")
        );
    }
}

#[test]
fn nullable_callable_snapshot_keeps_its_escape_proof_until_owned_return() {
    for borrowed in [true, false] {
        let capture = if borrowed {
            "{ read(xs) }"
        } else {
            "move { read(xs) }"
        };
        let exact_source = format!(
            "fun read(xs: List<Int>) {{}}
fun run(own xs: List<Int>, flag: Boolean): () -> Unit {{ val f: () -> Unit = {capture}; val optional = if (flag) f else null; val extracted = optional!!; return extracted }}"
        );
        for rooted in [false, true] {
            let (sources, owned) = borrow_rejection_unit::checked(
                &exact_source,
                "snapshot-escape.ko",
                rooted,
                standard_environments(),
            );
            if borrowed {
                let [diagnostic] = owned.diagnostics() else {
                    panic!("{exact_source}/{rooted}: {:?}", owned.diagnostics());
                };
                assert_eq!(diagnostic.code().to_string(), "L0137", "{rooted}");
                assert_eq!(sources.slice(diagnostic.primary_span()), Ok("extracted"));
                assert!(owned.non_null_assertions().is_empty());
                assert!(owned.loans().is_empty());
                assert!(owned.drops().is_empty());
                assert!(owned.validate().is_err());
            } else {
                assert!(
                    owned.diagnostics().is_empty(),
                    "{rooted}: {:?}",
                    owned.diagnostics()
                );
                assert!(owned.validate().is_ok());
            }
        }
    }
}

#[test]
fn extracted_callable_can_be_borrowed_but_cannot_escape_through_an_owned_argument() {
    for (owned_argument, borrowed_capture) in [(true, true), (true, false), (false, true)] {
        let mode = if owned_argument { "own " } else { "" };
        let capture = if borrowed_capture {
            "{ read(xs) }"
        } else {
            "move { read(xs) }"
        };
        let text = format!(
            "fun read(xs: List<Int>) {{}}\nfun deliver({mode}cb: () -> Unit): Unit {{ cb() }}\nfun run(own xs: List<Int>, flag: Boolean) {{ val f: () -> Unit = {capture}; val optional = if (flag) f else null; val extracted = optional!!; deliver(extracted) }}"
        );
        for rooted in [false, true] {
            let (sources, owned) = borrow_rejection_unit::checked(
                &text,
                "extracted-call.ko",
                rooted,
                standard_environments(),
            );
            if owned_argument && borrowed_capture {
                let [diagnostic] = owned.diagnostics() else {
                    panic!("{text}/{rooted}: {:?}", owned.diagnostics());
                };
                assert_eq!(diagnostic.code().to_string(), "L0137");
                assert_eq!(sources.slice(diagnostic.primary_span()), Ok("extracted"));
                assert!(owned.non_null_assertions().is_empty());
                assert!(owned.loans().is_empty());
                assert!(owned.drops().is_empty());
                assert!(owned.validate().is_err());
            } else {
                assert!(
                    owned.diagnostics().is_empty(),
                    "{text}/{rooted}: {:?}",
                    owned.diagnostics()
                );
                assert!(owned.validate().is_ok());
            }
        }
    }
}

#[test]
fn extracted_callable_owned_call_keeps_use_after_move_diagnostic_priority() {
    let text = "fun read(xs: List<Int>) {}
fun deliver(own cb: () -> Unit): Unit { cb() }
fun run(own xs: List<Int>, flag: Boolean) { val f: () -> Unit = { read(xs) }; val optional = if (flag) f else null; val extracted = optional!!; val moved = extracted; deliver(extracted) }";
    for rooted in [false, true] {
        let (sources, owned) = borrow_rejection_unit::checked(
            text,
            "moved-extracted-call.ko",
            rooted,
            standard_environments(),
        );
        let [diagnostic] = owned.diagnostics() else {
            panic!("{rooted}: {:?}", owned.diagnostics());
        };
        assert_eq!(diagnostic.code().to_string(), "L0131");
        assert_eq!(sources.slice(diagnostic.primary_span()), Ok("extracted"));
        assert!(owned.validate().is_err());
    }
}

#[test]
fn historical_singleton_for_transfer_before_clear_retains_the_possible_escape() {
    use lang_frontend::diagnostic::DiagnosticDetail;

    // Historical exact fixture from fd439460. A reachable jump can bypass
    // the clear; exhaustion after continue is distinct from the break exit.
    const INIT: &str = "var optional=if(choose) f else null";
    const BORROWED: &str = "{ read(xs) }";
    let mut mismatches = Vec::new();
    for jump in ["break", "continue"] {
        let body = format!(
            "{INIT}; for(item in listOf(1)){{if(change){{{jump}}};optional=null}};return optional!!"
        );
        for (case, capture, body, escapes) in [
            ("actual bypass", BORROWED, body.clone(), true),
            ("no borrowed capture", "{}", body.clone(), false),
            // Ordinary branch completion remains structural under SPEC-0392 §135:
            // this literal does not authorize dropping the bypass witness.
            (
                "literal guard remains structural",
                BORROWED,
                body.replace("if(change)", "if(false)"),
                true,
            ),
            (
                "unconditional clear",
                BORROWED,
                body.replace(&format!("if(change){{{jump}}};"), ""),
                false,
            ),
            (
                "zero elements",
                BORROWED,
                body.replace("listOf(1)", "listOf<Int>()"),
                true,
            ),
        ] {
            let text = format!(
                "fun read(xs: List<Int>) {{}}\nfun make(): () -> Unit {{ return ({{}}) }}\nfun consume(own ys: List<Int>) {{}}\nfun run(own xs: List<Int>, own ys: List<Int>, choose: Boolean, change: Boolean, iterate: Boolean): () -> Unit {{ val f: () -> Unit = {capture}; {body} }}"
            );
            for rooted in [false, true] {
                let (sources, owned) = borrow_rejection_unit::checked(
                    &text,
                    "singleton-alias.ko",
                    rooted,
                    standard_environments(),
                );
                let validated = owned.clone().validate().is_ok();
                eprintln!(
                    "{jump}/{rooted}/{case}: validated={validated}, diagnostics={:?}",
                    owned.diagnostics()
                );
                if validated == escapes || owned.diagnostics().len() != usize::from(escapes) {
                    mismatches.push(format!(
                        "{jump}/{rooted}/{case}: validated={validated}, diagnostics={:?}",
                        owned.diagnostics()
                    ));
                    continue;
                }
                if escapes {
                    let [diagnostic] = owned.diagnostics() else {
                        panic!("{jump}/{rooted}/{case}: {:?}", owned.diagnostics());
                    };
                    assert_eq!(
                        diagnostic.code().to_string(),
                        "L0137",
                        "{jump}/{rooted}/{case}"
                    );
                    assert_eq!(sources.slice(diagnostic.primary_span()), Ok("optional!!"));
                    let labels: Vec<_> = diagnostic
                        .details()
                        .iter()
                        .filter_map(|detail| {
                            if let DiagnosticDetail::Label(label) = detail {
                                Some((sources.slice(label.span()).unwrap(), label.message()))
                            } else {
                                None
                            }
                        })
                        .collect();
                    assert_eq!(labels, [(BORROWED, "borrowed closure formed here")]);
                    assert!(owned.loans().is_empty() && owned.drops().is_empty());
                    assert!(
                        owned.iterations().is_empty() && owned.non_null_assertions().is_empty()
                    );
                    assert!(owned.validate().is_err());
                } else {
                    // The unconditional-clear case checks ownership acceptance,
                    // not runtime success: its forced-null assertion still aborts.
                    assert!(
                        owned.diagnostics().is_empty(),
                        "{jump}/{rooted}/{case}: {:?}",
                        owned.diagnostics()
                    );
                    assert!(owned.validate().is_ok(), "{jump}/{rooted}/{case}");
                }
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

#[test]
fn mutable_nullable_alias_escape_survives_snapshot_and_unknown_overwrite() {
    use lang_frontend::diagnostic::DiagnosticDetail;

    // Independent old #451 diagnostics: a later loop write must not rewrite
    // an immutable snapshot, or erase the untouched path of a conditional store.
    const INIT: &str = "var optional = if (choose) f else null;";
    const LOOP: &str = "while (iterate) { optional = null; break };";
    const BORROWED: &str = "{ read(xs) }";
    for (case, tail, operand) in [
        (
            "snapshot before loop",
            format!("val saved = optional; {LOOP} return saved!!"),
            "saved!!",
        ),
        (
            "unknown overwrite in one branch",
            format!("if (change) {{ optional = make() }}; {LOOP} return optional!!"),
            "optional!!",
        ),
    ] {
        for (capture, rejects) in [(BORROWED, true), ("{}", false)] {
            let text = format!(
                "fun read(xs: List<Int>) {{}}\nfun make(): () -> Unit {{ return ({{}}) }}\nfun run(own xs: List<Int>, choose: Boolean, change: Boolean, iterate: Boolean): () -> Unit {{ val f: () -> Unit = {capture}; {INIT} {tail} }}"
            );
            for rooted in [false, true] {
                let (sources, owned) = borrow_rejection_unit::checked(
                    &text,
                    "nullable-loop-overlay.ko",
                    rooted,
                    standard_environments(),
                );
                if rejects {
                    let [diagnostic] = owned.diagnostics() else {
                        panic!("{case}/{rooted}: {:?}", owned.diagnostics());
                    };
                    assert_eq!(diagnostic.code().to_string(), "L0137", "{case}/{rooted}");
                    assert_eq!(sources.slice(diagnostic.primary_span()), Ok(operand));
                    assert!(diagnostic.details().iter().any(|detail| matches!(
                        detail,
                        DiagnosticDetail::Label(label)
                            if sources.slice(label.span()) == Ok(BORROWED)
                                && label.message() == "borrowed closure formed here"
                    )));
                    assert!(owned.loans().is_empty() && owned.drops().is_empty());
                    assert!(
                        owned.iterations().is_empty() && owned.non_null_assertions().is_empty()
                    );
                    assert!(owned.validate().is_err());
                } else {
                    assert!(
                        owned.diagnostics().is_empty(),
                        "{case}/{rooted}: {:?}",
                        owned.diagnostics()
                    );
                    assert!(owned.validate().is_ok(), "{case}/{rooted}");
                }
            }
        }
    }
}

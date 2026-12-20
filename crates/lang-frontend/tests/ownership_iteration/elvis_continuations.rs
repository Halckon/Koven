use super::*;

#[test]
fn elvis_closure_result_keeps_capture_until_the_selected_call() {
    use lang_frontend::{
        ownership_checking::{UnitClosureCaptureSource, UnitDropPoint, UnitDropTarget},
        type_checking::UnitExpressionId,
    };
    let text = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>) {
        val none: Nothing? = null
        val f: () -> Unit = none ?: ({ read(xs) })
        val used = f()
    }";
    with_iteration_unit_evidence(text, |sources, parsed, unit, owned| {
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let [capture] = owned.captures() else {
            panic!("one selected closure");
        };
        let UnitClosureCaptureSource::Symbol(source) = capture.source() else {
            panic!("actual source");
        };
        let call = parsed
            .ast()
            .expressions()
            .iter()
            .find_map(|(id, node)| {
                (sources.slice(node.span()) == Ok("f()")).then_some(UnitExpressionId::new(unit, id))
            })
            .unwrap();
        assert_eq!(owned.call_may_dispatch(call), Some(true));
        let cleanup = owned
            .drops()
            .iter()
            .filter(|fact| fact.target() == UnitDropTarget::Named(source))
            .collect::<Vec<_>>();
        let [drop] = cleanup.as_slice() else {
            panic!("one source release: {cleanup:?}");
        };
        assert_eq!(drop.point(), UnitDropPoint::CallReturn(call));
        let f_origin = text.find("val f").unwrap() + "val ".len();
        let releases = owned
            .drops()
            .iter()
            .filter(|fact| fact.point() == drop.point())
            .collect::<Vec<_>>();
        let environment = releases
            .iter()
            .position(|fact| {
                fact.value_origin().start() == f_origin
                    && sources.slice(fact.value_origin()) == Ok("f")
            })
            .expect("environment is released at the same call");
        let source = releases.iter().position(|fact| fact == drop).unwrap();
        assert!(
            environment < source,
            "release the capture before its source"
        );
        assert!(owned.clone().validate().is_ok());
    });
}

#[test]
fn elvis_return_does_not_hide_the_non_null_continuation() {
    with_iteration_unit_evidence(
        "fun take(own xs: List<Int>) {}\nfun run(own xs: List<Int>, maybe: Int?) {
            val moved = take(xs)
            val selected = maybe ?: return
            val reused = take(xs)
        }",
        |sources, _, _, owned| {
            let codes = owned
                .diagnostics()
                .iter()
                .map(|d| d.code().to_string())
                .collect::<Vec<_>>();
            assert_eq!(
                codes,
                ["L0131"],
                "non-null skips the return and reaches the invalid reuse"
            );
            let diagnostic = &owned.diagnostics()[0];
            let primary = diagnostic.primary_span();
            let text = sources.source_text(primary.source_id()).unwrap();
            assert_eq!(sources.slice(primary), Ok("xs"));
            assert_eq!(primary.start(), text.rfind("xs").unwrap());
            assert!(owned.clone().validate().is_err());
        },
    );
}

#[test]
fn elvis_borrowed_closure_cannot_escape_through_the_result() {
    with_iteration_unit_evidence(
        "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>): () -> Unit {
            val none: Nothing? = null
            return none ?: ({ read(xs) })
        }",
        |_, _, _, owned| {
            let codes = owned
                .diagnostics()
                .iter()
                .map(|d| d.code().to_string())
                .collect::<Vec<_>>();
            assert_eq!(
                codes,
                ["L0137"],
                "Elvis must preserve the selected closure's escape restriction"
            );
            assert!(owned.clone().validate().is_err());
        },
    );
}

#[test]
fn elvis_nothing_nullable_has_no_non_null_successor() {
    with_iteration_unit_evidence(
        "fun take(own xs: List<Int>) {}\nfun run(own xs: List<Int>) {
            val moved = take(xs)
            val none: Nothing? = null
            val selected = none ?: return
            val reused = take(xs)
        }",
        |_, _, _, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert!(owned.clone().validate().is_ok());
        },
    );
}

#[test]
fn elvis_move_only_source_transfers_only_on_the_non_null_edge() {
    use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget};
    for (text, expected) in [
        (
            "class Node {}\nfun fallback(x: Node?): Node = Node()\nfun run(own x: Node?): Node = x ?: fallback(x)",
            vec![],
        ),
        (
            "class Node {}\nfun run(own x: Node?) { val selected = x ?: Node(); val reused = x }",
            vec!["L0131"],
        ),
        (
            "class Node {}\nfun run(x: Node?): Node = x ?: Node()",
            vec!["L0133"],
        ),
        (
            "class Node {}\nfun run(inout x: Node?): Node = x ?: Node()",
            vec!["L0133"],
        ),
    ] {
        with_iteration_unit_evidence(text, |sources, parsed, unit, owned| {
            assert_eq!(
                owned
                    .diagnostics()
                    .iter()
                    .map(|d| d.code().to_string())
                    .collect::<Vec<_>>(),
                expected,
                "{text}"
            );
            assert_eq!(
                owned.clone().validate().is_ok(),
                expected.is_empty(),
                "{text}: {:?}",
                owned.deferred()
            );
            if expected.is_empty() {
                let origin = text.find("own x").unwrap() + "own ".len();
                let cleanup = owned.drops().iter().filter(|fact| {
                    matches!(fact.target(), UnitDropTarget::Named(symbol) if symbol.source_unit()==unit)
                        && fact.value_origin().start() == origin
                        && sources.slice(fact.value_origin()) == Ok("x")
                }).collect::<Vec<_>>();
                let [drop] = cleanup.as_slice() else {
                    panic!("only the unselected wrapper still needs a drop: {cleanup:?}");
                };
                let UnitDropPoint::CallReturn(call) = drop.point() else {
                    panic!("cleanup must follow the actual fallback borrow");
                };
                assert_eq!(call.source_unit(), unit);
                assert_eq!(
                    sources.slice(
                        parsed
                            .ast()
                            .expressions()
                            .get(call.expression())
                            .unwrap()
                            .span()
                    ),
                    Ok("fallback(x)")
                );
                assert_eq!(owned.call_may_dispatch(call), Some(true));
            }
        });
    }
}

#[test]
fn elvis_cannot_move_a_field_or_indexed_element_out_of_its_owner() {
    for (text, expected, operand) in [
        (
            "class Node {}\nclass Holder(val item: Node?)\nfun run(own h: Holder): Node = h.item ?: Node()",
            "L0132",
            "item",
        ),
        (
            "class Node {}\nclass Holder(val item: Node?) { own fun run(): Node = item ?: Node() }",
            "L0132",
            "item",
        ),
        (
            "class Node {}\nfun run(own xs: List<Node?>): Node = xs[0] ?: Node()",
            "L0136",
            "xs[0]",
        ),
    ] {
        with_iteration_unit_evidence(text, |sources, _, _, owned| {
            let [diagnostic] = owned.diagnostics() else {
                panic!("{text}: {:?}", owned.diagnostics());
            };
            let span = diagnostic.primary_span();
            assert_eq!(diagnostic.code().to_string(), expected);
            assert_eq!(sources.slice(span), Ok(operand));
            assert_eq!(span.start(), text.rfind(operand).unwrap());
            assert!(owned.drops().is_empty());
            assert!(owned.clone().validate().is_err());
        });
    }
}

#[test]
fn elvis_return_keeps_named_owner_live_on_the_non_null_successor() {
    use lang_frontend::ownership_checking::{
        UnitDropPoint as DropPoint, UnitDropTarget as DropTarget,
    };
    with_iteration_unit_evidence(
        "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, maybe: Int?) {
            val selected = maybe ?: return
            val used = read(xs)
        }",
        |sources, parsed, unit, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let drops = owned
                .drops()
                .iter()
                .filter(|fact| matches!(fact.target(), DropTarget::Named(_)))
                .collect::<Vec<_>>();
            assert_eq!(
                drops.len(),
                2,
                "each path releases xs exactly once: {drops:?}"
            );
            assert_eq!(drops[0].target(), drops[1].target());
            assert_eq!(drops[0].value_origin(), drops[1].value_origin());
            let syntax = |id: lang_frontend::type_checking::UnitExpressionId| {
                assert_eq!(id.source_unit(), unit);
                sources
                    .slice(
                        parsed
                            .ast()
                            .expressions()
                            .get(id.expression())
                            .unwrap()
                            .span(),
                    )
                    .unwrap()
            };
            assert!(drops.iter().any(|fact| matches!(fact.point(), DropPoint::ControlTransfer(id) if syntax(id) == "return")));
            assert!(drops.iter().any(|fact| matches!(fact.point(), DropPoint::CallReturn(id) if syntax(id) == "read(xs)" && owned.call_may_dispatch(id) == Some(true))));
            assert!(owned.clone().validate().is_ok());
        },
    );
}

#[test]
fn nested_elvis_releases_the_last_borrowed_owner_on_both_paths() {
    use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget};
    for (ty, first, last, default) in [
        ("Int", "xs.getOrNull(i)", "xs.getOrNull(1)", "7"),
        ("Int", "i.checkedDiv(0)", "xs.getOrNull(1)", "7"),
        ("Int", "i.toIntOrNull()", "xs.getOrNull(1)", "7"),
        ("Int", "i.checkedPlus(1)", "size(xs)", "7"),
        ("Point", "point(i)", "backup(xs)", "Point(7)"),
    ] {
        let chain = format!("{first} ?: (({last} ?: {default}))");
        let text = format!(
            "value class Point(val x: Int)
             fun size(xs: List<Int>): Int? = xs.size
             fun point(i: Int): Point? = Point(i)
             fun backup(xs: List<Int>): Point? = Point(xs.size)
             fun pick(own xs: List<Int>, i: Int): {ty} = {chain}"
        );
        with_iteration_unit_evidence(&text, |sources, parsed, unit, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let syntax = |id: lang_frontend::type_checking::UnitExpressionId| {
                assert_eq!(id.source_unit(), unit);
                let node = parsed.ast().expressions().get(id.expression()).unwrap();
                sources.slice(node.span()).unwrap()
            };
            let drops = owned
                .drops()
                .iter()
                .filter(|drop| matches!(drop.target(), UnitDropTarget::Named(_)))
                .collect::<Vec<_>>();
            assert_eq!(
                drops.len(),
                2,
                "one release per path for {chain}: {drops:?}"
            );
            assert_eq!(drops[0].target(), drops[1].target());
            assert!(drops.iter().any(|drop| matches!(drop.point(),
                UnitDropPoint::BranchExit { control, branch: 0 } if syntax(control) == chain)));
            assert!(drops.iter().any(|drop| matches!(drop.point(),
                UnitDropPoint::CallReturn(call) if syntax(call) == last)));
            assert!(owned.clone().validate().is_ok());
        });
    }
}

#[test]
fn nested_elvis_never_drops_a_container_needed_after_the_join() {
    use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget};
    for chain in [
        "i.checkedDiv(0) ?: xs.getOrNull(0) ?: 7",
        "i.checkedPlus(1) ?: size(xs) ?: 7",
        "point(i) ?: point(xs.size) ?: Point(7)",
    ] {
        let text = format!(
            "value class Point(val x: Int)
             fun point(i: Int): Point? = Point(i)
             fun size(xs: List<Int>): Int? = xs.size
             fun read(xs: List<Int>) {{}}
             fun pick(own xs: List<Int>, i: Int) {{ val x = {chain}; read(xs) }}"
        );
        with_iteration_unit_evidence(&text, |sources, parsed, _, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let drops = owned
                .drops()
                .iter()
                .filter(|drop| matches!(drop.target(), UnitDropTarget::Named(_)))
                .collect::<Vec<_>>();
            let [drop] = drops.as_slice() else {
                panic!("one release after the join for {chain}: {drops:?}");
            };
            let UnitDropPoint::CallReturn(call) = drop.point() else {
                panic!("premature release for {chain}: {drop:?}");
            };
            let node = parsed.ast().expressions().get(call.expression()).unwrap();
            assert_eq!(sources.slice(node.span()), Ok("read(xs)"));
            assert!(owned.clone().validate().is_ok());
        });
    }
}

#[test]
fn elvis_owned_call_result_keeps_cleanup_on_its_actual_edges() {
    use lang_frontend::{
        ownership_checking::{UnitDropPoint, UnitDropTarget, UnitLoanTarget},
        type_checking::UnitExpressionId,
    };
    let plain = "class Node {}\nfun make(): Node? = Node()\nfun read(x: Node) {}\nfun run() {
        val selected = make() ?: return
        val used = read(selected)
    }";
    let grouped = plain.replace("make() ?:", "(make()) ?:");
    assert_ne!(grouped, plain);
    // Match the original legacy spelling as well as its grouped neighbor.
    for text in [plain, grouped.as_str()] {
        with_iteration_unit_evidence(text, |sources, parsed, unit, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert!(owned.clone().validate().is_ok(), "{:?}", owned.deferred());
            let expression = |syntax: &str| {
                parsed
                    .ast()
                    .expressions()
                    .iter()
                    .find_map(|(id, node)| {
                        (sources.slice(node.span()) == Ok(syntax))
                            .then_some(UnitExpressionId::new(unit, id))
                    })
                    .unwrap()
            };
            let call = expression("make()");
            let read = expression("read(selected)");
            assert_eq!(owned.call_may_dispatch(call), Some(true));
            assert_eq!(owned.call_may_dispatch(read), Some(true));
            let argument = owned
                .loans()
                .iter()
                .filter(|loan| loan.call() == read)
                .collect::<Vec<_>>();
            let [loan] = argument.as_slice() else {
                panic!("one actual borrow of the selected owner: {argument:?}");
            };
            let UnitLoanTarget::Place(place) = loan.target() else {
                panic!("the binding must hold the selected owner");
            };
            assert!(place.is_root());
            let selected = place.root();
            assert_eq!(selected.source_unit(), unit);
            assert_eq!(sources.slice(loan.begin_span()), Ok("selected"));

            let drops = owned
                .drops()
                .iter()
                .filter(|fact| {
                    matches!(fact.target(), UnitDropTarget::Temporary(_))
                        || fact.target() == UnitDropTarget::Named(selected)
                })
                .collect::<Vec<_>>();
            assert_eq!(drops.len(), 2, "one cleanup per successor: {drops:?}");
            assert!(
                drops
                    .iter()
                    .any(|fact| fact.target() == UnitDropTarget::Temporary(call)
                        && fact.point() == UnitDropPoint::ControlTransfer(expression("return"))
                        && sources.slice(fact.value_origin()) == Ok("make()"))
            );
            assert!(
                drops
                    .iter()
                    .any(|fact| fact.target() == UnitDropTarget::Named(selected)
                        && fact.point() == UnitDropPoint::CallReturn(read)
                        && sources.slice(fact.value_origin()) == Ok("selected"))
            );
        });
    }
}

#[test]
fn elvis_copyable_element_keeps_its_temporary_container_cleanup() {
    use lang_frontend::{
        ownership_checking::{UnitDropPoint, UnitDropTarget},
        type_checking::UnitExpressionId,
    };
    for (ty, left) in [
        ("List<Int?>", "pass(xs)[0]"),
        ("List<List<Int?>>", "(pass(xs)[0])[0]"),
    ] {
        for fallback in ["return", "42"] {
            let text = format!(
                "fun pass(own xs: {ty}): {ty} = xs\nfun run(own xs: {ty}) {{
                    val selected = {left} ?: {fallback}
                }}"
            );
            with_iteration_unit_evidence(&text, |sources, parsed, unit, owned| {
                assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
                assert!(owned.clone().validate().is_ok(), "{:?}", owned.deferred());
                let expression = |syntax: &str| {
                    parsed
                        .ast()
                        .expressions()
                        .iter()
                        .find_map(|(id, node)| {
                            (sources.slice(node.span()) == Ok(syntax))
                                .then_some(UnitExpressionId::new(unit, id))
                        })
                        .unwrap()
                };
                let source = expression("pass(xs)");
                let control = expression(&format!("{left} ?: {fallback}"));
                let drops = owned
                    .drops()
                    .iter()
                    .filter(|fact| matches!(fact.target(), UnitDropTarget::Temporary(_)))
                    .collect::<Vec<_>>();
                assert_eq!(drops.len(), 2, "one backing owner on both edges: {drops:?}");
                assert!(
                    drops
                        .iter()
                        .all(|fact| fact.target() == UnitDropTarget::Temporary(source)
                            && sources.slice(fact.value_origin()) == Ok("pass(xs)"))
                );
                assert!(
                    drops.iter().any(
                        |fact| fact.point() == UnitDropPoint::BranchExit { control, branch: 0 }
                    )
                );
                let null_point = if fallback == "return" {
                    UnitDropPoint::ControlTransfer(expression("return"))
                } else {
                    UnitDropPoint::BranchExit { control, branch: 1 }
                };
                assert!(drops.iter().any(|fact| fact.point() == null_point));
                assert_eq!(owned.call_may_dispatch(source), Some(true));
            });
        }
    }
}

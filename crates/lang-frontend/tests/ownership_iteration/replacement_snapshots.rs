use super::*;

fn assert_unit_replacement(text: &str, expected: &[&str]) {
    with_iteration_unit_evidence(text, |_, _, _, owned| {
        let codes = owned
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect::<Vec<_>>();
        assert_eq!(codes, expected, "{text}: {:?}", owned.diagnostics());
        assert_eq!(
            owned.clone().validate().is_ok(),
            expected.is_empty(),
            "{:?}",
            owned.deferred()
        );
    });
}

#[test]
fn closure_reassignment_preserves_new_capture_and_releases_old_capture() {
    for tail in [
        "val releasedOld = consume(xs)\nval used = f()\nval releasedNew = consume(ys)",
        "val used = f()\nval releasedOld = consume(xs)\nval releasedNew = consume(ys)",
    ] {
        assert_unit_replacement(
            &format!(
                "fun read(xs: List<Int>) {{}}\nfun consume(own xs: List<Int>) {{}}\nfun run(own xs: List<Int>, own ys: List<Int>) {{ var f: () -> Unit = {{ read(xs) }}\nf = ({{ read(ys) }})\n{tail} }}"
            ),
            &[],
        );
    }
    for rhs in [
        "({ read(xs) })",
        "if (flag) ({ read(xs) }) else ({ read(ys) })",
    ] {
        assert_unit_replacement(
            &format!(
                "fun read(xs: List<Int>) {{}}\nfun run(xs: List<Int>, ys: List<Int>, flag: Boolean): () -> Unit {{ var f: () -> Unit = {{}}\nf = {rhs}\nreturn f }}"
            ),
            &["L0137"],
        );
    }
}

#[test]
fn assigned_closure_retains_its_source_until_the_new_value_is_dropped() {
    use lang_frontend::{
        ownership_checking::{UnitClosureCaptureSource, UnitDropPoint, UnitDropTarget},
        type_checking::UnitExpressionId,
    };
    let text = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>) { var f: () -> Unit = {}\nf = ({ read(xs) })\nval used = f() }";
    with_iteration_unit_evidence(text, |sources, parsed, unit, owned| {
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.clone().validate().is_ok(), "{:?}", owned.deferred());
        let [capture] = owned.captures() else {
            panic!("one actual capture after replacement");
        };
        let UnitClosureCaptureSource::Symbol(source) = capture.source() else {
            panic!("expected the original parameter root");
        };
        assert_eq!(source.source_unit(), unit);
        assert_eq!(sources.slice(capture.reference_span()), Ok("xs"));
        let call = parsed
            .ast()
            .expressions()
            .iter()
            .find_map(|(id, node)| {
                (sources.slice(node.span()) == Ok("f()")).then_some(UnitExpressionId::new(unit, id))
            })
            .unwrap();
        assert_eq!(owned.call_may_dispatch(call), Some(true));
        let drops = owned
            .drops()
            .iter()
            .filter(|fact| fact.target() == UnitDropTarget::Named(source))
            .collect::<Vec<_>>();
        let [drop] = drops.as_slice() else {
            panic!("replacement must retain the source until a single actual release: {drops:?}");
        };
        assert_eq!(drop.point(), UnitDropPoint::CallReturn(call));
    });
}

#[test]
fn closure_reassignment_tracks_aliases_unused_values_and_field_escape() {
    for update in [
        "f = g\nval used = f()",
        "f = if (flag) g else g\nval used = f()",
        "f = g",
    ] {
        assert_unit_replacement(
            &format!(
                "fun read(xs: List<Int>) {{}}\nfun consume(own xs: List<Int>) {{}}\nfun run(own xs: List<Int>, flag: Boolean) {{ var f: () -> Unit = {{}}\nval g: () -> Unit = {{ read(xs) }}\n{update}\nval released = consume(xs) }}"
            ),
            &[],
        );
    }
    // The old source borrows the receiver; its immutable field place is rejected before
    // the RHS may escape. An explicitly writable receiver exercises the escape check itself.
    let field = "class Sink(var callback: () -> Unit) {}\nfun read(xs: List<Int>) {}\nfun store(sink: Sink, xs: List<Int>, flag: Boolean) { sink.callback = if (flag) ({ read(xs) }) else ({ read(xs) }) }";
    assert_unit_replacement(field, &["L0134"]);
    assert_unit_replacement(
        &field.replace("store(sink:", "store(inout sink:"),
        &["L0137"],
    );
}

#[test]
fn closure_reassignment_keeps_old_capture_until_the_entire_rhs_finishes() {
    assert_unit_replacement(
        "fun read(xs: List<Int>) {}\nfun consume(own xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) { var f: () -> Unit = { read(xs) }\nf = if (flag) { val old = f()\nval invalid = consume(xs)\nval replacement: () -> Unit = { read(ys) }\nreplacement } else ({ read(ys) })\nval used = f() }",
        &["L0135"],
    );
}

#[test]
fn replacement_cleanup_waits_for_rhs_completion_or_leaving_scope() {
    use lang_frontend::{
        ownership_checking::{UnitClosureCaptureSource, UnitDropPoint, UnitDropTarget},
        parser::Expression,
        type_checking::UnitExpressionId,
    };
    for tail in [
        "val replacement: () -> Unit = { read(ys) }\nreplacement",
        "return",
    ] {
        let text = format!(
            "fun read(xs: List<Int>) {{}}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) {{ var f: () -> Unit = {{ read(xs) }}\nf = if (flag) {{ val observed = f()\n{tail} }} else ({{ read(ys) }})\nval used = f() }}"
        );
        with_iteration_unit_evidence(&text, |sources, parsed, unit, owned| {
            assert!(
                owned.diagnostics().is_empty(),
                "{tail}: {:?}",
                owned.diagnostics()
            );
            assert!(owned.clone().validate().is_ok(), "{:?}", owned.deferred());
            let [capture] = owned
                .captures()
                .iter()
                .filter(|capture| sources.slice(capture.reference_span()) == Ok("xs"))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual original capture");
            };
            let UnitClosureCaptureSource::Symbol(source) = capture.source() else {
                panic!("the source is the original parameter");
            };
            let site = |predicate: fn(&Expression) -> bool| {
                let mut hits = parsed
                    .ast()
                    .expressions()
                    .iter()
                    .filter(|(_, node)| predicate(node.payload()));
                let (id, _) = hits.next().expect("the exact source node");
                assert!(hits.next().is_none());
                UnitExpressionId::new(unit, id)
            };
            let rhs = site(|node| matches!(node, Expression::If { .. }));
            let calls = parsed
                .ast()
                .expressions()
                .iter()
                .filter(|(_, node)| sources.slice(node.span()) == Ok("f()"))
                .map(|(id, node)| (node.span().start(), UnitExpressionId::new(unit, id)))
                .collect::<Vec<_>>();
            let [(first, rhs_call), (last, final_call)] = calls.as_slice() else {
                panic!("two source f() call sites");
            };
            assert!(first < last);
            assert_eq!(owned.call_may_dispatch(*rhs_call), Some(true));
            assert_eq!(owned.call_may_dispatch(*final_call), Some(true));

            let f_offset = text.find("var f:").unwrap() + "var ".len();
            let relevant = owned
                .drops()
                .iter()
                .filter_map(|drop| {
                    if drop.target() == UnitDropTarget::Named(source) {
                        Some((drop.point(), "source"))
                    } else if matches!(drop.target(), UnitDropTarget::Named(_))
                        && drop.value_origin().start() == f_offset
                        && sources.slice(drop.value_origin()) == Ok("f")
                    {
                        Some((drop.point(), "old environment"))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            let normal = UnitDropPoint::AfterExpression(rhs);
            let mut expected = Vec::new();
            if tail == "return" {
                let exit = UnitDropPoint::ControlTransfer(site(|node| {
                    matches!(node, Expression::Return { .. })
                }));
                expected.extend([(exit, "old environment"), (exit, "source")]);
            }
            expected.extend([(normal, "old environment"), (normal, "source")]);
            assert_eq!(
                relevant, expected,
                "never retire the old environment at the RHS call"
            );
        });
    }
}

#[test]
fn replacement_self_transfer_never_drops_the_transferred_old_value_twice() {
    use lang_frontend::{
        ownership_checking::{UnitClosureCaptureSource, UnitDropPoint, UnitDropTarget},
        type_checking::UnitExpressionId,
    };
    for rhs in ["f", "if (flag) f else f"] {
        let text = format!(
            "fun read(xs: List<Int>) {{}}\nfun run(own xs: List<Int>, flag: Boolean) {{ var f: () -> Unit = {{ read(xs) }}\nf = {rhs}\nval used = f() }}"
        );
        with_iteration_unit_evidence(&text, |sources, parsed, unit, owned| {
            assert!(
                owned.diagnostics().is_empty(),
                "{rhs}: {:?}",
                owned.diagnostics()
            );
            assert!(
                owned.clone().validate().is_ok(),
                "{rhs}: {:?}",
                owned.deferred()
            );
            let [capture] = owned.captures() else {
                panic!("one formed environment")
            };
            let UnitClosureCaptureSource::Symbol(source) = capture.source() else {
                panic!("the actual captured parameter");
            };
            let call = parsed
                .ast()
                .expressions()
                .iter()
                .find_map(|(id, node)| {
                    (sources.slice(node.span()) == Ok("f()"))
                        .then_some(UnitExpressionId::new(unit, id))
                })
                .unwrap();
            assert_eq!(owned.call_may_dispatch(call), Some(true));
            let named = owned.drops().iter().filter(|fact| {
                matches!(fact.target(), UnitDropTarget::Named(symbol) if symbol.source_unit()==unit)
            }).collect::<Vec<_>>();
            let [holder, backing] = named.as_slice() else {
                panic!("one transferred holder and one backing owner: {named:?}");
            };
            assert!(matches!(holder.target(), UnitDropTarget::Named(symbol) if symbol != source));
            let origin = sources.slice(holder.value_origin()).unwrap();
            if rhs == "f" {
                assert_eq!(origin, "f = f");
            } else {
                assert_eq!(
                    origin, "f",
                    "reuse the original environment rather than replacing it"
                );
            }
            assert_eq!(backing.target(), UnitDropTarget::Named(source));
            assert!(
                named
                    .iter()
                    .all(|fact| fact.point() == UnitDropPoint::CallReturn(call))
            );
        });
    }
}

#[test]
fn inner_loop_exit_does_not_end_an_outer_replacement_capture() {
    assert_unit_replacement(
        "fun read(xs: List<Int>) {}\nfun consume(own xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) { var f: () -> Unit = { read(xs) }\nf = if (flag) { loop { val observed = f()\nbreak }\nval invalid = consume(xs)\nval replacement: () -> Unit = { read(ys) }\nreplacement } else ({ read(ys) })\nval used = f() }",
        &["L0135"],
    );
}

#[test]
fn replacement_loop_exit_releases_the_environment_that_leaves_the_loop() {
    for (header, jump) in [
        ("loop", "break"),
        ("while (flag)", "continue"),
        ("for (_ in listOf(0))", "continue"),
    ] {
        assert_unit_replacement(
            &format!(
                "fun read(xs: List<Int>) {{}}\nfun consume(own xs: List<Int>) {{}}\nfun run(own xs: List<Int>, flag: Boolean) {{ {header} {{ var f: () -> Unit = {{ read(xs) }}\nf = if (flag) {{ val old = f()\n{jump} }} else ({{}})\nval used = f()\nbreak }}\nval released = consume(xs) }}"
            ),
            &[],
        );
    }
}

#[test]
fn nested_replacement_can_dispose_the_old_value_before_outer_rhs_finishes() {
    assert_unit_replacement(
        "fun read(xs: List<Int>) {}\nfun consume(own xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) { var f: () -> Unit = { read(xs) }\nf = if (flag) { f = ({ read(ys) })\nval released = consume(xs)\nval observed = f()\nval replacement: () -> Unit = { read(ys) }\nreplacement } else f\nval used = f() }",
        &[],
    );
}

#[test]
fn loop_exit_preserves_a_closure_held_by_another_live_environment() {
    for boundary in ["", "loop { break }\n"] {
        assert_unit_replacement(
            &format!(
                "fun read(xs: List<Int>) {{}}\nfun consume(own xs: List<Int>) {{}}\nfun run(own xs: List<Int>) {{ val f: () -> Unit = {{ read(xs) }}\nval g: () -> Unit = {{ val used = f() }}\n{boundary}val invalid = consume(xs)\nval used = g() }}"
            ),
            &["L0135"],
        );
    }
}

#[test]
fn loop_exit_releases_a_dead_capture_chain_from_the_outer_environment_inward() {
    assert_unit_replacement(
        "fun read(xs: List<Int>) {}\nfun consume(own xs: List<Int>) {}\nfun run(own xs: List<Int>, flag: Boolean) { loop { val f: () -> Unit = { read(xs) }\nvar g: () -> Unit = { val used = f() }\ng = if (flag) { val observed = g()\nbreak } else ({})\nval used = g()\nbreak }\nval released = consume(xs) }",
        &[],
    );
}

#[test]
fn replacement_saves_new_snapshot_before_old_cleanup_and_commits_it_afterward() {
    use lang_frontend::ownership_checking::{DropPoint, IterationCleanupAction as Action};
    let (sources, parsed, owned) = checked(
        "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, own zs: List<Int>, flag: Boolean) { var f: () -> Unit = { read(xs) }\nf = if (flag) { val observed = f()\nval replacement: () -> Unit = { read(ys) }\nreplacement } else { val observed = f()\nval replacement: () -> Unit = { read(zs) }\nreplacement }\nval used = f() }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    let rhs = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| {
            sources
                .slice(node.span())
                .unwrap()
                .starts_with("if (flag)")
                .then_some(id)
        })
        .unwrap();
    let actions = owned
        .cleanup_steps()
        .iter()
        .filter_map(|(point, action)| (*point == DropPoint::AfterExpression(rhs)).then_some(action))
        .collect::<Vec<_>>();
    let save = actions
        .iter()
        .position(|action| matches!(action, Action::SaveOwnerSnapshot { .. }))
        .unwrap();
    let drop_old = actions
        .iter()
        .position(|action| matches!(action, Action::Drop(_)))
        .unwrap();
    let end_capture = actions
        .iter()
        .position(|action| matches!(action, Action::EndCaptureLoan { .. }))
        .unwrap();
    let commit = actions
        .iter()
        .position(|action| matches!(action, Action::CommitOwnerSnapshot { .. }))
        .unwrap();
    assert!(
        save < drop_old && drop_old < end_capture && end_capture < commit,
        "{actions:?}"
    );
    let Action::SaveOwnerSnapshot { owner: saved, .. } = actions[save] else {
        unreachable!()
    };
    let Action::CommitOwnerSnapshot {
        owner: committed, ..
    } = actions[commit]
    else {
        unreachable!()
    };
    assert_eq!(saved, committed);
}

#[test]
fn moved_conditional_environment_slots_refer_to_the_destination_owner_value() {
    use lang_frontend::ownership_checking::{CleanupOwnerValue, DropPoint, DropTarget};
    let (sources, parsed, owned) = checked(
        "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) { var f: move () -> Unit = if (flag) (move { read(xs) }) else (move { read(ys) })\nval g = f\nval used = g() }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    let call = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| (sources.slice(node.span()).unwrap() == "g()").then_some(id))
        .unwrap();
    let slots = owned
        .drops()
        .iter()
        .filter_map(|fact| match fact.target() {
            DropTarget::Captured { owner, closure, .. }
                if fact.point() == DropPoint::CallReturn(call) =>
            {
                Some((owner, closure))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(slots.len(), 2);
    assert!(
        owned
            .drops()
            .iter()
            .filter(|fact| {
                matches!(fact.target(), DropTarget::Captured { .. })
                    && fact.point() == DropPoint::CallReturn(call)
            })
            .all(|fact| {
                let DropTarget::Captured { closure, source, .. } = fact.target() else {
                    unreachable!();
                };
                fact.capture_slot()
                    .and_then(|slot| owned.cleanup_conditions().capture_slot_value(slot))
                    .is_some_and(|layout| {
                        layout.source() == source
                            && matches!(
                                owned.cleanup_conditions().owner_value(layout.environment()),
                                Some(CleanupOwnerValue::Closure { expression, .. }) if *expression == closure
                            )
                    })
            }),
        "a saved environment retains its original slot layout"
    );
    assert_eq!(
        slots[0].0, slots[1].0,
        "both alternatives belong to the moved value"
    );
    let CleanupOwnerValue::Snapshot(snapshot) =
        owned.cleanup_conditions().owner_value(slots[0].0).unwrap()
    else {
        panic!("destination snapshot")
    };
    let source_owner = snapshot.capture_inputs()[0].owner();
    assert_ne!(
        snapshot.owner(),
        source_owner,
        "moving the saved value has an explicit source relation"
    );
    assert!(
        snapshot
            .capture_inputs()
            .iter()
            .all(|input| input.owner() == source_owner)
    );
    let source = owned
        .cleanup_conditions()
        .owner_snapshot(source_owner)
        .unwrap();
    for input in source.capture_inputs() {
        let CleanupOwnerValue::Closure { expression, .. } = owned
            .cleanup_conditions()
            .owner_value(input.owner())
            .unwrap()
        else {
            panic!("original environment")
        };
        assert!(slots.iter().any(|(_, closure)| closure == expression));
    }
    assert_eq!(source.capture_inputs().len(), 2);
}

#[test]
fn snapshot_binds_the_full_rhs_even_when_its_capture_origin_is_opaque() {
    use lang_frontend::ownership_checking::{CleanupCondition, IterationCleanupAction as Action};
    let (sources, parsed, owned) = checked(
        "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own cb: move () -> Unit, flag: Boolean) { val f: move () -> Unit = if (flag) (move { read(xs) }) else cb\nval used = f() }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    let (
        _,
        Action::SaveOwnerSnapshot {
            owner,
            value,
            condition,
        },
    ) = owned
        .cleanup_steps()
        .iter()
        .find(|(_, action)| matches!(action, Action::SaveOwnerSnapshot { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    assert!(condition.is_none(), "both arms reach the save");
    let snapshot = owned.cleanup_conditions().owner_snapshot(*owner).unwrap();
    assert_eq!(snapshot.value(), *value);
    assert_eq!(
        sources
            .slice(parsed.ast().expressions().get(*value).unwrap().span())
            .unwrap(),
        "if (flag) (move { read(xs) }) else cb"
    );
    assert_eq!(snapshot.capture_inputs().len(), 1);
    let CleanupCondition::Choice { branches, .. } = owned
        .cleanup_conditions()
        .get(snapshot.capture_inputs()[0].condition())
        .unwrap()
    else {
        panic!("conditional provenance")
    };
    for (arm, expected) in [CleanupCondition::Always, CleanupCondition::Never]
        .iter()
        .enumerate()
    {
        assert_eq!(
            owned.cleanup_conditions().get(branches[arm]).unwrap(),
            expected
        );
        // The opaque arm has no local capture provenance, but still binds the complete RHS value.
        assert_eq!(snapshot.value(), *value);
    }
}

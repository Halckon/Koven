//! 直接或经不可变局部保存的短路结果控制 if。两次分支并非彼此独立。
use super::{
    Edge, Evidence, Op, TypeClass, call_cleanup, call_graph, check_paths, conditional, flow_flags,
    flow_paths, host,
    short_circuit::{guarded, saved, source, with_guards},
    trace,
};
use call_graph::Guard;

#[test]
fn saved_short_guard_distinguishes_the_initializer_read_and_if() -> Result<(), String> {
    use lang_frontend::ownership_checking::OwnershipDeferredReason::ResourceLifetime;
    for text in [
        source("val result = flag && take(unrelated)\n    if (result) consume(original)"),
        source("val result = flag || take(original)\n    if (result) consume(unrelated)"),
        saved("||", false, true),
    ] {
        call_graph::with_source(&text, |unit| {
            let body = unit.function("atJoin")?;
            let graph = body.project()?;
            let [init, read] = graph.blocks[3].steps.as_slice() else {
                return Err("expected initialization and condition read at the join".into());
            };
            let branch = graph.blocks[6].steps[0].id;
            assert_eq!(graph.blocks[3].guard, Some(Guard::Truth(read.id)));
            let cleanup = call_cleanup::project(unit, "atJoin")?;
            assert_eq!(cleanup.input.blocks[3].span, host::bytes(read.span));
            assert_ne!(init.id, read.id);
            check_paths(unit, "atJoin", &graph, &cleanup)?;
            // 两条普通延后记录不属于局部的读取位置。
            let owned = unit.observe()?;
            assert!(
                owned
                    .deferred()
                    .iter()
                    .map(|row| (row.expression(), row.reason()))
                    .eq([(init.id, ResourceLifetime), (branch, ResourceLifetime)])
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_saved_guard_cannot_read_the_parameter_another_local_or_an_overwrite() -> Result<(), String> {
    let text = saved("&&", true, false);
    let other = text.replace("val chosen", "val other = flag\n    val chosen");
    let mutable = text.replace("val chosen", "var chosen");
    for candidate in [
        text.replace("if (chosen)", "if (flag)"),
        other.replace("if (chosen)", "if (other)"),
        mutable.replace("if (chosen)", "chosen = flag\n    if (chosen)"),
        mutable,
        text.replace("if (chosen)", "val alias = chosen\n    if (alias)"),
        text.replace("if (chosen)", "println(\"gap\")\n    if (chosen)"),
        text.replace("Boolean = true", "Boolean = item.name == \"unrelated\""),
        text.replace("own item", "borrow item"),
        text.replace("take(unrelated)", "take(original)"),
    ] {
        call_graph::with_source(&candidate, |unit| {
            let body = unit.function("atJoin")?;
            let graph = body.project()?;
            body.verify(&graph)?;
            assert!(
                crate::guarded::inspect(&body, &graph).is_err(),
                "{candidate}"
            );
            assert!(
                conditional::reference(&body, &graph).is_err(),
                "B05 {candidate}"
            );
            assert!(
                call_cleanup::lower(unit, "atJoin").is_err(),
                "B06 {candidate}"
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_saved_guard_cannot_be_copied_or_reassigned_after_the_branch() -> Result<(), String> {
    for suffix in [
        "val alias = chosen",
        "var alias = chosen",
        "var x = flag\n    x = chosen",
        "var x = true",
        "val other = flag",
    ] {
        let text = saved("&&", true, false).replace("println(\"join\")", suffix);
        call_graph::with_source(&text, |unit| {
            let body = unit.function("atJoin")?;
            let graph = body.project()?;
            body.verify(&graph)?;
            assert!(conditional::reference(&body, &graph).is_err(), "{suffix}");
            assert!(
                call_cleanup::project(unit, "atJoin").is_err(),
                "B06 {suffix}"
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_forged_boolean_or_read_cannot_redirect_the_saved_guard() -> Result<(), String> {
    for op in ["&&", "||"] {
        for result in [false, true] {
            let opposite = call_graph::with_source(&saved(op, !result, true), |unit| {
                Ok(call_cleanup::project(unit, "atJoin")?.reachable)
            })?;
            call_graph::with_source(&saved(op, result, true), |unit| {
                let body = unit.function("atJoin")?;
                let graph = body.project()?;
                let mut cleanup = call_cleanup::project(unit, "atJoin")?;
                let init = &graph.blocks[3].steps[0];
                let mut wrong = graph.clone();
                wrong.blocks[3].guard = Some(Guard::Truth(init.id));
                assert!(body.verify(&wrong).is_err());
                // 另一份声明给出相反结果。两条路径都在本图内，只有源码身份能排除它们。
                assert_ne!(opposite, cleanup.reachable);
                let original = std::mem::replace(&mut cleanup.reachable, opposite);
                assert_eq!(
                    check_paths(unit, "atJoin", &graph, &cleanup).unwrap_err(),
                    "A06: different paths or static handoffs"
                );
                cleanup.reachable = original;
                let mut candidate = call_cleanup::lower(unit, "atJoin")?;
                candidate.input.blocks[3].span = host::bytes(init.span);
                assert!(candidate.resolve_bindings().is_err());
                cleanup.input = candidate.input;
                assert_eq!(
                    check_paths(unit, "atJoin", &graph, &cleanup).unwrap_err(),
                    "A06: different guard or arm order"
                );
                Ok(())
            })?;
        }
    }
    Ok(())
}

#[test]
fn renumbering_verified_blocks_preserves_static_and_dynamic_handoffs() -> Result<(), String> {
    for (text, a, b) in [
        (call_cleanup::exclusive(), 1, 2),
        (guarded("&&", false), 1, 4),
        (guarded("||", true), 2, 4),
        (saved("&&", true, false), 1, 4),
        (saved("||", false, true), 2, 4),
        (saved("&&", false, true), 0, 6),
        (saved("||", true, false), 0, 6),
    ] {
        call_graph::with_source(&text, |unit| {
            let body = unit.function("atJoin")?;
            let graph = body.project()?;
            let before = conditional::reference(&body, &graph)?;
            let mut cleanup = call_cleanup::project(unit, "atJoin")?;
            let expected = check_paths(unit, "atJoin", &graph, &cleanup)?;

            // 同步置换两张图和所有入边，源码真、假臂及各自调用点不变。
            let rename = |id| {
                if id == a {
                    b
                } else if id == b {
                    a
                } else {
                    id
                }
            };
            let mut candidate = call_cleanup::lower(unit, "atJoin")?;
            let graph = candidate.swap_blocks(a, b).clone();
            body.verify(&graph)?;
            let after = conditional::reference(&body, &graph)?;
            let owned = unit.observe()?;
            assert_eq!(after.verify(unit, &owned), before.verify(unit, &owned));
            assert_eq!(after.calls.events, before.calls.events);

            let (_, deliveries) = candidate.resolve_bindings()?;
            cleanup.deliveries = deliveries;
            cleanup.input = candidate.input;
            cleanup.declarations = candidate.declarations;
            if let Some(paths) = cleanup.reachable.take() {
                cleanup.reachable = Some(
                    paths
                        .into_iter()
                        .map(|p| p.into_iter().map(rename).collect())
                        .collect(),
                );
            }
            cleanup.traces = trace::all_returns(&cleanup.input).unwrap();
            assert_eq!(check_paths(unit, "atJoin", &graph, &cleanup)?, expected);
            // 候选真的倒置静态交付次序时仍须拒绝。
            cleanup.deliveries.swap(0, 1);
            assert!(check_paths(unit, "atJoin", &graph, &cleanup).is_err());
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_candidate_flag_cannot_overrule_the_source_binding() -> Result<(), String> {
    for (slot, name) in ["original", "unrelated"].into_iter().enumerate() {
        for keyword in ["val", "var"] {
            let text =
                guarded("&&", true).replace(&format!("val {name}"), &format!("{keyword} {name}"));
            call_graph::with_source(&text, |unit| {
                let mut candidate = call_cleanup::lower(unit, "atJoin")?;
                assert_eq!(candidate.resolve_bindings().is_ok(), keyword == "val");
                candidate.input.locals[slot].mutable = keyword == "val";
                assert!(candidate.resolve_bindings().is_err(), "{keyword} {name}");
                Ok(())
            })?;
        }
    }
    Ok(())
}

#[test]
fn guard_uses_the_selected_predicate_with_a_same_signature_alternative() -> Result<(), String> {
    for op in ["&&", "||"] {
        for result in [false, true] {
            // 更名并交换两个根。原函数名现在属于同签名且结果相反的声明。
            let text = guarded(op, result)
                .replace("take(unrelated)", "choose(original)")
                .replace("fun take", "fun choose")
                .replace("consume(original)", "consume(unrelated)")
                + &format!("\nfun take(own value: Resource): Boolean = {}\n", !result);
            call_graph::with_source(&text, |unit| {
                let body = unit.function("atJoin")?;
                let graph = body.project()?;
                let cleanup = call_cleanup::project(unit, "atJoin")?;
                let rhs = if op == "&&" { 1 } else { 2 };
                let called = [0, rhs, 3, if result { 4 } else { 5 }, 6];
                assert!(cleanup.reachable.as_ref().unwrap().contains(&called[..]));
                let moved = cleanup.traces[&called[..]][0];
                assert_eq!((moved.owner, moved.instance.site.init_index), (0, 0));
                assert_eq!(moved.disposition, trace::Disposition::Own { argument: 0 });
                assert_eq!(
                    check_paths(unit, "atJoin", &graph, &cleanup)?,
                    (
                        Evidence::DeliveriesOnly,
                        call_cleanup::Comparison::Deferred {
                            deliveries: 2,
                            drops: 0,
                            conditional: 2,
                            unpublished: 0,
                        }
                    )
                );
                Ok(())
            })?;
        }
    }
    Ok(())
}

#[test]
fn unreachable_paths_cannot_fill_a_missing_return_or_hide_a_missing_action() -> Result<(), String> {
    for op in ["&&", "||"] {
        for result in [false, true] {
            with_guards(op, result, |unit| {
                let graph = unit.function("atJoin")?.project()?;
                let mut cleanup = call_cleanup::project(unit, "atJoin")?;
                check_paths(unit, "atJoin", &graph, &cleanup)?;
                let actual = cleanup.reachable.as_ref().unwrap().clone();
                let impossible = cleanup
                    .traces
                    .keys()
                    .find(|p| !actual.contains(*p))
                    .unwrap()
                    .clone();
                for path in &actual {
                    let paths = cleanup.reachable.as_mut().unwrap();
                    assert!(paths.remove(path));
                    assert!(check_paths(unit, "atJoin", &graph, &cleanup).is_err());
                    // 数量相同，替换路径也能通过单独的图重放。
                    cleanup
                        .reachable
                        .as_mut()
                        .unwrap()
                        .insert(impossible.clone());
                    assert!(check_paths(unit, "atJoin", &graph, &cleanup).is_err());
                    cleanup.reachable = Some(actual.clone());
                    let original = cleanup.traces.remove(path).unwrap();
                    assert!(check_paths(unit, "atJoin", &graph, &cleanup).is_err());
                    assert_eq!(original.len(), 2);
                    for actions in [
                        vec![original[0]],
                        vec![original[1]],
                        vec![original[1], original[0]],
                    ] {
                        cleanup.traces.insert(path.clone(), actions);
                        assert_eq!(
                            check_paths(unit, "atJoin", &graph, &cleanup).unwrap_err(),
                            "A06: different instance or path disposition"
                        );
                    }
                    cleanup.traces.insert(path.clone(), original);
                }
                // 不可达的结构路径也属于 C03 的静态计划校验范围。
                cleanup.traces.remove(&impossible);
                assert!(check_paths(unit, "atJoin", &graph, &cleanup).is_err());
                Ok(())
            })?;
        }
    }
    Ok(())
}

#[test]
fn replaying_another_graph_cannot_replace_the_guard_or_handoff() -> Result<(), String> {
    for (op, rhs, skip) in [("&&", 1, 2), ("||", 2, 1)] {
        let text = guarded(op, false) + "\nfun another(own value: Resource): Boolean = true\n";
        call_graph::with_source(&text, |unit| {
            let graph = unit.function("atJoin")?.project()?;
            let mut cleanup = call_cleanup::project(unit, "atJoin")?;
            for id in [0, 3] {
                let mut changed = graph.clone();
                let Edge::Branch(a, b) = graph.blocks[id].edge else {
                    unreachable!()
                };
                changed.blocks[id].edge = Edge::Branch(b, a);
                assert!(check_paths(unit, "atJoin", &changed, &cleanup).is_err());
            }
            for fault in [
                "left",
                "right",
                "guard",
                "roots",
                "callee",
                "missing",
                "moved",
                "exit",
                "type",
                "mutable",
                "extra-callee",
            ] {
                let mut candidate = call_cleanup::lower(unit, "atJoin")?;
                let input = &mut candidate.input;
                match fault {
                    "left" => input.blocks[0].edge = Edge::Branch(2, 1),
                    "right" => input.blocks[3].edge = Edge::Branch(5, 4),
                    "guard" => input.blocks[3].span = input.blocks[0].span,
                    "roots" => {
                        for block in [rhs, 4] {
                            let Op::CallUnit { arguments, .. } =
                                &mut input.blocks[block].statements[0].op
                            else {
                                return Err("expected one handoff".into());
                            };
                            arguments[0].local = 1 - arguments[0].local;
                        }
                    }
                    "callee" => {
                        candidate.declarations[0] = unit.function("another")?.declaration().id()
                    }
                    "missing" => input.blocks[4].statements.clear(),
                    "moved" => input.blocks.swap(rhs, skip),
                    "exit" => input.blocks[6].span = input.blocks[0].span,
                    "type" => {
                        input.types.push(TypeClass::LexicalResource);
                        input.locals[1].ty = 1;
                        input.callees[0][0].ty = 1;
                    }
                    "mutable" => input.locals[1].mutable = true,
                    "extra-callee" => {
                        input.callees.push(input.callees[0].clone());
                        candidate
                            .declarations
                            .push(unit.function("another")?.declaration().id());
                    }
                    _ => unreachable!(),
                }
                cleanup.traces = trace::all_returns(input).unwrap();
                flow_paths::verify_bounded_returns(
                    input,
                    &flow_flags(input).unwrap(),
                    &cleanup.traces,
                )
                .unwrap();
                assert!(candidate.resolve_bindings().is_err(), "B06 {fault}");
                cleanup.input = candidate.input;
                cleanup.declarations = candidate.declarations;
                assert!(
                    check_paths(unit, "atJoin", &graph, &cleanup).is_err(),
                    "A06 {fault}"
                );
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn unknown_results_and_complex_guards_do_not_become_constant_paths() -> Result<(), String> {
    let base = guarded("&&", true);
    for text in [
        base.replace("Boolean = true", "Boolean = item.name == \"unrelated\""),
        base.replace("own item", "borrow item"),
        base.replace("take(unrelated)", "take(original)"),
        base.replace("flag &&", "!flag &&"),
        base.replace("take(unrelated)", "take(make())")
            + "\nfun make(): Resource = Resource(\"temp\")\n",
        source("if (flag && true) { consume(original) }"),
        source("if (flag || take(original)) { consume(unrelated) } else { println(\"else\") }"),
        source("val result = flag && take(unrelated)\n    if (flag) consume(original)"),
    ] {
        call_graph::with_source(&text, |unit| {
            let body = unit.function("atJoin")?;
            let graph = body.project()?;
            body.verify(&graph)?;
            assert!(conditional::reference(&body, &graph).is_err(), "B05 {text}");
            assert!(call_cleanup::project(unit, "atJoin").is_err(), "B06 {text}");
            Ok(())
        })?;
    }
    Ok(())
}

//! 同一份解构同时交给逐路径检查和整图检查，区分字段身份、绑定槽与构造来源。
mod dual;

use super::{Outcome, check, construction, spot};
use crate::field_input::structural::join::{Projection, from_source};
use koven_offline_kernel::{
    Failure, cleanup,
    cleanup::trace::Disposition,
    graph,
    input::{Edge, Op},
    ownership,
};

fn source(pattern: &str, body: &str) -> String {
    construction::source(
        pattern,
        "second = b(), first = a()",
        &format!("    {body}\n"),
    )
    .replace("fun probe()", "fun probe(flag: Boolean)")
    .replace("    probe()", "    probe(true)\n    probe(false)")
}

#[test]
fn only_fields_remaining_on_one_path_need_flags() {
    for (pattern, order) in [("first, second", [0, 1]), ("second, first", [1, 0])] {
        let both = vec![order[1], order[0]];
        // 预期按字段编号列出真、假两路的退出析构；两者都存活时逆绑定序。
        for (body, drops) in [
            ("if (flag) { take(first) }", [vec![1], both.clone()]),
            ("if (flag) { take(first) } else {}", [vec![1], both]),
            (
                "if (flag) { take(first) } else { take(second) }",
                [vec![1], vec![0]],
            ),
            (
                "if (flag) { take(first) } else { take(first) }",
                [vec![1], vec![1]],
            ),
            (
                "if (flag) { take(first) }\n    take(second)",
                [vec![], vec![0]],
            ),
            (
                "if (flag) { take(first) } else {}\n    take(second)",
                [vec![], vec![0]],
            ),
            (
                "if (flag) {} else { take(second) }\n    take(first)",
                [vec![1], vec![]],
            ),
        ] {
            let text = source(pattern, body);
            let p = from_source(&text, "probe").unwrap();
            assert_eq!(
                p.origins,
                [
                    spot(&text, "first = ", "a()"),
                    spot(&text, "second = ", "b()")
                ]
            );
            let blocks = &p.graph.blocks;
            assert!(matches!(blocks[0].edge, Edge::Branch(1, 2)));
            for (local, field) in order.into_iter().enumerate() {
                let init = &blocks[0].statements[local];
                assert!(matches!(init.op, Op::Init(id) if id == local));
                assert_eq!(init.span, p.origins[field]);
            }
            let checked = ownership::analyze(graph::validate(p.graph).unwrap()).unwrap();
            let flags = cleanup::return_flags(&checked).unwrap().flags;
            for (local, field) in order.into_iter().enumerate() {
                assert_eq!(
                    flags.contains(&local),
                    drops[0].contains(&field) != drops[1].contains(&field),
                    "{body}"
                );
            }
            let input = checked.graph().input();
            let traces = cleanup::trace::all_returns(input).unwrap();
            assert_eq!(traces.len(), 2);
            for (i, path) in p.paths.iter().enumerate() {
                assert_eq!(path.bindings, order);
                let route = [0, i + 1, 3];
                let mut handoffs = Vec::new();
                let mut returned = Vec::new();
                for event in &traces[route.as_slice()] {
                    let site = event.instance.site;
                    assert_eq!((site.block, site.init_index), (0, event.owner));
                    let field = order[event.owner];
                    match event.disposition {
                        Disposition::Own { argument: 0 } => {
                            let block = route[event.step];
                            let stmt = &input.blocks[block].statements[event.statement];
                            let Op::CallUnit { arguments, .. } = &stmt.op else {
                                panic!("expected handoff")
                            };
                            let prefix = match block {
                                1 => "if (flag) { take(",
                                2 => "else { take(",
                                3 => "\n    take(",
                                _ => panic!("unexpected handoff block"),
                            };
                            let span = spot(&text, prefix, ["first", "second"][field]);
                            assert_eq!(arguments[0].span, span);
                            handoffs.push((field, span));
                        }
                        Disposition::Return => returned.push(field),
                        _ => panic!("unexpected resource event: {event:?}"),
                    }
                }
                assert_eq!(returned, drops[i], "{body}");
                assert_eq!(
                    check(path),
                    Ok(Outcome::Accepted {
                        handoffs,
                        drops: returned
                    }),
                    "{body}"
                );
            }
        }
    }
}

#[test]
fn a_failed_suffix_has_a_unique_prior_move_only_when_the_failing_paths_agree() {
    for (pattern, first) in [("first, second", 0), ("second, first", 1)] {
        for (body, name, fails) in [
            (
                "if (flag) { take(first) }\n    take(first)",
                "first",
                [true, false],
            ),
            (
                "if (flag) { take(first) } else {}\n    take(first)",
                "first",
                [true, false],
            ),
            (
                "if (flag) { take(first) } else { take(second) }\n    take(first)",
                "first",
                [true, false],
            ),
            (
                "if (flag) { take(first) } else { take(second) }\n    take(second)",
                "second",
                [false, true],
            ),
            (
                "if (flag) { take(first) } else { take(first) }\n    take(first)",
                "first",
                [true, true],
            ),
            (
                "if (flag) { take(first) } else { return }\n    take(first)",
                "first",
                [true, false],
            ),
            (
                "if (flag) { take(first) } else {\n        take(first)\n        return\n    }\n    take(first)\n    return",
                "first",
                [true, false],
            ),
            (
                "if (flag) {\n        take(first)\n        return\n    } else { take(first) }\n    take(first)\n    return",
                "first",
                [false, true],
            ),
        ] {
            let text = source(pattern, body);
            let p = from_source(&text, "probe").unwrap();
            let primary = spot(&text, "\n    take(", name);
            let parameter = Some(spot(&text, "fun take(", "own item: Resource"));
            let mut origins = Vec::new();
            for (i, failed) in fails.into_iter().enumerate() {
                let result = check(&p.paths[i]).unwrap();
                if failed {
                    let origin = spot(&text, ["if (flag) { take(", "else { take("][i], name);
                    assert_eq!(
                        result,
                        Outcome::Rejected {
                            primary,
                            origin,
                            parameter
                        }
                    );
                    origins.push(origin);
                } else {
                    assert!(matches!(result, Outcome::Accepted { .. }));
                }
            }
            assert_eq!(
                ownership::unique_prior_move(&p.graph),
                Ok((origins.len() == 1).then_some(origins[0]))
            );
            assert_eq!(
                ownership::analyze(graph::validate(p.graph).unwrap()).unwrap_err(),
                Failure::Reject {
                    code: "MOVE_UNAVAILABLE",
                    local: if name == "first" { first } else { 1 - first },
                    span: primary,
                    conflict: None,
                }
            );
        }
    }
}

#[test]
fn unsupported_parts_reject_the_whole_projection_even_after_an_invalid_move() {
    let text = source(
        "first, second",
        "if (flag) { take(first) } else {}\n    take(first)",
    );
    for invalid in [
        text.replace("if (flag)", "if (true)"),
        text.replace("    val (", "    println(\"before\")\n    val ("),
        text.replace("if (flag)", "println(\"before\")\n    if (flag)"),
        text.replace("else {}", "else { if (flag) { take(second) } }"),
        text.replace("else {}", "else { take((second)) }"),
        text.replace("else {}", "else { take(first)\n        take(second) }"),
        text.replace(
            "\n    take(first)\n",
            "\n    take(first)\n    take(second)\n",
        ),
        text.replace("own item", "borrow item"),
        text.replace(
            "own item: Resource",
            "own item: Resource, own other: Resource, own last: Resource",
        )
        .replace("take(first)", "take(first, second, first)"),
        text.replace(
            "own item: Resource",
            "own item: Resource, borrow other: Resource",
        )
        .replace("take(first)", "take(first, second)"),
        text.replace("val second: Resource", "val second: Int")
            .replace("second = b()", "second = 1"),
        text.replace(
            "value class Pair",
            "class Other(val n: Int) { deinit() { println(\"other\") } }\nvalue class Pair",
        )
        .replace("val second: Resource", "val second: Other")
        .replace("second = b()", "second = Other(1)"),
        text.replace(" { deinit() { println(this.name) } }", " {}"),
        text.replace(" = Pair(second = b(), first = a())", " = make()")
            .replace(
                "fun probe",
                "fun make(): Pair { return Pair(a(), b()) }\nfun probe",
            ),
    ] {
        crate::host::with_source(&invalid, |_, _, _| Ok(())).unwrap();
        assert!(from_source(&invalid, "probe").is_err(), "{invalid}");
    }
}

#[test]
fn a_join_flag_must_be_cleared_when_the_branch_delivers_its_binding() {
    let text = source("second, first", "if (flag) { take(first) } else {}");
    let projection = from_source(&text, "probe").unwrap();
    let checked = ownership::analyze(graph::validate(projection.graph).unwrap()).unwrap();
    let input = checked.graph().input();
    let mut plan = cleanup::return_flags(&checked).unwrap();
    assert_eq!(crate::python_replay::verify_flags(input, &plan), "accept");
    plan.writes.remove(&1).unwrap();
    let error = crate::python_replay::verify_flags(input, &plan);
    assert!(error.starts_with("DOUBLE_DROP:"), "{error}");
}

#[test]
fn a_final_bare_return_anchors_the_same_join_obligations() {
    for body in [
        "if (flag) {} else {}",
        "if (flag) { take(first) } else {}",
        "if (flag) { take(first) } else { take(first) }",
        "if (flag) { take(first) } else {}\n    take(second)",
    ] {
        let text = source("second, first", body);
        let implicit = from_source(&text, "probe").unwrap();
        let end = text.find(body).unwrap() + body.len();
        assert_eq!(implicit.graph.blocks[3].span, super::site(end, end));
        let text = source("second, first", &format!("{body}\n    return"));
        let explicit = from_source(&text, "probe").unwrap();
        assert_eq!(
            explicit.graph.blocks[3].span,
            spot(&text, &format!("{body}\n    "), "return")
        );
        let obligations = |p: Projection| {
            let checked = ownership::analyze(graph::validate(p.graph).unwrap()).unwrap();
            (
                cleanup::return_flags(&checked).unwrap(),
                cleanup::trace::all_returns(checked.graph().input()).unwrap(),
                p.paths.each_ref().map(|path| check(path).unwrap()),
            )
        };
        let expected = obligations(implicit);
        assert_eq!(expected, obligations(explicit), "{body}");
        if body == "if (flag) {} else {}" {
            for outcome in expected.2 {
                assert_eq!(
                    outcome,
                    Outcome::Accepted {
                        handoffs: vec![],
                        drops: vec![0, 1]
                    }
                );
            }
        }
    }
}

#[test]
fn the_exit_does_not_mask_a_move_or_accept_other_returns() {
    let body = "if (flag) { take(first) } else {}\n    take(first)\n    return";
    let text = source("second, first", body);
    let p = from_source(&text, "probe").unwrap();
    let primary = spot(&text, "\n    take(", "first");
    assert_eq!(
        ownership::analyze(graph::validate(p.graph).unwrap()).unwrap_err(),
        Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 1,
            span: primary,
            conflict: None
        }
    );
    for invalid in [
        text.replace("{ take(first) } else {}", "{ return } else { return }"),
        text.replace("else {}", "else { return\n        take(second) }"),
        text.replace("    return\n", "    return\n    take(second)\n"),
        text.replace("    return\n", "    return\n    return\n"),
        text.replace("    return\n", "    take(second)\n    return\n"),
    ] {
        crate::host::with_source(&invalid, |_, _, _| Ok(())).unwrap();
        assert!(from_source(&invalid, "probe").is_err(), "{invalid}");
    }
}

#[test]
fn only_the_continuing_arm_reaches_the_suffix_and_each_exit_drops_its_own_resources() {
    for (pattern, order) in [("first, second", [0, 1]), ("second, first", [1, 0])] {
        let arm = "{\n        take(first)\n        return\n    }";
        for (branch, early) in [
            (format!("if (flag) {arm}"), 0),
            (format!("if (flag) {arm} else {{}}"), 0),
            (format!("if (flag) {{}} else {arm}"), 1),
        ] {
            for suffix in ["", "    take(first)\n"] {
                let text = source(pattern, &format!("{branch}\n{suffix}    return"));
                let p = from_source(&text, "probe").unwrap();
                let stop = early + 1;
                let blocks = &p.graph.blocks;
                assert!(matches!(blocks[stop].edge, Edge::Return));
                assert!(matches!(blocks[2 - early].edge, Edge::Goto(3)));
                assert_eq!(
                    blocks[stop].span,
                    spot(&text, "take(first)\n        ", "return")
                );
                assert_eq!(
                    blocks[3].span,
                    spot(&text, &format!("{branch}\n{suffix}    "), "return")
                );
                let checked = ownership::analyze(graph::validate(p.graph).unwrap()).unwrap();
                let input = checked.graph().input();
                let traces = cleanup::trace::all_returns(input).unwrap();
                assert_eq!(traces.len(), 2);
                let mut plan = cleanup::return_flags(&checked).unwrap();
                assert!(plan.flags.is_empty() && plan.writes.is_empty());
                for (path, exit, call) in [
                    (early, stop, Some("\n        take(")),
                    (1 - early, 3, (!suffix.is_empty()).then_some("\n    take(")),
                ] {
                    let drops = if call.is_some() {
                        vec![1]
                    } else {
                        vec![order[1], order[0]]
                    };
                    let handoffs = call
                        .into_iter()
                        .map(|prefix| (0, spot(&text, prefix, "first")))
                        .collect();
                    let mut fields = Vec::new();
                    for slot in &plan.returns[&exit] {
                        assert!(slot.always_owned);
                        assert_eq!(
                            slot.origins,
                            [cleanup::ResourceId {
                                block: 0,
                                init_index: slot.owner
                            }]
                            .into()
                        );
                        fields.push(order[slot.owner]);
                    }
                    assert_eq!(fields, drops);
                    let route = if path == early {
                        vec![0, stop]
                    } else {
                        vec![0, path + 1, 3]
                    };
                    let returned: Vec<_> = traces[&route]
                        .iter()
                        .filter(|event| matches!(event.disposition, Disposition::Return))
                        .map(|event| order[event.owner])
                        .collect();
                    assert_eq!(returned, drops);
                    assert_eq!(
                        check(&p.paths[path]),
                        Ok(Outcome::Accepted { handoffs, drops })
                    );
                }
                // 选一个双出口样例跨实现核对，其他组合已逐路径核验。
                if order != [1, 0] || early != 1 || !suffix.is_empty() {
                    continue;
                }
                assert_eq!(crate::python_replay::verify_flags(input, &plan), "accept");
                plan.returns.get_mut(&stop).unwrap().pop().unwrap();
                let error = crate::python_replay::verify_flags(input, &plan);
                assert!(
                    error.starts_with(&format!("LEAK_ON_RETURN: {stop}/")),
                    "{error}"
                );
            }
        }
    }
}

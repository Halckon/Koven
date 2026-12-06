use super::{FRESH, INITIAL, REPLACE, SOURCE, host, project};
use koven_offline_kernel::{
    Failure,
    cleanup::{
        FlagWrite, flow_flags,
        trace::{self, Disposition::*, Instance},
    },
    input::{Op, Span},
    ownership::unique_prior_move,
};

fn source(branch: &str) -> String {
    SOURCE.replace(
        REPLACE,
        &format!("val fresh = Resource(\"next\")\n        {branch}"),
    )
}

// 递增后的 round 只在最后一轮等于 limit。零轮直接走出口。
fn path(limit: usize) -> Vec<usize> {
    let mut blocks = vec![0, 1];
    for round in 1..=limit {
        blocks.extend([2, if round < limit { 4 } else { 5 }, 6, 1]);
    }
    blocks.push(3);
    blocks
}

#[test]
fn a_conditional_handoff_closes_the_iteration_slot_only_on_the_retaining_arm() {
    let initial = Instance {
        site: INITIAL,
        occurrence: 1,
    };
    let fresh = |occurrence| Instance {
        site: FRESH,
        occurrence,
    };
    let write = |statement, owned| FlagWrite {
        statement,
        owner: 1,
        owned,
    };
    for (branch, handoff) in [
        ("if (round < limit) { original = fresh }", 4),
        ("if (round < limit) {} else { original = fresh }", 5),
    ] {
        let input = project(&source(branch), "observe").unwrap();
        let plan = flow_flags(&input).unwrap();
        assert_eq!(plan.flags, [1].into());
        assert_eq!(
            plan.writes,
            [
                (2, vec![write(1, true)]),
                (handoff, vec![write(0, false)]),
                (6, vec![write(0, false)]),
            ]
            .into()
        );
        assert_eq!(plan.storage_ends.len(), 1);
        let local = &plan.storage_ends[&(6, 0)];
        assert_eq!(local.owner, 1);
        assert!(!local.always_owned);
        assert_eq!(local.origins, [FRESH].into());
        let root = &plan.overwrites[&(handoff, 0)];
        assert!(root.always_owned);
        assert_eq!(root.origins, [INITIAL, FRESH].into());
        assert_eq!(plan.returns[&3], std::slice::from_ref(root));

        let replay = trace::Replay::new(&input).unwrap();
        for limit in 0..=3 {
            let actual: Vec<_> = replay
                .replay(&path(limit))
                .unwrap()
                .into_iter()
                .map(|event| (event.disposition, event.owner, event.instance))
                .collect();
            let mut retained = initial;
            let mut expected = Vec::new();
            for round in 1..=limit {
                let moves = if handoff == 4 {
                    round < limit
                } else {
                    round == limit
                };
                if moves {
                    expected.push((Overwrite, 0, retained));
                    retained = fresh(round);
                } else {
                    expected.push((StorageDead, 1, fresh(round)));
                }
            }
            expected.push((Return, 0, retained));
            assert_eq!(actual, expected, "{branch}, limit={limit}");
        }
    }
}

#[test]
fn the_common_suffix_runs_before_close_and_sees_moves_from_either_arm() {
    let text =
        source("if (round < limit) { consume(fresh) }\n        original = Resource(\"after\")");
    let input = project(&text, "observe").unwrap();
    let plan = flow_flags(&input).unwrap();
    assert!(plan.overwrites.contains_key(&(6, 0)));
    assert!(!plan.storage_ends[&(6, 1)].always_owned);
    let events = trace::replay(&input, &path(2)).unwrap();
    assert_eq!(
        events.iter().map(|e| e.disposition).collect::<Vec<_>>(),
        [
            Own { argument: 0 },
            Overwrite,
            Overwrite,
            StorageDead,
            Return
        ]
    );

    for branch in [
        "if (round < limit) { consume(fresh) }",
        "if (round < limit) {} else { consume(fresh) }",
    ] {
        let text = source(&format!("{branch}\n        consume(fresh)"));
        let input = project(&text, "observe").unwrap();
        let span = |start| Span {
            start,
            end: start + "fresh".len(),
        };
        let current = text.rfind("fresh").unwrap();
        let prior = text.find("consume(fresh)").unwrap() + "consume(".len();
        assert_eq!(
            flow_flags(&input).unwrap_err(),
            Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 1,
                span: span(current),
                conflict: None,
            }
        );
        assert_eq!(unique_prior_move(&input).unwrap(), Some(span(prior)));
    }
}

#[test]
fn neither_arm_can_hide_an_unmodeled_effect_or_a_different_guard() {
    for branch in [
        "if (limit < round) { consume(fresh) }",
        "if (round <= limit) { consume(fresh) }",
        "if (round < limit) { round = 0 }",
        "if (round < limit) {} else { break }",
        "if (round < limit) { continue }",
        "if (round < limit) { return\n            consume(fresh) }",
        "if (round < limit) { return } else { return }",
        "if (round < limit) {}\n        return",
        "if (round < limit) { var inner = fresh }",
        "if (round < limit) {} else { var inner = fresh }",
        "if (round < limit) {}\n        var late = fresh",
        "if (round < limit) { if (round < limit) { consume(fresh) } }",
        "if (round < limit) {}\n        if (round < limit) {}",
    ] {
        let text = source(branch);
        host::with_source(&text, |_, _, _| Ok(())).unwrap();
        assert!(project(&text, "observe").is_err(), "{branch}");
    }
}

#[test]
fn both_arms_can_empty_the_local_without_a_drop_flag() {
    for (yes, no, first) in [
        ("original = fresh", "consume(fresh)", Overwrite),
        ("consume(fresh)", "original = fresh", Own { argument: 0 }),
    ] {
        let text = source(&format!("if (round < limit) {{ {yes} }} else {{ {no} }}"));
        let input = project(&text, "observe").unwrap();
        let plan = flow_flags(&input).unwrap();
        assert!(plan.flags.is_empty() && plan.storage_ends.is_empty());
        let events = trace::replay(&input, &path(2)).unwrap();
        let own = Own { argument: 0 };
        let second = if first == Overwrite { own } else { Overwrite };
        assert_eq!(
            events.iter().map(|e| e.disposition).collect::<Vec<_>>(),
            [first, second, Return]
        );
        let retained = if first == Overwrite { 1 } else { 2 };
        assert_eq!(
            events[2].instance,
            Instance {
                site: FRESH,
                occurrence: retained
            }
        );
    }
}

#[test]
fn the_graph_keeps_a_possible_backedge_even_after_the_last_concrete_iteration() {
    let text = source("if (round < limit) {  } else { consume(original) }");
    let input = project(&text, "observe").unwrap();
    // 具体计数只会走一次假臂。整图不推导数值关系，仍可沿回边再次读取同一根。
    let start = text.rfind("original").unwrap();
    let span = Span {
        start,
        end: start + "original".len(),
    };
    assert_eq!(
        flow_flags(&input).unwrap_err(),
        Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span,
            conflict: None,
        }
    );
    assert_eq!(unique_prior_move(&input).unwrap(), Some(span));
}

#[test]
fn each_arm_closes_its_own_shadowing_locals_before_the_shared_suffix() {
    let text = source(
        r#"if (round < limit) {
            val fresh = Resource("yes")
            val last = Resource("yes last")
            original = fresh
        } else {
            val fresh = Resource("no")
            val last = Resource("no last")
        }
        consume(fresh)"#,
    );
    let input = project(&text, "observe").unwrap();
    let plan = flow_flags(&input).unwrap();
    // 只有走入某臂才会到达它的关闭点。另一臂未开启这些槽，不产生条件标志。
    assert!(plan.flags.is_empty());
    assert_eq!(
        plan.storage_ends.keys().copied().collect::<Vec<_>>(),
        [(4, 5), (5, 4), (5, 5)]
    );
    for (block, end, slots) in [
        (4, text.find("} else").unwrap() + 1, [3, 2]),
        (
            5,
            text.find("}\n        consume(fresh)").unwrap() + 1,
            [5, 4],
        ),
    ] {
        let steps = &input.blocks[block].statements;
        for (step, slot) in steps[steps.len() - 2..].iter().zip(slots) {
            assert!(matches!(step.op, Op::StorageDead(id) if id == slot));
            assert_eq!(step.span, Span { start: end, end });
        }
    }
    let events = trace::replay(&input, &path(3)).unwrap();
    assert_eq!(
        events
            .iter()
            .map(|e| (
                e.disposition,
                e.owner,
                (e.instance.site.block, e.instance.site.init_index),
                e.instance.occurrence
            ))
            .collect::<Vec<_>>(),
        [
            (Overwrite, 0, (0, 0), 1),
            (StorageDead, 3, (4, 3), 1),
            (Own { argument: 0 }, 1, (2, 1), 1),
            (Overwrite, 0, (4, 1), 1),
            (StorageDead, 3, (4, 3), 2),
            (Own { argument: 0 }, 1, (2, 1), 2),
            (StorageDead, 5, (5, 3), 1),
            (StorageDead, 4, (5, 1), 1),
            (Own { argument: 0 }, 1, (2, 1), 3),
            (Return, 0, (4, 1), 2),
        ]
    );
}

#[test]
fn a_shadowing_initializer_moves_the_outer_slot_only_on_its_arm() {
    let branch = "if (round < limit) { val fresh = fresh }";
    let input = project(&source(branch), "observe").unwrap();
    let plan = flow_flags(&input).unwrap();
    assert_eq!(plan.flags, [1].into());
    assert!(plan.storage_ends[&(4, 2)].always_owned);
    assert!(!plan.storage_ends[&(6, 0)].always_owned);
    let events = trace::replay(&input, &path(2)).unwrap();
    assert_eq!(
        events
            .iter()
            .map(|e| (
                e.disposition,
                e.owner,
                e.instance.site,
                e.instance.occurrence
            ))
            .collect::<Vec<_>>(),
        [
            (StorageDead, 2, FRESH, 1),
            (StorageDead, 1, FRESH, 2),
            (Return, 0, INITIAL, 1),
        ]
    );

    let text = source(&format!("{branch}\n        consume(fresh)"));
    let input = project(&text, "observe").unwrap();
    let span = |start| Span {
        start,
        end: start + "fresh".len(),
    };
    let prior = text.find("fresh }").unwrap();
    assert_eq!(
        flow_flags(&input).unwrap_err(),
        Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 1,
            span: span(text.rfind("fresh").unwrap()),
            conflict: None,
        }
    );
    assert_eq!(unique_prior_move(&input).unwrap(), Some(span(prior)));
}

// 与原生对照使用同一入口和缩进，便于直接重放诊断的字节区间。
fn return_source(branch: &str) -> String {
    source(&branch.replace('\n', "\n        "))
        .replace("    observe(2)", "    observe(2)\n    observe(3)")
}

#[test]
fn returning_arm_closes_inner_then_iteration_slots_before_the_root() {
    let text = return_source(
        r#"if (round < limit) {
    consume(fresh)
} else {
    val arm = Resource("arm")
    return
}
original = Resource("again")"#,
    );
    let input = project(&text, "observe").unwrap();
    let plan = flow_flags(&input).unwrap();
    let start = text.find("return").unwrap();
    let exit = Span {
        start,
        end: start + 6,
    };
    let arm = &input.blocks[5];
    assert_eq!(arm.span, exit);
    assert!(matches!(arm.statements[2].op, Op::StorageDead(2)));
    assert!(matches!(arm.statements[3].op, Op::StorageDead(1)));
    assert_eq!(
        (arm.statements[2].span, arm.statements[3].span),
        (exit, exit)
    );
    assert!(plan.flags.is_empty());
    assert!(plan.storage_ends[&(5, 2)].always_owned);
    assert!(plan.storage_ends[&(5, 3)].always_owned);
    assert_eq!(plan.returns[&5][0].owner, 0);

    // 第三轮提前返回。根仍持有第二轮后缀构造的实例。
    let events = trace::replay(&input, &[0, 1, 2, 4, 6, 1, 2, 4, 6, 1, 2, 5]).unwrap();
    assert_eq!(
        events
            .iter()
            .map(|e| (
                e.disposition,
                e.owner,
                e.instance.site.block,
                e.instance.occurrence
            ))
            .collect::<Vec<_>>(),
        [
            (Own { argument: 0 }, 1, 2, 1),
            (Overwrite, 0, 0, 1),
            (Own { argument: 0 }, 1, 2, 2),
            (Overwrite, 0, 6, 1),
            (StorageDead, 2, 5, 1),
            (StorageDead, 1, 2, 3),
            (Return, 0, 6, 2),
        ]
    );
}

#[test]
fn only_the_continuing_arm_reaches_the_suffix_and_backedge() {
    for (early, owner, action) in [
        ("return", 1, StorageDead),
        (
            "{\n    consume(fresh)\n    return\n}",
            1,
            Own { argument: 0 },
        ),
        ("{\n    val saved = fresh\n    return\n}", 2, StorageDead),
    ] {
        let text = return_source(&format!("if (round < limit) {early}\nconsume(fresh)"));
        let input = project(&text, "observe").unwrap();
        let plan = flow_flags(&input).unwrap();
        assert!(plan.flags.is_empty());
        assert_eq!(trace::replay(&input, &path(0)).unwrap().len(), 1);
        let normal = trace::replay(&input, &path(1)).unwrap();
        assert_eq!(normal[0].disposition, Own { argument: 0 });
        let returned = trace::replay(&input, &[0, 1, 2, 4]).unwrap();
        assert_eq!(returned.len(), 2);
        assert_eq!(
            (returned[0].owner, returned[0].disposition),
            (owner, action)
        );
        assert_eq!(returned[0].instance.site, FRESH);
        assert_eq!(returned[1].disposition, Return);
        assert!(trace::replay(&input, &path(2)).is_err());
    }
}

#[test]
fn a_double_move_on_a_continuing_arm_still_points_to_the_first_consumption() {
    for branch in [
        "if (round < limit) {\n    consume(fresh)\n}\nconsume(fresh)",
        "if (round < limit) { return } else { consume(fresh) }\nconsume(fresh)",
    ] {
        let text = return_source(branch);
        let input = project(&text, "observe").unwrap();
        let operand = |start| Span {
            start,
            end: start + 5,
        };
        let prior = text.find("consume(fresh)").unwrap() + "consume(".len();
        assert_eq!(
            flow_flags(&input).unwrap_err(),
            Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 1,
                span: operand(text.rfind("fresh").unwrap()),
                conflict: None
            }
        );
        assert_eq!(unique_prior_move(&input).unwrap(), Some(operand(prior)));
    }
}

#[test]
fn suffix_slots_close_in_reverse_order_only_on_rounds_that_reach_them() {
    let text = return_source(
        "if (round < limit) {} else { return }\nval saved = fresh\nval last = Resource(\"last\")",
    );
    let input = project(&text, "observe").unwrap();
    let events = trace::replay(&input, &[0, 1, 2, 4, 6, 1, 2, 4, 6, 1, 2, 5]).unwrap();
    // 前两轮移交本轮实例。最后一轮直接返回，尚未进入后缀。
    assert_eq!(
        events
            .iter()
            .map(|e| (
                e.disposition,
                e.owner,
                e.instance.site.block,
                e.instance.occurrence
            ))
            .collect::<Vec<_>>(),
        [
            (StorageDead, 3, 6, 1),
            (StorageDead, 2, 2, 1),
            (StorageDead, 3, 6, 2),
            (StorageDead, 2, 2, 2),
            (StorageDead, 1, 2, 3),
            (Return, 0, 0, 1),
        ]
    );
}

#[test]
fn a_suffix_binding_reads_the_joined_slot_and_keeps_the_arm_move_location() {
    let text = return_source("if (round < limit) { consume(fresh) }\nval saved = fresh");
    let input = project(&text, "observe").unwrap();
    let operand = |start| Span {
        start,
        end: start + "fresh".len(),
    };
    let prior = text.find("consume(fresh)").unwrap() + "consume(".len();
    assert_eq!(
        flow_flags(&input).unwrap_err(),
        Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 1,
            span: operand(text.rfind("fresh").unwrap()),
            conflict: None,
        }
    );
    assert_eq!(unique_prior_move(&input).unwrap(), Some(operand(prior)));

    // 消费后直接返回时，只有仍持有 fresh 的路径会执行绑定。
    let early = return_source("if (round < limit) { consume(fresh); return }\nval saved = fresh");
    let input = project(&early, "observe").unwrap();
    flow_flags(&input).unwrap();
}

#[test]
fn unconditional_suffix_slots_close_before_the_conditional_iteration_slot() {
    let text = return_source(
        "if (round < limit) { consume(fresh) }\nval first = Resource(\"first\")\nval last = Resource(\"last\")",
    );
    let input = project(&text, "observe").unwrap();
    let plan = flow_flags(&input).unwrap();
    assert_eq!(plan.flags, [1].into());
    let events = trace::replay(&input, &path(2)).unwrap();
    assert_eq!(
        events
            .iter()
            .map(|e| (e.disposition, e.owner))
            .collect::<Vec<_>>(),
        [
            (Own { argument: 0 }, 1),
            (StorageDead, 3),
            (StorageDead, 2),
            (StorageDead, 3),
            (StorageDead, 2),
            (StorageDead, 1),
            (Return, 0),
        ]
    );
}

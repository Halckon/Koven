//! 真实条件消费及重初始化源码通过 Phase 2 后，独立内核决定出口动作。
#[path = "source_cleanup/call_targets.rs"]
mod call_targets;
mod cleanup_input;
#[path = "source_cleanup/counted.rs"]
mod counted;
#[path = "source_cleanup/explicit_exit.rs"]
mod explicit_exit;
#[path = "source_cleanup/factory.rs"]
mod factory;
#[path = "source_cleanup/factory_local.rs"]
mod factory_local;
#[path = "source_cleanup/factory_scope.rs"]
mod factory_scope;
#[path = "source_cleanup/guarded_output.rs"]
mod guarded_output;
mod host;
#[path = "host/output.rs"]
mod output_host;
#[path = "../../rust/tests/support/python_replay.rs"]
mod python_replay;
#[path = "source_cleanup/replacement_main.rs"]
mod replacement_main;
#[path = "source_cleanup/scoped_exits.rs"]
mod scoped_exits;
#[path = "source_cleanup/scoped_main.rs"]
mod scoped_main;
#[path = "source_cleanup/scoped_output.rs"]
mod scoped_output;

use koven_offline_kernel::{
    cleanup::{self, Action, FlagWrite, ResourceId},
    graph,
    input::Op,
    ownership,
};

const CONDITIONAL: &str =
    include_str!("../../differential_cases/cleanup-conditional-after-join.ko");
const REINITIALIZED: &str =
    include_str!("../../differential_cases/cleanup-reinitialized-after-join.ko");

fn at_join(arm: &str, tail: &str) -> String {
    CONDITIONAL.replace(
        "}\n    println(\"join\")",
        &format!("}}{arm}\n    println(\"join\"){tail}"),
    )
}

fn action(owner: usize, block: usize, init_index: usize) -> Action {
    Action {
        owner,
        resource: ResourceId { block, init_index },
    }
}

fn origin_text<'a>(source: &'a str, graph: &ownership::Checked, action: Action) -> &'a str {
    let id = action.resource;
    let stmt = &graph.graph().input().blocks[id.block].statements[id.init_index];
    assert!(matches!(stmt.op, Op::Init(_) | Op::ReplaceFresh(_)));
    &source[stmt.span.start..stmt.span.end]
}

#[test]
fn prior_move_follows_the_resource_installed_by_a_fresh_replacement() {
    // 同一份双根源码只改变操作顺序。序号标记消费实参在源码中的出现次序。
    let prelude = CONDITIONAL
        .replace("val original =", "var original =")
        .replace("val unrelated =", "var unrelated =");
    let (before, rest) = prelude.split_once("    if (flag)").unwrap();
    let (_, after) = rest.split_once("    println(\"join\")").unwrap();
    let cases = [
        // 合流后共同刷新，旧值是否被消费均不影响新值的来源。
        (
            "if (flag) { consume(original) }\n    original = Resource(\"new\")\n    consume(original)\n    consume(original)",
            Some(1),
        ),
        // 只刷新另一个根，原根的失败仍能解释到第一次交付。
        (
            "consume(original)\n    if (flag) { unrelated = Resource(\"new\") }\n    consume(original)",
            Some(0),
        ),
        // 刷新的一路存活，仅另一条失败路径提供原因。
        (
            "consume(original)\n    if (flag) { original = Resource(\"new\") }\n    consume(original)",
            Some(0),
        ),
        // 刷新后再次消费，使同一失败点有两个可能原因。
        (
            "consume(original)\n    if (flag) { original = Resource(\"new\")\n        consume(original) }\n    consume(original)",
            None,
        ),
    ];
    for (body, prior) in cases {
        let source = format!("{before}    {body}{after}");
        let input = cleanup_input::from_source(&source, "atJoin").unwrap();
        let operands = source.match_indices("consume(original)").map(|(start, _)| {
            let start = start + "consume(".len();
            koven_offline_kernel::input::Span {
                start,
                end: start + "original".len(),
            }
        });
        let expected = prior.map(|index| operands.clone().nth(index).unwrap());
        let last = operands.last().unwrap();
        assert!(
            matches!(
                ownership::check_flow(input.clone()),
                Err(koven_offline_kernel::Failure::Reject {
                    code: "MOVE_UNAVAILABLE", span, ..
                }) if span == last
            ),
            "{body}"
        );
        assert_eq!(ownership::unique_prior_move(&input), Ok(expected), "{body}");

        let prefix = body.strip_suffix("consume(original)").unwrap();
        let control = format!("{before}    {prefix}{after}");
        let input = cleanup_input::from_source(&control, "atJoin").unwrap();
        assert_eq!(ownership::check_flow(input.clone()), Ok(()), "{prefix}");
        assert_eq!(ownership::unique_prior_move(&input), Ok(None), "{prefix}");
    }
}

#[test]
fn consuming_one_root_in_the_guarded_arm_needs_one_flag_at_the_join() {
    let input = cleanup_input::from_source(CONDITIONAL, "atJoin").unwrap();
    let Op::CallUnit { arguments, .. } = &input.blocks[1].statements[0].op else {
        panic!("expected the resolved resource consumer");
    };
    let arg = arguments[0];
    assert_eq!(arg.local, 0);
    assert_eq!(
        arg.span.start,
        CONDITIONAL.find("consume(original)").unwrap() + "consume(".len()
    );
    assert_eq!(&CONDITIONAL[arg.span.start..arg.span.end], "original");
    let checked = ownership::analyze(graph::validate(input).unwrap()).unwrap();
    let plan = cleanup::return_flags(&checked).unwrap();
    assert_eq!(plan.flags.into_iter().collect::<Vec<_>>(), [0]);
    assert_eq!(plan.writes.len(), 2);
    assert_eq!(
        plan.writes[&0],
        [FlagWrite {
            statement: 0,
            owner: 0,
            owned: true
        }]
    );
    assert_eq!(
        plan.writes[&1],
        [FlagWrite {
            statement: 0,
            owner: 0,
            owned: false
        }]
    );
    let slots = &plan.returns[&3];
    assert_eq!(
        slots
            .iter()
            .map(|s| (s.owner, s.always_owned))
            .collect::<Vec<_>>(),
        [(1, true), (0, false)]
    );
    assert_eq!(
        cleanup::plan_path(&checked, &[0, 1, 3]).unwrap(),
        [action(1, 0, 1)]
    );
    assert_eq!(
        cleanup::plan_path(&checked, &[0, 2, 3]).unwrap(),
        [action(1, 0, 1), action(0, 0, 0)]
    );
}

#[test]
fn the_mutable_root_has_two_actual_constructors_and_needs_no_exit_flag() {
    let input = cleanup_input::from_source(REINITIALIZED, "atJoin").unwrap();
    assert!(input.locals[0].mutable);
    let checked = ownership::analyze(graph::validate(input).unwrap()).unwrap();
    let plan = cleanup::return_flags(&checked).unwrap();
    assert!(plan.flags.is_empty() && plan.writes.is_empty() && plan.overwrites.is_empty());
    let slot = &plan.returns[&3][1];
    assert!(slot.owner == 0 && slot.always_owned);
    assert_eq!(
        slot.origins.iter().copied().collect::<Vec<_>>(),
        [action(0, 0, 0).resource, action(0, 1, 1).resource]
    );
    assert_eq!(
        cleanup::plan_path(&checked, &[0, 1, 3]).unwrap(),
        [action(1, 0, 1), action(0, 1, 1)]
    );
    assert_eq!(
        cleanup::plan_path(&checked, &[0, 2, 3]).unwrap(),
        [action(1, 0, 1), action(0, 0, 0)]
    );
    for (arm, original) in [
        (1, "original = Resource(\"replacement\")"),
        (2, "var original = Resource(\"original\")"),
    ] {
        let actions = cleanup::plan_path(&checked, &[0, arm, 3]).unwrap();
        let sites: Vec<_> = actions
            .into_iter()
            .map(|a| origin_text(REINITIALIZED, &checked, a))
            .collect();
        assert_eq!(sites, ["val unrelated = Resource(\"unrelated\")", original]);
    }
}

#[test]
fn visibility_and_a_single_statement_arm_preserve_the_same_exit() {
    let one_statement = CONDITIONAL.replace(
        "if (flag) {\n        consume(original)\n    }",
        "if (flag) consume(original)",
    );
    for visibility in ["private", "public"] {
        let source = format!("{visibility} {one_statement}");
        host::with_source(&source, |_, _, _| Ok(())).unwrap();
        let input = cleanup_input::from_source(&source, "atJoin").unwrap();
        let checked = ownership::analyze(graph::validate(input).unwrap()).unwrap();
        assert_eq!(
            cleanup::plan_path(&checked, &[0, 1, 3]).unwrap(),
            [action(1, 0, 1)]
        );
        assert_eq!(
            cleanup::plan_path(&checked, &[0, 2, 3]).unwrap(),
            [action(1, 0, 1), action(0, 0, 0)]
        );
    }
}

#[test]
fn declaration_order_and_resolved_identities_control_the_written_flag() {
    let source = CONDITIONAL
        .replace("Resource", "Payload")
        .replace("consume", "receive")
        .replace("atJoin", "observe")
        .replace("name", "label")
        .replace(
            "    val original = Payload(\"original\")\n    val unrelated = Payload(\"unrelated\")",
            "    val unrelated = Payload(\"unrelated\")\n    val original = Payload(\"original\")",
        );
    let input = cleanup_input::from_source(&source, "observe").unwrap();
    let checked = ownership::analyze(graph::validate(input).unwrap()).unwrap();
    let plan = cleanup::return_flags(&checked).unwrap();
    assert_eq!(plan.flags.into_iter().collect::<Vec<_>>(), [1]);
    assert_eq!(
        cleanup::plan_path(&checked, &[0, 1, 3]).unwrap(),
        [action(0, 0, 0)]
    );
    assert_eq!(
        cleanup::plan_path(&checked, &[0, 2, 3]).unwrap(),
        [action(1, 0, 1), action(0, 0, 0)]
    );
}

#[test]
fn each_live_replacement_drops_the_previous_instance_exactly_once() {
    use cleanup::trace::{Disposition, replay};
    let source = REINITIALIZED
        .replace("        consume(original)\n", "")
        .replace(
            "        original = Resource(\"replacement\")",
            "        original = Resource(\"first\")\n        original = Resource(\"replacement\")",
        );
    let input = cleanup_input::from_source(&source, "atJoin").unwrap();
    let checked = ownership::analyze(graph::validate(input).unwrap()).unwrap();
    let input = checked.graph().input();
    let events = replay(input, &[0, 1, 3]).unwrap();
    let sites = events
        .iter()
        .map(|event| {
            let action = Action {
                owner: event.owner,
                resource: event.instance.site,
            };
            (event.disposition, origin_text(&source, &checked, action))
        })
        .collect::<Vec<_>>();
    assert_eq!(
        sites,
        [
            (
                Disposition::Overwrite,
                "var original = Resource(\"original\")"
            ),
            (Disposition::Overwrite, "original = Resource(\"first\")"),
            (
                Disposition::Return,
                "val unrelated = Resource(\"unrelated\")"
            ),
            (Disposition::Return, "original = Resource(\"replacement\")"),
        ]
    );
    let plan = cleanup::return_flags(&checked).unwrap();
    assert!(plan.flags.is_empty());
    assert_eq!(plan.overwrites.len(), 2);
    assert!(plan.overwrites.values().all(|slot| slot.always_owned));
    assert_eq!(python_replay::verify_flags(input, &plan), "accept");
    let immutable = REINITIALIZED.replace("var original", "val original");
    assert!(cleanup_input::from_source(&immutable, "atJoin").is_err());
}

#[test]
fn returning_an_argument_to_another_slot_makes_only_the_source_conditional() {
    let source = REINITIALIZED
        .replace("        consume(original)\n", "")
        .replace(
            "original = Resource(\"replacement\")",
            "original = passing(unrelated)",
        )
        + "\nfun passing(own previous: Resource): Resource { return previous }\n";
    let input = cleanup_input::from_source(&source, "atJoin").unwrap();
    // 形参和返回临时槽有显式寿命，沿两条路径检查覆盖点和出口的实例身份。
    use cleanup::trace::{Disposition, replay};
    let actions = |arm| {
        replay(&input, &[0, arm, 3])
            .unwrap()
            .into_iter()
            .map(|event| {
                (
                    event.disposition,
                    Action {
                        owner: event.owner,
                        resource: event.instance.site,
                    },
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        actions(1),
        [
            (Disposition::Overwrite, action(0, 0, 0)),
            (Disposition::Return, action(0, 0, 1))
        ]
    );
    assert_eq!(
        actions(2),
        [
            (Disposition::Return, action(1, 0, 1)),
            (Disposition::Return, action(0, 0, 0))
        ]
    );
}

#[test]
fn a_second_handoff_reaches_the_kernel_with_its_actual_argument_span() {
    let source = format!("// 资源\n{CONDITIONAL}").replace(
        "        consume(original)",
        "        consume(original)\n        consume(original)",
    );
    let input = cleanup_input::from_source(&source, "atJoin").unwrap();
    let start = source.rfind("consume(original)").unwrap() + "consume(".len();
    let error = ownership::analyze(graph::validate(input).unwrap()).unwrap_err();
    assert_eq!(
        error,
        koven_offline_kernel::Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span: koven_offline_kernel::input::Span {
                start,
                end: start + "original".len()
            },
            conflict: None,
        }
    );
}

#[test]
fn unknown_effects_cannot_disappear_while_projecting_a_well_typed_source() {
    let helper = "\nfun extra(): Unit { println(\"extra\") }\n";
    for (label, source) in [
        (
            "unmodeled sink",
            CONDITIONAL.replace("println(\"consume\")", "extra()") + helper,
        ),
        (
            "unmodeled deinit",
            CONDITIONAL.replace("println(this.name)", "extra()") + helper,
        ),
        (
            "unmodeled join",
            CONDITIONAL.replace("println(\"join\")", "extra()") + helper,
        ),
        (
            "guard expression",
            CONDITIONAL.replace("if (flag)", "if (true)"),
        ),
        (
            "constructor interpolation",
            CONDITIONAL.replace("Resource(\"original\")", "Resource(\"value=${flag}\")"),
        ),
        (
            "shadowed println",
            format!("fun println(borrow text: String): Unit {{}}\n{CONDITIONAL}"),
        ),
        (
            "ordinary MoveOnly",
            CONDITIONAL.replace("    deinit() { println(this.name) }\n", ""),
        ),
    ] {
        host::with_source(&source, |_, _, _| Ok(())).unwrap_or_else(|e| panic!("{label}: {e}"));
        assert!(
            cleanup_input::from_source(&source, "atJoin").is_err(),
            "{label}"
        );
    }
}

#[test]
fn the_ir2_checker_requires_the_source_consumers_flag_clear() {
    let input = cleanup_input::from_source(CONDITIONAL, "atJoin").unwrap();
    let checked = ownership::analyze(graph::validate(input).unwrap()).unwrap();
    let input = checked.graph().input();
    let mut plan = cleanup::return_flags(&checked).unwrap();
    assert_eq!(python_replay::verify_flags(input, &plan), "accept");
    plan.writes.get_mut(&1).unwrap().retain(|w| w.owned);
    assert_eq!(
        python_replay::verify_flags(input, &plan),
        "DOUBLE_DROP: 3 对状态为 Moved 的 0 执行重复析构"
    );
}

#[test]
fn the_ir2_checker_requires_the_reinitialized_owner_at_the_common_return() {
    let input = cleanup_input::from_source(REINITIALIZED, "atJoin").unwrap();
    let checked = ownership::analyze(graph::validate(input).unwrap()).unwrap();
    let input = checked.graph().input();
    let mut plan = cleanup::return_flags(&checked).unwrap();
    assert_eq!(python_replay::verify_flags(input, &plan), "accept");
    plan.returns.get_mut(&3).unwrap().retain(|s| s.owner != 0);
    assert_eq!(
        python_replay::verify_flags(input, &plan),
        "LEAK_ON_RETURN: 3 返回时 MoveOnly 局部 0 未消费也未析构"
    );
}

#[test]
fn replacing_after_the_join_drops_only_the_path_still_holding_the_old_value() {
    let source = CONDITIONAL.replace("val original", "var original").replace(
        "    println(\"join\")",
        "    original = Resource(\"replacement\")\n    println(\"join\")",
    );
    let input = cleanup_input::from_source(&source, "atJoin").unwrap();
    let checked = ownership::analyze(graph::validate(input).unwrap()).unwrap();
    let input = checked.graph().input();
    let mut plan = cleanup::return_flags(&checked).unwrap();
    assert_eq!(plan.flags.iter().copied().collect::<Vec<_>>(), [0]);
    assert_eq!(plan.overwrites.len(), 1);
    let slot = &plan.overwrites[&(3, 0)];
    assert_eq!((slot.owner, slot.always_owned), (0, false));
    assert_eq!(
        plan.returns[&3][1].origins,
        [action(0, 3, 0).resource].into()
    );
    assert!(plan.returns[&3][1].always_owned);
    assert_eq!(python_replay::verify_flags(input, &plan), "accept");
    let mut old = plan.overwrites.remove(&(3, 0)).unwrap();
    assert_eq!(
        python_replay::verify_flags(input, &plan),
        "OVERWRITE_WITHOUT_DROP: 3 Assign 覆盖未先析构的 0"
    );
    old.always_owned = true;
    plan.overwrites.insert((3, 0), old);
    assert_eq!(
        python_replay::verify_flags(input, &plan),
        "DOUBLE_DROP: 3 对状态为 Moved 的 0 执行重复析构"
    );
}

#[path = "source_cleanup/slot_assignment.rs"]
mod slot_assignment;

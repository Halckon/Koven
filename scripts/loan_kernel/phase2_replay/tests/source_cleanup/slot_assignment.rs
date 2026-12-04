use super::{REINITIALIZED, action, cleanup_input, origin_text, python_replay};
use koven_offline_kernel::cleanup::{self, trace};
use koven_offline_kernel::input::Span;
use koven_offline_kernel::{Failure, graph, ownership};

fn source(arm: &str, after: &str) -> String {
    format!("// 资源槽移动\n{REINITIALIZED}")
        .replace(
            "consume(original)\n        original = Resource(\"replacement\")",
            arm,
        )
        .replace(
            "    println(\"join\")",
            &format!("{after}    println(\"join\")"),
        )
}

#[test]
fn self_assignment_preserves_the_same_resource_and_does_not_drop_it_at_the_assignment() {
    let source = source("original = original", "");
    let input = cleanup_input::from_source(&source, "atJoin").unwrap();
    let checked = ownership::analyze(graph::validate(input).unwrap()).unwrap();
    let input = checked.graph().input();
    let plan = cleanup::return_flags(&checked).unwrap();
    assert!(plan.flags.is_empty() && plan.overwrites.is_empty());
    for arm in [1, 2] {
        let path = [0, arm, 3];
        let events = trace::replay(input, &path).unwrap();
        assert_eq!(events.len(), 2);
        assert!(
            events
                .iter()
                .all(|e| e.disposition == trace::Disposition::Return)
        );
        assert_eq!(
            cleanup::plan_path(&checked, &path).unwrap(),
            [action(1, 0, 1), action(0, 0, 0)]
        );
    }
    assert_eq!(python_replay::verify_flags(input, &plan), "accept");
}

#[test]
fn moving_a_root_into_another_preserves_the_rhs_origin_and_clears_the_source_flag() {
    let source = source("original = unrelated", "");
    let input = cleanup_input::from_source(&source, "atJoin").unwrap();
    let checked = ownership::analyze(graph::validate(input).unwrap()).unwrap();
    let input = checked.graph().input();
    let mut plan = cleanup::return_flags(&checked).unwrap();
    let old = &plan.overwrites[&(1, 0)];
    assert_eq!(old.owner, 0);
    assert!(old.always_owned);
    assert_eq!(old.origins, [action(0, 0, 0).resource].into());
    assert_eq!(plan.flags.iter().copied().collect::<Vec<_>>(), [1]);
    let taken = cleanup::plan_path(&checked, &[0, 1, 3]).unwrap();
    assert_eq!(taken, [action(0, 0, 1)]);
    assert_eq!(
        origin_text(&source, &checked, taken[0]),
        "val unrelated = Resource(\"unrelated\")"
    );
    assert_eq!(
        cleanup::plan_path(&checked, &[0, 2, 3]).unwrap(),
        [action(1, 0, 1), action(0, 0, 0)]
    );
    assert_eq!(python_replay::verify_flags(input, &plan), "accept");
    let writes = plan.writes.remove(&1).unwrap();
    assert_eq!(
        python_replay::verify_flags(input, &plan),
        "DOUBLE_DROP: 3 对状态为 Moved 的 1 执行重复析构"
    );
    plan.writes.insert(1, writes);
    plan.overwrites.remove(&(1, 0)).unwrap();
    assert_eq!(
        python_replay::verify_flags(input, &plan),
        "OVERWRITE_WITHOUT_DROP: 1 Assign 覆盖未先析构的 0"
    );
}

#[test]
fn both_arms_replace_the_target_at_the_join_before_the_rhs_is_dropped_by_its_new_owner() {
    let source = source("println(\"keep\")", "    original = unrelated\n");
    let input = cleanup_input::from_source(&source, "atJoin").unwrap();
    let checked = ownership::analyze(graph::validate(input).unwrap()).unwrap();
    for arm in [1, 2] {
        let events = trace::replay(checked.graph().input(), &[0, arm, 3]).unwrap();
        let observed: Vec<_> = events
            .iter()
            .map(|e| (e.owner, e.disposition, e.instance.site))
            .collect();
        assert_eq!(
            observed,
            [
                (0, trace::Disposition::Overwrite, action(0, 0, 0).resource),
                (0, trace::Disposition::Return, action(0, 0, 1).resource),
            ]
        );
    }
}

#[test]
fn an_unavailable_rhs_is_rejected_at_the_operand_for_both_self_and_distinct_assignments() {
    for (rhs, local) in [("original", 0), ("unrelated", 1)] {
        let source = source(&format!("consume({rhs})\n        original = {rhs}"), "");
        let input = cleanup_input::from_source(&source, "atJoin").unwrap();
        let prior = source.rfind(&format!("consume({rhs})")).unwrap() + "consume(".len();
        assert_eq!(
            ownership::unique_prior_move(&input),
            Ok(Some(Span {
                start: prior,
                end: prior + rhs.len()
            }))
        );
        let start = source.rfind(&format!("= {rhs}")).unwrap() + 2;
        assert_eq!(
            ownership::analyze(graph::validate(input).unwrap()).unwrap_err(),
            Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local,
                span: Span {
                    start,
                    end: start + rhs.len()
                },
                conflict: None
            }
        );
    }
}

#[test]
fn prior_move_uses_the_assignment_operand_bytes_before_the_later_call() {
    for comment in ["", "        // 在移交前保留中文注释\n"] {
        let source = source(
            &format!("{comment}        original = unrelated"),
            "    consume(unrelated)\n",
        );
        let input = cleanup_input::from_source(&source, "atJoin").unwrap();
        let start = source.find("= unrelated").unwrap() + "= ".len();
        let span = Span {
            start,
            end: start + "unrelated".len(),
        };
        assert_eq!(ownership::unique_prior_move(&input), Ok(Some(span)));
        let failure = source.rfind("consume(unrelated)").unwrap() + "consume(".len();
        assert!(matches!(ownership::check_flow(input), Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE", span, ..
        }) if span.start == failure && span.end == failure + "unrelated".len()));
    }
}

#[test]
fn equally_uncertain_slots_need_their_joint_paths_to_identify_a_unique_failed_move() {
    let branch = "if (flag) {\n        consume(original)\n        original = Resource(\"replacement\")\n    }";
    // 两槽单独看都可能为空。互补时，重试失败的路径仍持有目标；同臂移空时则没有。
    for (prefix, complementary) in [
        (
            "consume(original)\n    if (flag) { original = unrelated }",
            true,
        ),
        (
            "if (flag) {\n        consume(original)\n        consume(unrelated)\n    }",
            false,
        ),
    ] {
        let base = REINITIALIZED.replace(branch, &format!("{prefix}\n    original = unrelated"));
        let start = base.find(prefix).unwrap() + prefix.find("unrelated").unwrap();
        let prior = Span {
            start,
            end: start + "unrelated".len(),
        };
        for (last, unique) in [
            ("println(\"join\")", true),
            ("consume(original)", complementary),
            ("consume(unrelated)", false),
        ] {
            let source = base.replace("println(\"join\")", last);
            let input = cleanup_input::from_source(&source, "atJoin").unwrap();
            let rhs = source.rfind("= unrelated").unwrap() + 2;
            assert_eq!(
                ownership::check_flow(input.clone()),
                Err(Failure::Reject {
                    code: "MOVE_UNAVAILABLE",
                    local: 1,
                    span: Span {
                        start: rhs,
                        end: rhs + "unrelated".len()
                    },
                    conflict: None,
                }),
                "{source}"
            );
            assert_eq!(
                ownership::unique_prior_move(&input),
                Ok(unique.then_some(prior)),
                "{source}"
            );
        }
    }
}

#[test]
fn moving_a_distinct_rhs_at_a_join_drops_only_a_target_the_arm_did_not_consume() {
    let source = source("consume(original)", "    original = unrelated\n");
    let input = cleanup_input::from_source(&source, "atJoin").unwrap();
    let checked = ownership::analyze(graph::validate(input).unwrap()).unwrap();
    let input = checked.graph().input();
    let mut plan = cleanup::return_flags(&checked).unwrap();
    let old = &plan.overwrites[&(3, 0)];
    assert_eq!((old.owner, old.always_owned), (0, false));
    assert_eq!(old.origins, [action(0, 0, 0).resource].into());
    for arm in [1, 2] {
        assert_eq!(
            cleanup::plan_path(&checked, &[0, arm, 3]).unwrap(),
            [action(0, 0, 1)]
        );
    }
    assert_eq!(python_replay::verify_flags(input, &plan), "accept");
    plan.overwrites.get_mut(&(3, 0)).unwrap().always_owned = true;
    assert_eq!(
        python_replay::verify_flags(input, &plan),
        "DOUBLE_DROP: 3 对状态为 Moved 的 0 执行重复析构"
    );
}

#[test]
fn refilling_the_source_preserves_both_identities_at_the_common_exit() {
    for (prefix, assignment_index) in [("", 0), ("consume(original)\n        ", 1)] {
        let source = source(
            &format!("{prefix}original = unrelated\n        unrelated = Resource(\"refill\")"),
            "",
        )
        .replace("val unrelated =", "var unrelated =");
        let input = cleanup_input::from_source(&source, "atJoin").unwrap();
        let checked = ownership::analyze(graph::validate(input).unwrap()).unwrap();
        let plan = cleanup::return_flags(&checked).unwrap();
        assert!(plan.flags.is_empty());
        assert_eq!(plan.overwrites.len(), usize::from(prefix.is_empty()));
        let taken = cleanup::plan_path(&checked, &[0, 1, 3]).unwrap();
        assert_eq!(taken, [action(1, 1, assignment_index + 1), action(0, 0, 1)]);
        let retained = cleanup::plan_path(&checked, &[0, 2, 3]).unwrap();
        assert_eq!(retained, [action(1, 0, 1), action(0, 0, 0)]);
        assert_eq!(
            python_replay::verify_flags(checked.graph().input(), &plan),
            "accept"
        );
    }
}

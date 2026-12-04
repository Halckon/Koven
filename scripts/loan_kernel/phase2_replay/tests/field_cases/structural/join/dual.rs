//! 双 Own 调用的求值顺序、形参定位和同一语句的两次标志清零。
mod output;
mod sink;

use super::{
    Disposition, Failure, Op, Outcome, check, cleanup, from_source, graph, ownership, source, spot,
};

fn dual_source(pattern: &str, body: &str) -> String {
    source(pattern, body).replace(
        "fun probe(",
        "fun both(own left: Resource, own right: Resource): Unit { println(\"both\") }\nfun probe(",
    )
}

#[test]
fn one_call_hands_off_both_slots_in_source_order_and_clears_both_flags() {
    for (pattern, first) in [("first, second", 0), ("second, first", 1)] {
        for (body, arm, conditional) in [
            (
                "if (flag) { both(right = first, left = second) } else {}",
                1,
                true,
            ),
            (
                "if (flag) {} else { both(right = first, left = second) }",
                2,
                true,
            ),
            (
                "if (flag) { both(right = first, left = second) } else { both(first, second) }",
                1,
                false,
            ),
        ] {
            let text = dual_source(pattern, body);
            let p = from_source(&text, "probe").unwrap();
            let spans = [
                spot(&text, "right = ", "first"),
                spot(&text, "left = ", "second"),
            ];
            let locals = [first, 1 - first];
            let [stmt] = p.graph.blocks[arm].statements.as_slice() else {
                panic!("expected one call")
            };
            let Op::CallUnit { arguments, .. } = &stmt.op else {
                panic!("expected CallUnit")
            };
            assert_eq!(
                arguments
                    .iter()
                    .map(|a| (a.local, a.span))
                    .collect::<Vec<_>>(),
                [(locals[0], spans[0]), (locals[1], spans[1])]
            );
            let left = spot(&text, "fun both(", "own left: Resource");
            let right = spot(&text, ", ", "own right: Resource");
            let path = &p.paths[arm - 1];
            assert_eq!(
                path.uses.iter().map(|u| u.parameter).collect::<Vec<_>>(),
                [right, left]
            );
            assert_eq!(
                check(path),
                Ok(Outcome::Accepted {
                    handoffs: vec![(0, spans[0]), (1, spans[1])],
                    drops: vec![]
                })
            );
            let checked = ownership::analyze(graph::validate(p.graph).unwrap()).unwrap();
            let input = checked.graph().input();
            let events = cleanup::trace::replay(input, &[0, arm, 3]).unwrap();
            assert_eq!(events.len(), 2);
            for (argument, event) in events.iter().enumerate() {
                assert_eq!(
                    (event.step, event.statement, event.owner),
                    (1, 0, locals[argument])
                );
                assert_eq!(event.disposition, Disposition::Own { argument });
            }
            let mut plan = cleanup::return_flags(&checked).unwrap();
            let other = &p.paths[2 - arm];
            if !conditional {
                assert!(plan.flags.is_empty() && plan.writes.is_empty());
                assert_eq!(
                    other.uses.iter().map(|u| u.parameter).collect::<Vec<_>>(),
                    [left, right]
                );
                assert_eq!(
                    check(other),
                    Ok(Outcome::Accepted {
                        handoffs: vec![
                            (0, spot(&text, "both(", "first")),
                            (1, spot(&text, "both(first, ", "second"))
                        ],
                        drops: vec![]
                    })
                );
                continue;
            }
            assert_eq!(
                check(other),
                Ok(Outcome::Accepted {
                    handoffs: vec![],
                    drops: vec![1 - first, first]
                })
            );
            assert_eq!(plan.flags, [0, 1].into());
            assert_eq!(
                plan.writes[&arm],
                locals.map(|owner| cleanup::FlagWrite {
                    statement: 0,
                    owner,
                    owned: false
                })
            );
            // 只删一次清零，确认 IR2 能识别同一语句中遗漏的第二个槽。
            if first == 1 && arm == 1 {
                assert_eq!(crate::python_replay::verify_flags(input, &plan), "accept");
                plan.writes.get_mut(&arm).unwrap().remove(1);
                let error = crate::python_replay::verify_flags(input, &plan);
                assert!(error.starts_with("DOUBLE_DROP:"), "{error}");
            }
        }
    }
}

#[test]
fn the_first_bad_operand_selects_its_parameter_but_two_errors_have_no_unique_prior_move() {
    for (pattern, first) in [("first, second", 0), ("second, first", 1)] {
        for (body, at, prior, field, multiple) in [
            (
                "if (flag) { both(right = first, left = first) } else {}",
                "left = ",
                "right = ",
                0,
                false,
            ),
            (
                "if (flag) { take(first) } else {}\n    both(right = second, left = first)",
                "left = ",
                "take(",
                0,
                false,
            ),
            (
                "if (flag) { both(right = first, left = second) } else {}\n    both(right = second, left = first)",
                "right = ",
                "left = ",
                1,
                true,
            ),
        ] {
            let text = dual_source(pattern, body);
            let p = from_source(&text, "probe").unwrap();
            let name = ["first", "second"][field];
            let primary = spot(&text, at, name);
            let origin = spot(&text, prior, name);
            let parameter = if field == 0 {
                spot(&text, "fun both(", "own left: Resource")
            } else {
                spot(&text, ", ", "own right: Resource")
            };
            assert_eq!(
                check(&p.paths[0]),
                Ok(Outcome::Rejected {
                    primary,
                    origin,
                    parameter: Some(parameter)
                })
            );
            assert!(matches!(check(&p.paths[1]), Ok(Outcome::Accepted { .. })));
            assert_eq!(
                ownership::unique_prior_move(&p.graph),
                Ok((!multiple).then_some(origin))
            );
            assert_eq!(
                ownership::analyze(graph::validate(p.graph).unwrap()).unwrap_err(),
                Failure::Reject {
                    code: "MOVE_UNAVAILABLE",
                    local: [first, 1 - first][field],
                    span: primary,
                    conflict: None
                }
            );
        }
    }
}

#[test]
fn early_return_skips_both_suffix_operands() {
    for pattern in ["first, second", "second, first"] {
        let text = dual_source(
            pattern,
            "if (flag) { take(first)\n        return } else {}\n    both(right = second, left = first)",
        );
        let p = from_source(&text, "probe").unwrap();
        assert_eq!(
            check(&p.paths[0]),
            Ok(Outcome::Accepted {
                handoffs: vec![(0, spot(&text, "take(", "first"))],
                drops: vec![1]
            })
        );
        assert_eq!(
            check(&p.paths[1]),
            Ok(Outcome::Accepted {
                handoffs: vec![
                    (1, spot(&text, "right = ", "second")),
                    (0, spot(&text, "left = ", "first"))
                ],
                drops: vec![]
            })
        );
        let checked = ownership::analyze(graph::validate(p.graph).unwrap()).unwrap();
        let plan = cleanup::return_flags(&checked).unwrap();
        assert!(plan.flags.is_empty() && plan.writes.is_empty());
        let [remaining] = plan.returns[&1].as_slice() else {
            panic!("expected one remaining binding")
        };
        assert_eq!(p.paths[0].bindings[remaining.owner], 1);
        let events = cleanup::trace::replay(checked.graph().input(), &[0, 2, 3]).unwrap();
        assert_eq!(events.len(), 2);
        for (argument, event) in events.iter().enumerate() {
            assert_eq!((event.step, event.statement), (2, 0));
            assert_eq!(p.paths[1].bindings[event.owner], 1 - argument);
            assert_eq!(event.disposition, Disposition::Own { argument });
        }
        assert!(plan.returns[&3].is_empty());
    }
}

#[test]
fn an_unsupported_second_operand_prevents_reporting_a_partial_move_error() {
    // 后缀的 first 在真路已经交付，但整个调用须先通过宿主投影。
    let text = dual_source(
        "first, second",
        "if (flag) { take(first) } else {}\n    both(right = first, left = (second))",
    );
    crate::host::with_source(&text, |_, _, _| Ok(())).unwrap();
    assert!(from_source(&text, "probe").is_err());
}

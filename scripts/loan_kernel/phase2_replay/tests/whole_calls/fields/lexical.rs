//! 字段投影上的词法清理、轨迹和纯移动根的立即释放。
use super::{AFTER_FIELD, DURING_FIELD, project_with_parameters, site};
use crate::{AFTER, host, project};
use koven_offline_kernel::{
    Failure,
    cleanup::{
        OwnerResources, dag_flags,
        trace::{self, Disposition::*},
    },
    input::TypeClass::{Copyable, LexicalResource, PureMoveOnly},
    ownership::check_flow,
};
use std::collections::BTreeMap;

fn resource(source: &str) -> String {
    source.replace(
        "class Resource(val id: Int)",
        "class Resource(val id: Int) { deinit() {} }",
    )
}

#[test]
fn unavailable_resource_field_and_return_can_have_different_origins() {
    for first in 0..2 {
        for returned in 0..2 {
            let other = 1 - first;
            let text = resource(&super::two_calls(first, other, other, returned));
            let projected = crate::whole_call_input::projection(&text, "transfer").unwrap();
            let errors = projected.diagnostics().unwrap();
            let [field, result] = &errors[..] else {
                panic!("{errors:?}")
            };
            assert_ne!(field.primary, field.rejection.span);
            assert!(field.parameter.is_some());
            assert_eq!(result.parameter, None);
            assert_eq!(
                field.rejection.prior_move == result.rejection.prior_move,
                first == returned
            );
            crate::compare_call_diagnostics(&text, &errors);
        }
    }
}

#[test]
fn repeated_field_calls_deliver_two_distinct_instances_of_the_same_slot() {
    let text = resource(&super::two_calls(1, 1, 1, 0));
    let input = project(&text, "transfer").unwrap();
    assert_eq!(input.types, [LexicalResource, Copyable]);
    let events = trace::replay(&input, &[0]).unwrap();
    assert_eq!(
        events
            .iter()
            .map(|e| (
                e.statement,
                e.disposition,
                e.owner,
                e.instance.site.init_index
            ))
            .collect::<Vec<_>>(),
        [
            (2, Own { argument: 1 }, 1, 1),
            (4, Own { argument: 1 }, 1, 3),
            (5, Move, 0, 0)
        ]
    );
}

#[test]
fn a_refilled_slot_and_an_overwritten_owner_have_different_cleanup_sites() {
    let own = (Own { argument: 1 }, 1, 1);
    for (target, expected) in [
        ("unrelated", vec![own, (Move, 0, 0), (Return, 1, 3)]),
        ("original", vec![own, (Overwrite, 0, 0), (Move, 0, 3)]),
    ] {
        let text = resource(AFTER_FIELD)
            .replace(&format!("val {target} ="), &format!("var {target} ="))
            .replace(
                "return original",
                &format!("{target} = Resource(3)\n    return original"),
            );
        let input = project(&text, "transfer").unwrap();
        assert_eq!(input.types, [LexicalResource, Copyable]);
        let events = trace::replay(&input, &[0]).unwrap();
        assert_eq!(
            events
                .iter()
                .map(|e| (e.disposition, e.owner, e.instance.site.init_index))
                .collect::<Vec<_>>(),
            expected
        );
    }
    let (input, formals) = project_with_parameters(&resource(DURING_FIELD), "transfer").unwrap();
    assert_eq!(formals[1], site(76, 96));
    assert_eq!(
        trace::replay(&input, &[0]),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: site(223, 231),
            conflict: Some(site(210, 221)),
        })
    );
}

#[test]
fn each_nominal_root_keeps_its_own_phase_two_resource_class() {
    let pair = format!(
        "class Packet(val id: Int)\n{}",
        AFTER_FIELD
            .replace("own second: Resource", "own second: Packet")
            .replace("unrelated = Resource(2)", "unrelated = Packet(2)")
    );
    for (left, right) in [(true, false), (false, true), (true, true)] {
        let mut text = pair.clone();
        if left {
            text = resource(&text);
        }
        if right {
            text = text.replace(
                "class Packet(val id: Int)",
                "class Packet(val id: Int) { deinit() {} }",
            );
        }
        let input = project(&text, "transfer").unwrap();
        let class = |is_resource| {
            if is_resource {
                LexicalResource
            } else {
                PureMoveOnly
            }
        };
        assert_eq!(input.types, [class(left), class(right), Copyable]);
        assert_eq!(check_flow(input.clone()), Ok(()));
        let events = trace::replay(&input, &[0]).unwrap();
        let mut expected = Vec::new();
        if right {
            expected.push((Own { argument: 1 }, 1));
        }
        if left {
            expected.push((Move, 0));
        }
        assert_eq!(
            events
                .iter()
                .map(|e| (e.disposition, e.owner))
                .collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn a_pure_root_is_released_apart_from_lexical_cleanup_where_the_trace_is_silent() {
    let source = AFTER_FIELD
        .replace("own second: Resource", "own second: Packet")
        .replace("unrelated = Resource(2)", "unrelated = Packet(2)");
    let packet = |body: &str| format!("class Packet(val id: Int){body}\n");
    for lexical_first in [true, false] {
        let pair = if lexical_first {
            packet("") + &resource(&source)
        } else {
            packet(" { deinit() {} }") + &source
        };
        // 回填已交付的第二根时它在出口仍持有；覆盖第一根时在第 3 句前释放旧值。
        for (target, class, released) in [("unrelated", "Packet", 1), ("original", "Resource", 0)] {
            let text = pair
                .replace(&format!("val {target} ="), &format!("var {target} ="))
                .replace(
                    "return original",
                    &format!("{target} = {class}(3)\n    return original"),
                );
            let input = project(&text, "transfer").unwrap();
            let pure = input.types[input.locals[released].ty] == PureMoveOnly;
            assert_eq!(pure, (released == 0) != lexical_first);
            let plan = dag_flags(&input).unwrap();
            assert!(plan.flags.is_empty());
            let exits = |slots: Option<&Vec<OwnerResources>>| {
                slots
                    .into_iter()
                    .flatten()
                    .map(|s| s.owner)
                    .collect::<Vec<_>>()
            };
            let sites = |map: &BTreeMap<(usize, usize), OwnerResources>| {
                map.iter()
                    .map(|(&site, s)| (site, s.owner))
                    .collect::<Vec<_>>()
            };
            let mut expected = [(vec![], vec![]), (vec![], vec![])];
            let (exit, overwrite) = &mut expected[usize::from(pure)];
            if released == 1 {
                exit.push(1);
            } else {
                overwrite.push(((0, 3), 0));
            }
            let observed = [
                (exits(plan.returns.get(&0)), sites(&plan.overwrites)),
                (
                    exits(plan.immediate.returns.get(&0)),
                    sites(&plan.immediate.overwrites),
                ),
            ];
            assert_eq!(observed, expected, "{target} lexical_first={lexical_first}");
            // 轨迹只记录词法根，与计划中的词法释放一致。
            let traced = trace::replay(&input, &[0])
                .unwrap()
                .into_iter()
                .filter(|e| matches!(e.disposition, Overwrite | Return))
                .map(|e| e.owner)
                .collect::<Vec<_>>();
            assert_eq!(traced, if pure { vec![] } else { vec![released] });
        }
    }
}

#[test]
fn neither_effectful_bodies_nor_whole_calls_enter_the_field_slice() {
    for text in [
        resource(AFTER_FIELD).replace("deinit() {}", "deinit() { println(\"drop\") }"),
        resource(AFTER),
    ] {
        host::with_source(&text, |_, _, _| Ok(())).unwrap();
        assert!(project(&text, "transfer").is_err());
    }
}

//! SPEC-1048 B06：已核验调用图上的词法资源清理。
mod call_cleanup;
#[allow(dead_code)]
mod call_graph;
#[allow(dead_code, unused_imports)]
mod cleanup_input;
#[path = "call_graph/guarded.rs"]
mod guarded;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;
#[path = "call_cleanup/short_circuit.rs"]
mod short_circuit;

use call_cleanup::{CONDITIONAL, Comparison, EARLY, LIVE, LOOP, REINITIALIZED, STRAIGHT, project};
use call_graph::with_source;
use lang_frontend_kernel::cleanup::{
    ResourceId,
    trace::{
        self,
        Disposition::{self, *},
        Instance, Replay,
    },
};
use lang_frontend_kernel::input::Op;

type Action = (Disposition, usize, Instance);

const fn instance(block: usize, init_index: usize, occurrence: usize) -> Instance {
    Instance {
        site: ResourceId { block, init_index },
        occurrence,
    }
}

// 两根样例的入口第 0、1 条语句各构造一次。只比较 owner 会漏掉同槽的旧实例。
const ORIGINAL: Instance = instance(0, 0, 1);
const SIBLING: Instance = instance(0, 1, 1);
const HANDED_OFF: [Action; 2] = [(Own { argument: 0 }, 0, ORIGINAL), (Return, 1, SIBLING)];
const RETAINED: [Action; 2] = [(Return, 1, SIBLING), (Return, 0, ORIGINAL)];

fn actions(r: &call_cleanup::Reference<'_>, path: &[usize]) -> Vec<Action> {
    r.traces[path]
        .iter()
        .map(|e| (e.disposition, e.owner, e.instance))
        .collect()
}

#[test]
fn return_arm_bypasses_the_join() -> Result<(), String> {
    with_source(EARLY, |unit| {
        let r = project(unit, "atJoin")?;
        assert_eq!(r.traces.len(), 2);
        assert_eq!(actions(&r, &[0, 1]), HANDED_OFF);
        assert_eq!(actions(&r, &[0, 2, 3]), RETAINED);
        assert_eq!(r.compare(&unit.observe()?)?, Comparison::Match);
        Ok(())
    })
}

#[test]
fn backedge_reenters_the_same_storage() -> Result<(), String> {
    with_source(LOOP, |unit| {
        let r = project(unit, "atJoin")?;
        assert_eq!(r.traces.len(), 3);
        let path = &[0, 1, 2, 1, 2, 1, 3][..];
        let events = &r.traces[path];
        // 每个轮内构造前都有 StorageLive，两个 Init 在同一块的第 1、3 条语句。
        let outer = (Return, 0, ORIGINAL);
        let round = |n| {
            [
                (StorageDead, 2, instance(2, 3, n)),
                (StorageDead, 1, instance(2, 1, n)),
            ]
        };
        let [b1, a1] = round(1);
        let [b2, a2] = round(2);
        assert_eq!(actions(&r, &[0, 1, 3]), [outer]);
        assert_eq!(actions(&r, &[0, 1, 2, 1, 3]), [b1, a1, outer]);
        assert_eq!(actions(&r, path), [b1, a1, b2, a2, outer]);
        let check = Replay::new(&r.input).unwrap();
        let mut wrong = events.clone();
        wrong[2].instance = events[0].instance;
        assert!(
            check.verify(path, &wrong).is_err(),
            "上一轮实例不能再次清理"
        );
        let mut reversed = events.clone();
        reversed.swap(2, 3);
        assert!(check.verify(path, &reversed).is_err(), "退出必须逆声明序");
        assert_eq!(r.compare(&unit.observe()?)?, Comparison::Match);
        Ok(())
    })
}

#[test]
fn replacement_drops_only_the_instance_still_held() -> Result<(), String> {
    for (source, name, disposition, init_index) in [
        (REINITIALIZED, "atJoin", Own { argument: 0 }, 1),
        (LIVE, "replaceIf", Overwrite, 0),
    ] {
        with_source(source, |unit| {
            let r = project(unit, name)?;
            let path = &[0, 1, 3][..];
            let events = &r.traces[path];
            assert_eq!(r.traces.len(), 2);
            assert_eq!(
                actions(&r, path),
                [
                    (disposition, 0, ORIGINAL),
                    (Return, 1, SIBLING),
                    (Return, 0, instance(1, init_index, 1))
                ]
            );
            assert_eq!(actions(&r, &[0, 2, 3]), RETAINED);
            let check = Replay::new(&r.input).unwrap();
            let mut wrong = events.clone();
            wrong[2].instance = events[0].instance;
            assert!(check.verify(path, &wrong).is_err());
            let mut twice = events.clone();
            twice.insert(1, events[0]);
            assert!(check.verify(path, &twice).is_err());
            assert_eq!(r.compare(&unit.observe()?)?, Comparison::Match);
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn asymmetric_consume_keeps_a_gap_for_the_conditional_owner() -> Result<(), String> {
    with_source(CONDITIONAL, |unit| {
        let r = project(unit, "atJoin")?;
        assert_eq!(r.traces.len(), 2);
        assert_eq!(r.moves().count(), 1);
        assert_eq!(actions(&r, &[0, 1, 3]), HANDED_OFF);
        assert_eq!(actions(&r, &[0, 2, 3]), RETAINED);
        assert_eq!(
            r.compare(&unit.observe()?)?,
            Comparison::Deferred {
                deliveries: 1,
                drops: 0,
                conditional: 1,
                unpublished: 1
            }
        );
        Ok(())
    })
}

#[test]
fn only_the_evaluated_boolean_rhs_hands_off_its_selected_root() -> Result<(), String> {
    use lang_frontend::{
        ownership_checking::prepared_resource_refine_view, type_checking::BuiltinType,
    };
    for (source, [evaluated, skipped], owner) in short_circuit::cases() {
        with_source(&source, |unit| {
            let r = project(unit, "atJoin")?;
            assert_eq!(r.input.locals.len(), 2);
            let take = unit.function("take")?;
            assert_eq!(r.declarations, [take.declaration().id()]);
            let [(call, argument, moved)] = r.moves().collect::<Vec<_>>()[..] else {
                return Err("expected exactly one RHS delivery".into());
            };
            let f = take.facts();
            let boolean = f.builtin(BuiltinType::Boolean)?;
            assert_eq!(take.signature().return_type(), boolean);
            assert_eq!(f.typed.expression_type(call), Some(boolean));
            assert_eq!(f.named_symbol(argument.expression())?, moved);
            assert_eq!(
                unit.snapshot
                    .sources()
                    .slice(f.expression(argument.expression())?.span()),
                Ok(["original", "unrelated"][owner])
            );
            assert_eq!(r.traces.len(), 2);
            assert_eq!(
                actions(&r, &[0, evaluated, 3]),
                [
                    (Own { argument: 0 }, owner, [ORIGINAL, SIBLING][owner]),
                    (Return, 1 - owner, [SIBLING, ORIGINAL][owner])
                ]
            );
            assert_eq!(actions(&r, &[0, skipped, 3]), RETAINED);
            let [ordinary] = r.drops.as_slice() else {
                return Err("expected one unconditional caller drop".into());
            };
            assert_ne!(ordinary.root, moved);
            let owned = unit
                .observe()?
                .validate()
                .expect_err("ordinary ownership must stay deferred");
            assert_eq!(
                r.compare(&owned)?,
                Comparison::Deferred {
                    deliveries: 1,
                    drops: 0,
                    conditional: 1,
                    unpublished: 1
                }
            );
            // 已验证的离线轨迹不会授予生产 Refine 的条件资源准入。
            let snapshot = unit.snapshot;
            let inputs = snapshot.inputs();
            let view = prepared_resource_refine_view(
                snapshot.sources(),
                &inputs,
                snapshot.validated_names().ok_or("missing names")?,
                unit.environment,
                unit.validated,
                &owned,
            )
            .map_err(host::message)?;
            assert!(view.is_none());
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn short_guard_separates_reachable_returns_from_the_four_structural_paths() -> Result<(), String> {
    use lang_frontend::ownership_checking::prepared_resource_refine_view;
    for (op, rhs, skip) in [("&&", 1, 2), ("||", 2, 1)] {
        for result in [false, true] {
            short_circuit::with_guards(op, result, |unit| {
                let r = project(unit, "atJoin")?;
                assert_eq!(r.input.locals.len(), 2);
                let call = vec![0, rhs, 3, if result { 4 } else { 5 }, 6];
                let bypass = vec![0, skip, 3, if op == "||" { 4 } else { 5 }, 6];
                assert_eq!(r.traces.len(), 4);
                assert_eq!(r.reachable, Some([call.clone(), bypass.clone()].into()));
                let first = if result { Own { argument: 0 } } else { Return };
                assert_eq!(
                    actions(&r, &call),
                    [(Own { argument: 0 }, 1, SIBLING), (first, 0, ORIGINAL)]
                );
                assert_eq!(
                    actions(&r, &bypass),
                    if op == "||" { HANDED_OFF } else { RETAINED }
                );
                let owned = unit.observe()?;
                assert_eq!(
                    r.compare(&owned)?,
                    Comparison::Deferred {
                        deliveries: 2,
                        drops: 0,
                        conditional: 2,
                        unpublished: 0
                    }
                );
                assert!(owned.drops().is_empty());
                let snapshot = unit.snapshot;
                let inputs = snapshot.inputs();
                let view = prepared_resource_refine_view(
                    snapshot.sources(),
                    &inputs,
                    snapshot.validated_names().ok_or("missing names")?,
                    unit.environment,
                    unit.validated,
                    &owned,
                )
                .map_err(host::message)?;
                assert!(view.is_none());
                Ok(())
            })?;
        }
    }
    Ok(())
}

#[test]
fn renumbering_before_binding_preserves_initialization_and_handoff_order() -> Result<(), String> {
    for (op, rhs) in [("&&", 1), ("||", 2)] {
        for result in [false, true] {
            short_circuit::with_guards(op, result, |unit| {
                let body = unit.function("atJoin")?;
                // 分别调换两个调用块、入口和出口。根先于调用登记，右侧先于真臂交付。
                for (a, b) in [(rhs, 4), (0, 6)] {
                    let mut candidate = call_cleanup::lower(unit, "atJoin")?;
                    body.verify(candidate.swap_blocks(a, b))?;
                    let (roots, deliveries) = candidate.resolve_bindings()?;
                    assert!(deliveries.iter().map(|d| d.root).eq([roots[1], roots[0]]));
                }
                Ok(())
            })?;
        }
    }
    Ok(())
}

#[test]
fn a_valid_cleanup_trace_cannot_substitute_a_different_rhs_effect() -> Result<(), String> {
    use lang_frontend_kernel::input::Edge;
    for (text, [rhs, skip], owner) in short_circuit::cases() {
        let source = text + "\nfun other(own item: Resource): Boolean = true\n";
        with_source(&source, |unit| {
            for fault in [
                "edge",
                "wrong-arm",
                "early",
                "missing",
                "target",
                "root",
                "site",
            ] {
                let mut candidate = call_cleanup::lower(unit, "atJoin")?;
                let input = &mut candidate.input;
                let step = &mut input.blocks[rhs].statements[0];
                let Op::CallUnit { arguments, .. } = &mut step.op else {
                    return Err("expected one effect on the RHS".into());
                };
                match fault {
                    "edge" => input.blocks[0].edge = Edge::Branch(2, 1),
                    "wrong-arm" | "early" => {
                        let to = if fault == "early" { 0 } else { skip };
                        let call = input.blocks[rhs].statements.remove(0);
                        input.blocks[to].statements.push(call);
                    }
                    "missing" => input.blocks[rhs].statements.clear(),
                    "target" => {
                        candidate.declarations[0] = unit.function("other")?.declaration().id()
                    }
                    "root" => arguments[0].local = 1 - owner,
                    "site" => step.span.start += 1,
                    _ => unreachable!(),
                }
                assert_eq!(trace::all_returns(input).unwrap().len(), 2, "{rhs} {fault}");
                assert!(candidate.resolve_bindings().is_err(), "{rhs} {fault}");
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn short_circuit_requires_a_direct_owned_rhs_and_rejects_mutable_results() -> Result<(), String> {
    let source = short_circuit::handoff("&&");
    let rhs = "flag && take(unrelated)";
    for text in [
        source.replace("own item", "borrow item"),
        source.replace(rhs, "take(unrelated)"),
        source.replace(rhs, "var result = flag && take(unrelated)"),
        source.replace(rhs, "if (flag && !take(unrelated)) { consume(original) }"),
        source.replace(rhs, "flag && (flag || take(unrelated))"),
    ] {
        with_source(&text, |unit| {
            assert!(call_cleanup::lower(unit, "atJoin").is_err(), "{text}");
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn ownership_from_a_different_analysis_is_not_comparable() -> Result<(), String> {
    with_source(STRAIGHT, |unit| {
        let r = project(unit, "atJoin")?;
        assert_eq!(r.moves().count(), 1);
        assert_eq!(actions(&r, &[0]), HANDED_OFF);
        assert_eq!(r.compare(&unit.observe()?)?, Comparison::Match);
        let other = with_source(STRAIGHT, |other| other.observe())?;
        assert!(r.compare(&other).is_err());
        Ok(())
    })
}

#[test]
fn unmodeled_effects_are_out_of_scope() -> Result<(), String> {
    let source = STRAIGHT.replace("consume(original)", "println(original.name)");
    with_source(&source, |unit| {
        assert!(project(unit, "atJoin").is_err());
        Ok(())
    })
}

#[test]
fn reject_a_second_delivery_on_both_sides() -> Result<(), String> {
    let source = STRAIGHT.replace(
        "consume(original)",
        "consume(original)\n    consume(original)",
    );
    with_source(&source, |unit| {
        let candidate = call_cleanup::lower(unit, "atJoin")?;
        candidate.resolve_bindings()?;
        let err = Replay::new(&candidate.input)
            .err()
            .ok_or("double handoff accepted")?;
        let lang_frontend_kernel::Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span,
            ..
        } = err
        else {
            return Err(format!("unexpected kernel failure: {err:?}"));
        };
        let actual = unit.observe()?;
        let [diagnostic] = actual.diagnostics() else {
            return Err(format!(
                "expected one rejection: {:?}",
                actual.diagnostics()
            ));
        };
        assert_eq!(diagnostic.code().to_string(), "L0131");
        assert_eq!(host::bytes(diagnostic.primary_span()), span);
        Ok(())
    })
}

#[test]
fn explicit_join_keeps_the_unconditional_drop_observable() -> Result<(), String> {
    let source = CONDITIONAL.replace(
        "}\n    println(\"join\")",
        "} else { println(\"retain\") }\n    println(\"join\")\n    return",
    );
    with_source(&source, |unit| {
        let r = project(unit, "atJoin")?;
        assert_eq!(r.traces.len(), 2);
        assert_eq!(actions(&r, &[0, 1, 3]), HANDED_OFF);
        assert_eq!(actions(&r, &[0, 2, 3]), RETAINED);
        assert_eq!(
            r.compare(&unit.observe()?)?,
            Comparison::Deferred {
                deliveries: 1,
                drops: 1,
                conditional: 1,
                unpublished: 0
            }
        );
        Ok(())
    })
}

#[test]
fn an_equal_count_cannot_hide_a_different_move_or_reversed_exit() -> Result<(), String> {
    with_source(REINITIALIZED, |unit| {
        let mut reference = project(unit, "atJoin")?;
        let owned = unit.observe()?;
        assert_eq!(reference.compare(&owned)?, Comparison::Match);
        let [sibling, original] = reference.drops.as_slice() else {
            return Err("expected two named drops at the join".into());
        };
        assert_eq!(reference.deliveries[0].root, original.root);
        reference.deliveries[0].root = sibling.root;
        assert!(matches!(
            reference.compare(&owned)?,
            Comparison::Different(_)
        ));
        reference.deliveries[0].root = original.root;
        reference.drops.reverse();
        assert!(matches!(
            reference.compare(&owned)?,
            Comparison::Different(_)
        ));
        Ok(())
    })
}

#[test]
fn same_signature_swap_still_has_two_valid_cleanup_paths() -> Result<(), String> {
    with_source(&call_cleanup::exclusive(), |unit| {
        let mut candidate = call_cleanup::lower(unit, "atJoin")?;
        candidate.resolve_bindings()?;
        let [_, yes, no, _] = candidate.input.blocks.as_mut_slice() else {
            return Err("expected a single conditional".into());
        };
        let (Op::CallUnit { callee: left, .. }, Op::CallUnit { callee: right, .. }) =
            (&mut yes.statements[0].op, &mut no.statements[0].op)
        else {
            return Err("expected one call in each arm".into());
        };
        assert_ne!(left, right);
        std::mem::swap(left, right);
        assert_eq!(trace::all_returns(&candidate.input).unwrap().len(), 2);
        assert_eq!(
            candidate.resolve_bindings().err().as_deref(),
            Some("B06: different call site or declaration")
        );
        Ok(())
    })
}

#[test]
fn each_arm_uses_its_selected_declaration_and_call_site() -> Result<(), String> {
    let different = call_cleanup::exclusive();
    let repeated = different.replace("right(first)", "left(first)");
    for (source, count) in [(&different, 2), (&repeated, 1)] {
        with_source(source, |unit| {
            let r = project(unit, "atJoin")?;
            assert_eq!(r.declarations.len(), count);
            let moves = r.moves().collect::<Vec<_>>();
            assert_eq!(moves.len(), 2);
            assert_ne!(moves[0].0, moves[1].0);
            assert_ne!(moves[0].1, moves[1].1);
            assert_eq!(moves[0].2, moves[1].2);
            for arm in [1, 2] {
                assert_eq!(actions(&r, &[0, arm, 3]), HANDED_OFF);
            }
            assert_eq!(r.compare(&unit.observe()?)?, Comparison::Match);
            // 即使两臂调用同一声明、同一根，错用对臂的调用区间也必须失败。
            let mut candidate = call_cleanup::lower(unit, "atJoin")?;
            candidate.input.blocks[1].statements[0].span = r.input.blocks[2].statements[0].span;
            assert_eq!(
                candidate.resolve_bindings().err().as_deref(),
                Some("B06: different call site or declaration")
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn verified_blocks_reject_wrong_arms_missing_calls_and_forged_operands() -> Result<(), String> {
    use lang_frontend_kernel::input::{Edge, ElementIndex, Mode};
    with_source(&call_cleanup::exclusive(), |unit| {
        for fault in [
            "root",
            "span",
            "mode",
            "element",
            "missing",
            "repeated",
            "wrong-block",
            "wrong-edge",
            "wrong-table",
            "unknown-callee",
            "unknown-slot",
            "no-argument",
        ] {
            let mut candidate = call_cleanup::lower(unit, "atJoin")?;
            let input = &mut candidate.input;
            let [entry, yes, no, _] = input.blocks.as_mut_slice() else {
                return Err("expected one conditional".into());
            };
            let Op::CallUnit {
                callee, arguments, ..
            } = &mut yes.statements[0].op
            else {
                return Err("expected a direct sink".into());
            };
            match fault {
                "root" => arguments[0].local = 1,
                "span" => arguments[0].span.start += 1,
                "mode" => input.callees[*callee][0].mode = Mode::Shared,
                "element" => arguments[0].element = Some(ElementIndex::Unknown),
                "missing" => yes.statements.clear(),
                "repeated" => yes.statements.push(yes.statements[0].clone()),
                "wrong-block" => std::mem::swap(&mut yes.statements, &mut no.statements),
                "wrong-edge" => entry.edge = Edge::Branch(2, 1),
                "wrong-table" => candidate.declarations.swap(0, 1),
                "unknown-callee" => *callee = usize::MAX,
                "unknown-slot" => arguments[0].local = usize::MAX,
                "no-argument" => arguments.clear(),
                _ => unreachable!(),
            }
            if matches!(fault, "root" | "missing" | "wrong-block" | "wrong-edge") {
                // 每个候选仍有两条合法的资源轨迹，必须由 B04 的来源检查单独拒绝。
                assert_eq!(trace::all_returns(input).unwrap().len(), 2, "{fault}");
            }
            assert!(candidate.resolve_bindings().is_err(), "{fault}");
        }
        Ok(())
    })
}

#[path = "call_cleanup/prepared.rs"]
mod prepared;

#[test]
fn loop_storage_closes_after_a_handoff_without_dropping_the_empty_slot() -> Result<(), String> {
    with_source(&call_cleanup::iteration::handoff("a"), |unit| {
        let r = project(unit, "atJoin")?;
        let outer = [(Return, 1, SIBLING), (Return, 0, ORIGINAL)];
        let round = |n| {
            [
                (Own { argument: 0 }, 2, instance(2, 1, n)),
                (StorageDead, 4, instance(2, 6, n)),
                (StorageDead, 3, instance(2, 3, n)),
            ]
        };
        let mut expected = Vec::new();
        let mut path = vec![0, 1];
        for visits in 0..=2 {
            path.push(3);
            assert_eq!(actions(&r, &path), [expected.as_slice(), &outer].concat());
            expected.extend(round(visits + 1));
            path.pop();
            path.extend([2, 1]);
        }
        let owned = unit.observe()?;
        assert_eq!(r.compare(&owned)?, Comparison::Match);
        let [(_, _, moved)] = r.moves().collect::<Vec<_>>()[..] else {
            return Err("expected one static move".into());
        };
        assert_eq!(r.drops.len(), 4);
        assert!(r.drops.iter().all(|drop| drop.root != moved));

        // 被调方在函数体末尾清理 own 形参。普通表中只有这个静态位置，不能读出轮次。
        use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget};
        let sink = unit.function("consume")?;
        assert_eq!(r.declarations, [sink.declaration().id()]);
        let formal = sink.signature().parameters()[0]
            .symbol()
            .ok_or("missing own parameter")?;
        let mut drops = owned
            .drops()
            .iter()
            .filter(|d| d.target() == UnitDropTarget::Named(formal));
        let drop = drops.next().ok_or("missing callee drop")?;
        let UnitDropPoint::AfterStatement(point) = drop.point() else {
            return Err("expected a lexical drop at the end of the sink".into());
        };
        assert_eq!(point.source_unit(), sink.facts().unit);
        assert_eq!(
            sink.facts().statement(point.statement())?.span(),
            sink.span()
        );
        assert!(!drop.is_conditional_temporary() && drops.next().is_none());
        assert!(owned.validate().is_ok());
        Ok(())
    })
}

#[test]
fn an_outer_root_is_not_recreated_on_the_backedge() -> Result<(), String> {
    with_source(&call_cleanup::iteration::handoff("outer"), |unit| {
        let candidate = call_cleanup::lower(unit, "atJoin")?;
        candidate.resolve_bindings()?;
        let Some(lang_frontend_kernel::Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span,
            ..
        }) = Replay::new(&candidate.input).err()
        else {
            return Err("expected a rejected second visit for the entry root".into());
        };
        let owned = unit.observe()?;
        let [diagnostic] = owned.diagnostics() else {
            return Err(format!(
                "expected one loop rejection: {:?}",
                owned.diagnostics()
            ));
        };
        assert_eq!(diagnostic.code().to_string(), "L0131");
        assert_eq!(host::bytes(diagnostic.primary_span()), span);
        Ok(())
    })
}

//! SPEC-1048 B06：已核验调用图上的词法资源清理。
mod call_cleanup;
#[allow(dead_code)]
mod call_graph;
#[allow(dead_code, unused_imports)]
mod cleanup_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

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

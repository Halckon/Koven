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
        Disposition::{self, *},
        Instance, Replay,
    },
};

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
        let input = call_cleanup::lower(unit, "atJoin")?.input;
        let err = Replay::new(&input).err().ok_or("double handoff accepted")?;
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

#[path = "call_cleanup/prepared.rs"]
mod prepared;

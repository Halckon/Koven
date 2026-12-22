//! P1 / M2-B06 & A06 契约测试：逐路径词法资源生命周期、覆写、循环轮次实例与故障注入校验。
//!
//! 严格位于 ADR-0048 离线只读重放边界内：通过 `call_cleanup::project` 与
//! `lang_frontend_kernel::cleanup::trace::Replay` 核验直线、提前返回、覆写、条件消费和
//! 多轮循环上的每个资源实例只被消费或清理一次，并与同轮前端观察结果逐项对照。

#[allow(dead_code)]
mod call_cleanup;
#[allow(dead_code)]
mod call_graph;
#[allow(dead_code, unused_imports)]
mod cleanup_input;
#[allow(dead_code)]
#[path = "call_graph/guarded.rs"]
mod guarded;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use call_cleanup::{
    CONDITIONAL, Comparison, EARLY, LIVE, LOOP, REINITIALIZED, STRAIGHT, project,
};
use call_graph::with_source;
use lang_frontend_kernel::cleanup::trace::{Disposition, Replay};

#[test]
fn b06_a06_straight_early_return_and_overwrite_traces_replay_and_reject_tampering()
-> Result<(), String> {
    for (source, name, path) in [
        (STRAIGHT, "atJoin", &[0usize][..]),
        (EARLY, "atJoin", &[0, 1][..]),
        (EARLY, "atJoin", &[0, 2, 3][..]),
        (REINITIALIZED, "atJoin", &[0, 1, 3][..]),
        (LIVE, "replaceIf", &[0, 1, 3][..]),
    ] {
        with_source(source, |unit| {
            let reference = project(unit, name)?;
            assert_eq!(reference.compare(&unit.observe()?)?, Comparison::Match);

            let events = reference
                .traces
                .get(path)
                .ok_or_else(|| format!("missing trace for path {path:?}"))?;
            let replay = Replay::new(&reference.input).map_err(|e| format!("{e:?}"))?;
            replay
                .verify(path, events)
                .map_err(|e| format!("expected clean replay for {name} {path:?}: {e:?}"))?;

            // 故障 1：重复清理或重复消费同一实例必须被 Replay 拒绝。
            let mut duplicated = events.clone();
            duplicated.push(events[0]);
            assert!(
                replay.verify(path, &duplicated).is_err(),
                "duplicated event must fail replay on {name} {path:?}"
            );

            // 故障 2：丢弃尾部清理事件必须被 Replay 拒绝。
            let mut truncated = events.clone();
            truncated.pop();
            assert!(
                replay.verify(path, &truncated).is_err(),
                "truncated trace must fail replay on {name} {path:?}"
            );

            // 故障 3：若有两条及以上返回清理事件，颠倒逆声明序必须被 Replay 拒绝。
            let return_indices: Vec<usize> = events
                .iter()
                .enumerate()
                .filter_map(|(i, e)| (e.disposition == Disposition::Return).then_some(i))
                .collect();
            if return_indices.len() >= 2 {
                let mut reversed = events.clone();
                reversed.swap(return_indices[0], return_indices[1]);
                assert!(
                    replay.verify(path, &reversed).is_err(),
                    "reversed Return drop order must fail replay on {name} {path:?}"
                );
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn b06_a06_loop_multi_round_instances_are_distinct_and_reverse_ordered() -> Result<(), String> {
    // 1) 纯循环局部（LOOP）：2 轮迭代产生 2 组互异 occurrence 的 StorageDead，且每轮严格逆声明序。
    with_source(LOOP, |unit| {
        let reference = project(unit, "atJoin")?;
        assert_eq!(reference.compare(&unit.observe()?)?, Comparison::Match);
        let two_rounds = &[0usize, 1, 2, 1, 2, 1, 3][..];
        let events = &reference.traces[two_rounds];
        let replay = Replay::new(&reference.input).map_err(|e| format!("{e:?}"))?;
        replay.verify(two_rounds, events).map_err(|e| format!("{e:?}"))?;

        let storage_deads: Vec<_> = events
            .iter()
            .filter(|e| e.disposition == Disposition::StorageDead)
            .collect();
        assert_eq!(storage_deads.len(), 4);
        assert_eq!(storage_deads[0].instance.occurrence, 1);
        assert_eq!(storage_deads[1].instance.occurrence, 1);
        assert_eq!(storage_deads[2].instance.occurrence, 2);
        assert_eq!(storage_deads[3].instance.occurrence, 2);
        assert_ne!(storage_deads[0].owner, storage_deads[1].owner);

        // 故障：把第 2 轮清理篡改为第 1 轮实例，或颠倒第 2 轮逆声明序，必须被 Replay 拒绝。
        let mut stale_instance = events.clone();
        stale_instance[2].instance = events[0].instance;
        assert!(replay.verify(two_rounds, &stale_instance).is_err());

        let mut wrong_order = events.clone();
        wrong_order.swap(2, 3);
        assert!(replay.verify(two_rounds, &wrong_order).is_err());
        Ok(())
    })?;

    // 2) 循环内交付 + 剩余局部清理（iteration::handoff("a")）：已移出槽不得再出现 StorageDead。
    with_source(&call_cleanup::iteration::handoff("a"), |unit| {
        let reference = project(unit, "atJoin")?;
        assert_eq!(reference.compare(&unit.observe()?)?, Comparison::Match);
        let one_round = &[0usize, 1, 2, 1, 3][..];
        let events = &reference.traces[one_round];
        let own_owners: Vec<_> = events
            .iter()
            .filter(|e| matches!(e.disposition, Disposition::Own { .. }))
            .map(|e| (e.owner, e.instance))
            .collect();
        assert_eq!(own_owners.len(), 1);
        // 已按 Own 移出的 (owner, instance) 不能在同一路径上再次出现 StorageDead 或 Return。
        assert!(events.iter().all(|e| {
            !(e.owner == own_owners[0].0
                && e.instance == own_owners[0].1
                && matches!(e.disposition, Disposition::StorageDead | Disposition::Return))
        }));
        Ok(())
    })
}

#[test]
fn b06_a06_conditional_asymmetric_consume_tracks_deferred_gap_and_cross_round_isolation()
-> Result<(), String> {
    with_source(CONDITIONAL, |unit| {
        let reference = project(unit, "atJoin")?;
        assert_eq!(
            reference.compare(&unit.observe()?)?,
            Comparison::Deferred {
                deliveries: 1,
                drops: 0,
                conditional: 1,
                unpublished: 1,
            }
        );
        // 换一轮独立分析，即使源码完全相同，也不得复用本轮参考轨迹进行对照。
        let other_round = with_source(CONDITIONAL, |other| other.observe())?;
        assert!(reference.compare(&other_round).is_err());
        Ok(())
    })
}

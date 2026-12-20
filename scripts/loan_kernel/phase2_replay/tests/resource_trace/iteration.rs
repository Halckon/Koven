//! 循环的静态调用点和每次执行所交付的动态实例分别核对。
use super::{
    Edge, Evidence, Graph, Kind, Op, ResourceId, call_cleanup, call_graph,
    call_loans::iteration::Iteration, check_handoff, check_paths, host, matches_resource_slot,
    trace,
};
use call_cleanup::iteration::handoff;
use lang_frontend_kernel::input::TypeClass;
use std::collections::{BTreeMap, BTreeSet};

/// 先以同轮已核验的构造、调用和作用域确定一轮内的次序，再沿可达路径实例化。
pub(super) fn check(
    graph: &Graph<'_>,
    cleanup: &call_cleanup::Reference<'_>,
    visits: &Iteration<'_>,
) -> Result<(), String> {
    use trace::{Disposition, Event, Instance};
    let input = &cleanup.input;
    let entry = graph.entry;
    let Edge::Goto(header) = graph.blocks[entry].edge else {
        return Err("A06: missing loop entry".into());
    };
    let Edge::Branch(round, exit) = graph.blocks[header].edge else {
        return Err("A06: missing loop guard".into());
    };
    if input.entry != entry
        || input.blocks.len() != graph.blocks.len()
        || !matches!(input.blocks[entry].edge, Edge::Goto(h) if h == header)
        || !matches!(input.blocks[header].edge, Edge::Branch(r, e) if (r, e) == (round, exit))
        || !matches!(input.blocks[round].edge, Edge::Goto(h) if h == header)
        || !matches!(input.blocks[exit].edge, Edge::Return)
        || !input.blocks[header].statements.is_empty()
        || !input.blocks[exit].statements.is_empty()
        || input.blocks[exit].span.start != graph.span.end()
        || input.blocks[exit].span.end != graph.span.end()
        || graph.blocks[header]
            .steps
            .last()
            .map(|s| host::bytes(s.span))
            != Some(input.blocks[header].span)
        || input.blocks[round].span != visits.scope
        || !cleanup.traces.keys().eq(&visits.paths)
        || !cleanup.moves().eq(visits.calls.moves())
        || input.locals.len() != visits.sites.len()
        || cleanup.declarations.len() != input.callees.len()
    {
        return Err("A06: different loop shape, paths or static handoffs".into());
    }

    let mut moves = visits.calls.moves();
    let mut slots = vec![];
    let mut sites = vec![];
    let mut types = BTreeMap::new();
    let mut outer = 0;
    let mut given = BTreeSet::new();
    let mut actions = vec![];
    for block in [entry, round] {
        let mut ops = input.blocks[block].statements.iter().enumerate();
        for step in &graph.blocks[block].steps {
            match &step.kind {
                Kind::Construct(_) => {
                    let &(symbol, span, ty) = visits
                        .sites
                        .get(&step.id)
                        .ok_or("A06: unbound constructor")?;
                    let owner = slots.len();
                    let local = input.locals.get(owner).ok_or("A06: missing local")?;
                    if local.mutable
                        || !matches_resource_slot(input, &mut types, local, ty, block == round)
                    {
                        return Err("A06: different resource slot".into());
                    }
                    if block == round
                        && !ops.next().is_some_and(|(_, s)| {
                            matches!(s.op, Op::StorageLive(i) if i == owner) && s.span == span
                        })
                    {
                        return Err("A06: missing iteration storage".into());
                    }
                    let (init_index, init) = ops.next().ok_or("A06: missing construction")?;
                    if !matches!(init.op, Op::Init(i) if i == owner) || init.span != span {
                        return Err("A06: different constructor".into());
                    }
                    slots.push((symbol, span));
                    sites.push(ResourceId { block, init_index });
                }
                Kind::Call(_) => {
                    let (index, op) = ops.next().ok_or("A06: missing handoff")?;
                    let owner = check_handoff(
                        cleanup,
                        step,
                        op,
                        moves.next().ok_or("A06: missing move")?,
                        &slots,
                    )?;
                    if block != round || owner < outer || !given.insert(owner) {
                        return Err("A06: expected a fresh instance".into());
                    }
                    actions.push((index, owner, Disposition::Own { argument: 0 }));
                }
                Kind::Eval => {}
                Kind::Null => return Err("A06: unsupported loop step".into()),
            }
        }
        if block == entry {
            outer = slots.len();
        } else {
            // 移出的根也关闭存储期，但不产生析构事件。
            for owner in (outer..slots.len()).rev() {
                let (index, end) = ops.next().ok_or("A06: missing iteration end")?;
                if !matches!(end.op, Op::StorageDead(i) if i == owner)
                    || end.span.start != visits.scope.end
                    || end.span.end != visits.scope.end
                {
                    return Err("A06: different iteration close".into());
                }
                if !given.contains(&owner) {
                    actions.push((index, owner, Disposition::StorageDead));
                }
            }
        }
        if ops.next().is_some() {
            return Err("A06: extra loop effect".into());
        }
    }

    for path in &visits.paths {
        let mut expected = Vec::new();
        let mut occurrence = 0;
        for (step, &block) in path.iter().enumerate() {
            if block == round {
                occurrence += 1;
                for &(statement, owner, disposition) in &actions {
                    expected.push(Event {
                        step,
                        statement,
                        owner,
                        disposition,
                        instance: Instance {
                            site: sites[owner],
                            occurrence,
                        },
                    });
                }
            }
        }
        for owner in (0..outer).rev() {
            expected.push(Event {
                step: path.len() - 1,
                statement: 0,
                owner,
                disposition: Disposition::Return,
                instance: Instance {
                    site: sites[owner],
                    occurrence: 1,
                },
            });
        }
        if cleanup.traces.get(path) != Some(&expected) {
            return Err("A06: different loop instance or disposition".into());
        }
    }
    Ok(())
}

#[test]
fn each_visit_hands_off_only_its_own_fresh_resource() -> Result<(), String> {
    let two = handoff("b").replace("consume(b)", "consume(b)\n        consume(a)");
    let single = handoff("b")
        .replace("    val retained = Resource(\"retained\")\n", "")
        .replace("        val a = Resource(\"a\")\n", "")
        .replace("        val c = Resource(\"c\")\n", "")
        .replace("current", "active")
        .replace("next", "pending")
        .replace("consume", "take");
    // 同属词法资源的两个不同声明须各用自己的类型槽。
    let mixed = handoff("a")
        .replace("val a = Resource", "val a = Parcel")
        .replace("own item: Resource", "own item: Parcel")
        + "\nclass Parcel(val name: String) { deinit() { println(this.name) } }\n";
    for (source, count) in [
        (handoff("a"), 1),
        (handoff("b"), 1),
        (two, 2),
        (single, 1),
        (mixed, 1),
    ] {
        call_graph::with_source(&source, |unit| {
            let graph = unit.function("atJoin")?.project()?;
            let cleanup = call_cleanup::project(unit, "atJoin")?;
            assert_eq!(cleanup.moves().count(), count);
            assert_eq!(cleanup.traces.len(), 3);
            assert_eq!(
                check_paths(unit, "atJoin", &graph, &cleanup)?,
                (Evidence::ObservedPerTable, call_cleanup::Comparison::Match)
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_missing_backedge_or_foreign_analysis_cannot_reuse_the_loop_witness() -> Result<(), String> {
    let source = handoff("b");
    call_graph::with_source(&source, |unit| {
        let graph = unit.function("atJoin")?.project()?;
        let cleanup = call_cleanup::project(unit, "atJoin")?;
        let mut missing = graph.clone();
        missing.blocks[2].edge = Edge::Goto(3);
        assert!(check_paths(unit, "atJoin", &missing, &cleanup).is_err());
        call_graph::with_source(&source, |other| {
            assert!(check_paths(other, "atJoin", &graph, &cleanup).is_err());
            let foreign = call_cleanup::project(other, "atJoin")?;
            assert!(check_paths(unit, "atJoin", &graph, &foreign).is_err());
            Ok(())
        })
    })
}

#[test]
fn all_paths_require_distinct_instances_and_reverse_cleanup() -> Result<(), String> {
    let source = handoff("a");
    call_graph::with_source(&source, |unit| {
        let graph = unit.function("atJoin")?.project()?;
        let mut cleanup = call_cleanup::project(unit, "atJoin")?;
        let one = vec![0, 1, 2, 1, 3];
        let two = &[0, 1, 2, 1, 2, 1, 3][..];
        let missing = cleanup.traces.remove(&one).unwrap();
        assert!(check_paths(unit, "atJoin", &graph, &cleanup).is_err());
        cleanup.traces.insert(one, missing);
        let original = cleanup.traces[two].clone();
        for fault in ["reuse", "double-drop", "missing", "inner", "outer"] {
            let events = cleanup.traces.get_mut(two).unwrap();
            match fault {
                "reuse" => events[3].instance = original[0].instance,
                "double-drop" => {
                    let mut twice = original[3];
                    twice.disposition = trace::Disposition::StorageDead;
                    events.insert(6, twice);
                }
                "missing" => {
                    events.remove(3);
                }
                "inner" => events.swap(4, 5),
                "outer" => events.swap(6, 7),
                _ => unreachable!(),
            }
            assert_eq!(
                check_paths(unit, "atJoin", &graph, &cleanup).unwrap_err(),
                "A06: different loop instance or disposition",
                "{fault}"
            );
            cleanup.traces.get_mut(two).unwrap().clone_from(&original);
        }
        // 轨迹保持不动，分别删除轮内清理和反转返回清理。
        for inner in [true, false] {
            let mut plan = super::flow_flags(&cleanup.input).unwrap();
            if inner {
                plan.storage_ends.pop_first().unwrap();
            } else {
                plan.returns.get_mut(&3).unwrap().reverse();
            }
            assert_eq!(
                super::flow_paths::verify_bounded_returns(&cleanup.input, &plan, &cleanup.traces),
                Err(super::Failure::Invalid(
                    "cleanup flags differ from resource events"
                ))
            );
        }
        Ok(())
    })
}

#[test]
fn every_loop_cleanup_plan_entry_needs_a_path_witness() -> Result<(), String> {
    use lang_frontend_kernel::cleanup::FlagWrite;
    call_graph::with_source(&handoff("a"), |unit| {
        let cleanup = call_cleanup::project(unit, "atJoin")?;
        let input = &cleanup.input;
        let mark_outer = FlagWrite {
            statement: 0,
            owner: 0,
            owned: true,
        };
        for fault in [
            "extra-origin",
            "past-end",
            "guarded-extra",
            "wrong-exit",
            "always-true",
            "unused-flag",
            "unreachable-write",
        ] {
            let mut plan = super::flow_flags(input).unwrap();
            match fault {
                "extra-origin" => {
                    // 已交给 consume 的 a 不能同时成为外层根的候选来源。
                    let slot = &mut plan.returns.get_mut(&3).unwrap()[1];
                    assert_eq!(slot.owner, 0);
                    assert!(slot.origins.insert(ResourceId {
                        block: 2,
                        init_index: 1
                    }));
                }
                "past-end" => {
                    let extra = plan.storage_ends[&(2, 7)].clone();
                    let end = input.blocks[2].statements.len();
                    assert!(plan.storage_ends.insert((2, end), extra).is_none());
                }
                "guarded-extra" => {
                    // 用始终为假的标志隐藏一个重复动作，逐路径执行看不出差异。
                    let mut extra = plan.storage_ends[&(2, 7)].clone();
                    extra.always_owned = false;
                    plan.flags.insert(extra.owner);
                    assert!(plan.storage_ends.insert((2, 9), extra).is_none());
                }
                "wrong-exit" => {
                    assert!(plan.returns.insert(2, plan.returns[&3].clone()).is_none());
                }
                "always-true" => {
                    // 入口根在所有路径都存活，增加恒真的守卫仍会伪造占用状态。
                    plan.returns.get_mut(&3).unwrap()[1].always_owned = false;
                    plan.flags.insert(0);
                    plan.writes.insert(0, vec![mark_outer]);
                }
                "unused-flag" => {
                    plan.flags.insert(2);
                }
                "unreachable-write" => {
                    plan.writes.insert(input.blocks.len(), vec![mark_outer]);
                }
                _ => unreachable!(),
            }
            assert_eq!(
                super::flow_paths::verify_bounded_returns(input, &plan, &cleanup.traces),
                Err(super::Failure::Invalid("unwitnessed cleanup plan entry")),
                "{fault}"
            );
        }
        Ok(())
    })
}

#[test]
fn a_consistent_replay_cannot_substitute_a_different_loop_call() -> Result<(), String> {
    let source = handoff("a") + "\nfun other(own item: Resource): Unit {}\n";
    call_graph::with_source(&source, |unit| {
        let graph = unit.function("atJoin")?.project()?;
        for fault in ["root", "target", "site", "missing", "late", "exit", "type"] {
            let mut candidate = call_cleanup::lower(unit, "atJoin")?;
            let ops = &mut candidate.input.blocks[2].statements;
            let Op::CallUnit { arguments, .. } = &mut ops[4].op else {
                return Err("expected the sink after two constructors".into());
            };
            match fault {
                "root" => arguments[0].local = 3,
                "target" => candidate.declarations[0] = unit.function("other")?.declaration().id(),
                "site" => ops[4].span.start += 1,
                "missing" => {
                    ops.remove(4);
                }
                "late" => {
                    let call = ops.remove(4);
                    ops.insert(6, call);
                }
                "exit" => candidate.input.blocks[3].span = candidate.input.blocks[2].span,
                "type" => {
                    candidate.input.types.push(TypeClass::LexicalResource);
                    candidate.input.locals[2].ty = 1;
                    candidate.input.callees[0][0].ty = 1;
                }
                _ => unreachable!(),
            }
            assert!(candidate.resolve_bindings().is_err(), "{fault}");
            // 在改动后的合法图上重新计算计划和三条轨迹，纯资源校验看不出源码已不相符。
            let mut cleanup = call_cleanup::project(unit, "atJoin")?;
            cleanup.input = candidate.input;
            cleanup.declarations = candidate.declarations;
            let replay = trace::Replay::new(&cleanup.input).unwrap();
            for (path, events) in &mut cleanup.traces {
                *events = replay.replay(path).unwrap();
            }
            let plan = super::flow_flags(&cleanup.input).unwrap();
            super::flow_paths::verify_bounded_returns(&cleanup.input, &plan, &cleanup.traces)
                .unwrap();
            assert!(
                check_paths(unit, "atJoin", &graph, &cleanup).is_err(),
                "{fault}"
            );
        }
        Ok(())
    })
}

//! A06 / C03：对同轮资源调用分别核对交付身份、路径集合和清理标志。
#[allow(dead_code)]
mod call_cleanup;
#[allow(dead_code)]
mod call_graph;
#[allow(dead_code)]
mod call_loans;
#[allow(dead_code, unused_imports)]
mod cleanup_input;
#[path = "../../rust/tests/support/flow_paths.rs"]
mod flow_paths;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;
#[path = "call_cleanup/short_circuit.rs"]
mod short_circuit;

use call_cleanup::{CONDITIONAL, EARLY, LIVE, LOOP, REINITIALIZED, STRAIGHT};
use call_graph::{Graph, Kind, Unit};
use call_loans::{Evidence, conditional};
use lang_frontend::type_checking::UnitCallTarget;
use lang_frontend_kernel::{
    Failure,
    cleanup::{FlowFlagPlan, ResourceId, flow_flags, trace},
    input::{Edge, Op},
};

/// 先按源码路径选取对应的静态调用，再从入口声明序推导每个实例的去向。
/// 即便真、假两臂得到相同的资源事件，调用位置、目标与实际参数也必须分别核对。
fn check_paths(
    unit: &Unit<'_>,
    caller: &str,
    graph: &Graph<'_>,
    cleanup: &call_cleanup::Reference<'_>,
) -> Result<(Evidence, call_cleanup::Comparison), String> {
    use trace::{Disposition, Event, Instance};
    // 每次重验传入的图。不能复用改边前或另一轮分析生成的条件轨迹。
    let body = unit.function(caller)?;
    let loans = conditional::reference(&body, graph)?;
    let input = &cleanup.input;
    if input.entry != graph.entry
        || input.blocks.len() != graph.blocks.len()
        || cleanup.traces.len() != 2
        || !cleanup.moves().eq(loans.calls.moves())
    {
        return Err("A06: different paths or static handoffs".into());
    }
    let entry = &input.blocks[input.entry];
    if !matches!(entry.edge, Edge::Branch(a, b) if [a, b] == [loans.paths[0][1], loans.paths[1][1]])
        || graph.blocks[graph.entry]
            .steps
            .last()
            .map(|s| host::bytes(s.span))
            != Some(entry.span)
    {
        return Err("A06: different guard or arm order".into());
    }
    if entry.statements.len() != loans.slots.len()
        || input.locals.len() != loans.slots.len()
        || !entry
            .statements
            .iter()
            .enumerate()
            .all(|(i, s)| matches!(s.op, Op::Init(slot) if slot == i) && s.span == loans.slots[i].1)
    {
        return Err("A06: different entry owner".into());
    }
    let event = |owner, step, statement, disposition| Event {
        step,
        statement,
        owner,
        disposition,
        instance: Instance {
            site: ResourceId {
                block: graph.entry,
                init_index: owner,
            },
            occurrence: 1,
        },
    };
    let mut moves = loans.calls.moves();
    for path in &loans.paths {
        let arm = path[1];
        let mut expected = Vec::new();
        let mut live = vec![true; loans.slots.len()];
        let mut statements = input.blocks[arm].statements.iter();
        for step in &graph.blocks[arm].steps {
            let Kind::Call(call) = &step.kind else {
                continue;
            };
            let UnitCallTarget::Declaration(target) = call.target else {
                continue;
            };
            let (site, value, root) = moves.next().ok_or("A06: missing arm handoff")?;
            let s = statements
                .next()
                .ok_or("A06: missing call on selected arm")?;
            let Op::CallUnit {
                callee,
                arguments,
                reserved_receiver: false,
            } = &s.op
            else {
                return Err("A06: expected an owning call".into());
            };
            let [arg] = arguments.as_slice() else {
                return Err("A06: expected one argument".into());
            };
            let owner = loans
                .slots
                .iter()
                .position(|x| x.0 == root)
                .ok_or("A06: unknown root")?;
            if site != step.id
                || s.span != host::bytes(step.span)
                || cleanup.declarations.get(*callee) != Some(&target)
                || value != call.arguments[0].id
                || arg.span != host::bytes(call.arguments[0].span)
                || arg.local != owner
                || !live[owner]
            {
                return Err("A06: different arm call or argument root".into());
            }
            live[owner] = false;
            expected.push(event(
                owner,
                1,
                expected.len(),
                Disposition::Own { argument: 0 },
            ));
        }
        if statements.next().is_some() {
            return Err("A06: extra handoff on selected arm".into());
        }
        let exit = path.len() - 1;
        let end = if exit == 1 { expected.len() } else { 0 };
        for (owner, retained) in live.into_iter().enumerate().rev() {
            if retained {
                expected.push(event(owner, exit, end, Disposition::Return));
            }
        }
        if cleanup.traces.get(path) != Some(&expected) {
            return Err("A06: different instance or path disposition".into());
        }
    }
    let flags = flow_flags(input).map_err(|e| format!("{e:?}"))?;
    flow_paths::verify_bounded_returns(input, &flags, &cleanup.traces)
        .map_err(|e| format!("{e:?}"))?;
    let owned = unit.observe()?;
    let evidence = loans.verify(unit, &owned)?;
    match cleanup.compare(&owned)? {
        call_cleanup::Comparison::Different(problem) => Err(problem),
        drops => Ok((evidence, drops)),
    }
}

#[test]
fn prepared_two_roots_publish_only_the_unconditional_drop() -> Result<(), String> {
    let source = include_str!(
        "../../../../crates/lang-codegen/tests/fixtures/prepared-partial-resource/two-roots.ko"
    );
    call_graph::with_source(source, |unit| {
        let body = unit.function("run")?;
        let graph = body.project()?;
        let mut cleanup = call_cleanup::project(unit, "run")?;
        assert_eq!(
            check_paths(unit, "run", &graph, &cleanup)?,
            (
                Evidence::ObservedPerTable,
                call_cleanup::Comparison::Deferred {
                    deliveries: 1,
                    drops: 1,
                    conditional: 1,
                    unpublished: 0,
                },
            ),
        );
        // 真臂交付后，不能在调用者出口再次清理 original。假臂仍须逆声明序释放。
        let given = &[0, 1, 3][..];
        let kept = &[0, 2, 3][..];
        let original = cleanup.traces[kept][1];
        cleanup.traces.get_mut(given).unwrap().push(original);
        assert_eq!(
            check_paths(unit, "run", &graph, &cleanup).unwrap_err(),
            "A06: different instance or path disposition"
        );
        cleanup.traces.get_mut(given).unwrap().pop();
        cleanup.traces.get_mut(kept).unwrap().reverse();
        assert_eq!(
            check_paths(unit, "run", &graph, &cleanup).unwrap_err(),
            "A06: different instance or path disposition"
        );
        Ok(())
    })
}

#[test]
fn each_arm_only_hands_off_its_own_call() -> Result<(), String> {
    let exclusive = call_cleanup::exclusive();
    let same = exclusive.replace("right(first)", "left(first)");
    for source in [EARLY, CONDITIONAL, &exclusive, &same] {
        call_graph::with_source(source, |unit| {
            let body = unit.function("atJoin")?;
            let graph = body.project()?;
            let cleanup = call_cleanup::project(unit, "atJoin")?;
            let (evidence, drops) = if source == CONDITIONAL {
                (
                    Evidence::DeliveriesOnly,
                    call_cleanup::Comparison::Deferred {
                        deliveries: 1,
                        drops: 0,
                        conditional: 1,
                        unpublished: 1,
                    },
                )
            } else {
                (Evidence::ObservedPerTable, call_cleanup::Comparison::Match)
            };
            assert_eq!(
                check_paths(unit, "atJoin", &graph, &cleanup)?,
                (evidence, drops)
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn the_checked_paths_cannot_outlive_their_graph_or_analysis() -> Result<(), String> {
    call_graph::with_source(EARLY, |unit| {
        let body = unit.function("atJoin")?;
        let graph = body.project()?;
        let cleanup = call_cleanup::project(unit, "atJoin")?;
        check_paths(unit, "atJoin", &graph, &cleanup)?;
        let mut swapped = graph.clone();
        swapped.blocks[0].edge = Edge::Branch(2, 1);
        assert!(check_paths(unit, "atJoin", &swapped, &cleanup).is_err());
        let mut joined = graph.clone();
        joined.blocks[1].edge = Edge::Goto(3);
        assert!(check_paths(unit, "atJoin", &joined, &cleanup).is_err());
        call_graph::with_source(EARLY, |other| {
            let foreign = call_cleanup::project(other, "atJoin")?;
            assert!(check_paths(unit, "atJoin", &graph, &foreign).is_err());
            assert!(check_paths(other, "atJoin", &graph, &cleanup).is_err());
            Ok(())
        })
    })
}

#[test]
fn internally_consistent_cleanup_cannot_choose_the_arm_or_argument() -> Result<(), String> {
    let exclusive = call_cleanup::exclusive();
    for source in [
        &exclusive,
        &exclusive.replace("right(first)", "left(first)"),
    ] {
        call_graph::with_source(source, |unit| {
            let body = unit.function("atJoin")?;
            let graph = body.project()?;
            let Edge::Branch(yes, no) = graph.blocks[graph.entry].edge else {
                return Err("expected one branch".into());
            };
            for fault in ["edge", "root", "duplicate", "target", "missing"] {
                let mut wrong = call_cleanup::project(unit, "atJoin")?;
                let input = &mut wrong.input;
                match fault {
                    "edge" => input.blocks[input.entry].edge = Edge::Branch(no, yes),
                    "root" => {
                        let Op::CallUnit { arguments, .. } =
                            &mut input.blocks[yes].statements[0].op
                        else {
                            return Err("expected an owning call".into());
                        };
                        arguments[0].local = 1;
                    }
                    "duplicate" => {
                        input.blocks[no].statements = input.blocks[yes].statements.clone()
                    }
                    "target" if wrong.declarations.len() == 2 => wrong.declarations.swap(0, 1),
                    "target" => continue,
                    "missing" => input.blocks[yes].statements.clear(),
                    _ => unreachable!(),
                }
                // 重新计算所有清理事实。错误的交付图本身仍能通过逐路径标志检查。
                wrong.traces = trace::all_returns(input).unwrap();
                let flags = flow_flags(input).unwrap();
                flow_paths::verify_bounded_returns(input, &flags, &wrong.traces).unwrap();
                assert!(
                    check_paths(unit, "atJoin", &graph, &wrong).is_err(),
                    "{fault}"
                );
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn missing_bypass_or_reused_instance_breaks_the_path_witness() -> Result<(), String> {
    call_graph::with_source(CONDITIONAL, |unit| {
        let body = unit.function("atJoin")?;
        let graph = body.project()?;
        let loans = conditional::reference(&body, &graph)?;
        let mut wrong = call_cleanup::project(unit, "atJoin")?;
        let [yes, no] = &loans.paths;
        let kept = wrong.traces.remove(no).unwrap();
        assert!(check_paths(unit, "atJoin", &graph, &wrong).is_err());
        wrong.traces.insert(no.clone(), kept);
        let given = wrong.traces[yes][0];
        wrong.traces.get_mut(no).unwrap().insert(0, given);
        assert!(check_paths(unit, "atJoin", &graph, &wrong).is_err());
        wrong.traces.get_mut(no).unwrap().remove(0);
        wrong.traces.get_mut(yes).unwrap()[0].instance.occurrence += 1;
        assert!(check_paths(unit, "atJoin", &graph, &wrong).is_err());
        Ok(())
    })
}

#[test]
fn the_handed_off_resource_and_the_one_dropped_at_exit_have_distinct_roots() -> Result<(), String> {
    for (argument, slot) in [("original", 0), ("unrelated", 1)] {
        let text = STRAIGHT.replace("consume(original)", &format!("consume({argument})"));
        call_graph::with_source(&text, |unit| {
            let body = unit.function("atJoin")?;
            let graph = body.project()?;
            let loans = call_loans::reference(&body, &graph)?;
            let cleanup = call_cleanup::project(unit, "atJoin")?;
            call_loans::slots::verify(&body, &graph, &cleanup.input)?;
            let handoffs = loans.moves().collect::<Vec<_>>();
            assert_eq!(handoffs.len(), 1);
            assert!(cleanup.moves().eq(handoffs));
            let [given, kept] = cleanup.traces[&vec![0]].as_slice() else {
                return Err("expected one handoff followed by one drop".into());
            };
            assert_eq!(
                (given.owner, given.disposition),
                (slot, trace::Disposition::Own { argument: 0 })
            );
            assert_eq!(
                (kept.owner, kept.disposition),
                (1 - slot, trace::Disposition::Return)
            );
            // 两个根分别在入口的第 0、1 条语句构造一次。检查实际来源，防止混入另一轮实例。
            for (event, index) in [(given, slot), (kept, 1 - slot)] {
                let trace::Instance { site, occurrence } = event.instance;
                assert_eq!((site.block, site.init_index, occurrence), (0, index, 1));
            }

            let owned = unit.observe()?;
            assert_eq!(
                loans.verify(unit, &owned)?,
                call_loans::Evidence::ObservedPerTable
            );
            assert_eq!(cleanup.compare(&owned)?, call_cleanup::Comparison::Match);

            // 推迟无关根的构造不会触发使用后移动，但构造与调用的相对次序仍必须与源码相同。
            if slot == 0 {
                let mut late = cleanup.input.clone();
                late.blocks[0].statements.swap(1, 2);
                let plan = flow_flags(&late).unwrap();
                let traces = trace::all_returns(&late).unwrap();
                flow_paths::verify_bounded_returns(&late, &plan, &traces).unwrap();
                assert_eq!(
                    call_loans::slots::verify(&body, &graph, &late),
                    Err("B05: different initialization and call order".into())
                );
            }

            // 错传另一个同型资源仍有合法清理轨迹。图内一致不能证明传的是源码指定的根。
            let mut wrong = cleanup.input.clone();
            let Op::CallUnit { arguments, .. } =
                &mut wrong.blocks[0].statements.last_mut().unwrap().op
            else {
                return Err("expected the sink at the end".into());
            };
            arguments[0].local = 1 - slot;
            let plan = flow_flags(&wrong).unwrap();
            let traces = trace::all_returns(&wrong).unwrap();
            assert_eq!(
                flow_paths::verify_bounded_returns(&wrong, &plan, &traces),
                Ok(())
            );
            assert_eq!(
                call_loans::slots::verify(&body, &graph, &wrong),
                Err("B05: different argument slot or mode".into())
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn short_circuit_handoff_cannot_cross_to_the_bypass() -> Result<(), String> {
    for (op, taken, skipped) in [("&&", 1, 2), ("||", 2, 1)] {
        let text = short_circuit::handoff(op);
        call_graph::with_source(&text, |unit| {
            let graph = unit.function("atJoin")?.project()?;
            let mut cleanup = call_cleanup::project(unit, "atJoin")?;
            assert_eq!(
                check_paths(unit, "atJoin", &graph, &cleanup)?,
                (
                    Evidence::DeliveriesOnly,
                    call_cleanup::Comparison::Deferred {
                        deliveries: 1,
                        drops: 0,
                        conditional: 1,
                        unpublished: 1,
                    },
                )
            );

            // 跳过右侧时两个实例仍由调用者逆序释放。保留事件数也不能颠倒顺序。
            let bypass = &[0, skipped, 3][..];
            cleanup.traces.get_mut(bypass).unwrap().reverse();
            assert_eq!(
                check_paths(unit, "atJoin", &graph, &cleanup).unwrap_err(),
                "A06: different instance or path disposition"
            );
            cleanup.traces.get_mut(bypass).unwrap().reverse();

            let input = &mut cleanup.input;
            let reject = |plan: &FlowFlagPlan| {
                assert_eq!(
                    flow_paths::verify_bounded_returns(input, plan, &cleanup.traces),
                    Err(Failure::Invalid(
                        "cleanup flags differ from resource events"
                    ))
                );
            };
            // 分开破坏跳过路径需要的条件析构与交付路径需要的清标志动作。
            let mut missing = flow_flags(input).unwrap();
            let drops = missing.returns.get_mut(&3).unwrap();
            assert_eq!(drops.len(), 2);
            drops.retain(|slot| slot.always_owned);
            assert_eq!(drops.len(), 1);
            reject(&missing);
            let mut flags = flow_flags(input).unwrap();
            for writes in flags.writes.values_mut() {
                writes.retain(|w| w.owned);
            }
            reject(&flags);

            // 交换交付臂后重新生成自洽的计划和轨迹。只有回到同轮求值图才能识别这个错误。
            input.blocks.swap(taken, skipped);
            cleanup.traces = trace::all_returns(input).unwrap();
            let flags = flow_flags(input).unwrap();
            flow_paths::verify_bounded_returns(input, &flags, &cleanup.traces).unwrap();
            assert!(
                check_paths(unit, "atJoin", &graph, &cleanup).is_err(),
                "{op}"
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_short_circuit_handoff_has_no_linear_loan_or_cleanup_witness() -> Result<(), String> {
    for op in ["&&", "||"] {
        let text = CONDITIONAL.replace("if (flag)", &format!("if (flag {op} take(unrelated))"))
            + "\nfun take(own item: Resource): Boolean = true\n";
        call_graph::with_source(&text, |unit| {
            let body = unit.function("atJoin")?;
            let graph = body.project()?;
            body.verify(&graph)?;
            assert_eq!(
                call_loans::reference(&body, &graph).err().as_deref(),
                Some("B05: unsupported control flow")
            );
            assert!(conditional::reference(&body, &graph).is_err(), "{op}");
            assert!(call_cleanup::lower(unit, "atJoin").is_err(), "{op}");
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn every_branch_and_loop_visit_has_its_own_guarded_cleanup() -> Result<(), String> {
    for (source, name, paths) in [
        (STRAIGHT, "atJoin", 1),
        (CONDITIONAL, "atJoin", 2),
        (EARLY, "atJoin", 2),
        (REINITIALIZED, "atJoin", 2),
        (LIVE, "replaceIf", 2),
        (LOOP, "atJoin", 3),
    ] {
        call_graph::with_source(source, |unit| {
            let reference = call_cleanup::project(unit, name)?;
            let input = &reference.input;
            let mut plan = flow_flags(input).map_err(|e| format!("{e:?}"))?;
            assert_eq!(reference.traces.len(), paths, "{source}");
            let check = |plan: &FlowFlagPlan| {
                flow_paths::verify_bounded_returns(input, plan, &reference.traces)
            };
            assert_eq!(check(&plan), Ok(()), "{source}");

            // 保持轨迹不动，只破坏执行清理所需的一项计划。
            match source {
                CONDITIONAL => {
                    for writes in plan.writes.values_mut() {
                        writes.retain(|w| w.owned);
                    }
                }
                LIVE => plan.overwrites.clear(),
                LOOP => plan.storage_ends.clear(),
                REINITIALIZED => {
                    for actions in plan.returns.values_mut() {
                        actions.reverse();
                    }
                }
                _ => plan.returns.clear(),
            }
            assert_eq!(
                check(&plan),
                Err(Failure::Invalid(
                    "cleanup flags differ from resource events"
                )),
                "{source}"
            );
            Ok(())
        })?;
    }
    Ok(())
}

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

use call_cleanup::{CONDITIONAL, EARLY, LIVE, LOOP, REINITIALIZED, STRAIGHT};
use lang_frontend_kernel::{
    Failure,
    cleanup::{FlowFlagPlan, flow_flags, trace},
    input::Op,
};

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

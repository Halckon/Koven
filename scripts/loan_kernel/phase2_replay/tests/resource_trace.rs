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
#[path = "resource_trace/guard.rs"]
mod guard;
#[path = "call_graph/guarded.rs"]
mod guarded;
#[allow(dead_code)]
mod host;
#[path = "resource_trace/iteration.rs"]
mod iteration;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;
#[path = "call_cleanup/short_circuit.rs"]
mod short_circuit;

use call_cleanup::{CONDITIONAL, EARLY, LIVE, LOOP, REINITIALIZED, STRAIGHT};
use call_graph::{Graph, Kind, Unit};
use call_loans::{Evidence, conditional};
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::CompilationUnitOwnership,
    type_checking::{UnitCallTarget, UnitExpressionId, UnitTypeId},
};
use lang_frontend_kernel::{
    Failure,
    cleanup::{FlowFlagPlan, ResourceId, flow_flags, trace},
    input::{Edge, Input, Local, Mode, Op, Root, Span, Statement, TypeClass},
};
use std::collections::BTreeMap;

/// 来源按声明顺序分配类型槽。形参与实参一起改到另一个同分类的槽也必须失败。
fn matches_resource_slot(
    input: &Input,
    types: &mut BTreeMap<UnitTypeId, usize>,
    local: &Local,
    ty: UnitTypeId,
    scoped: bool,
) -> bool {
    let next = types.len();
    local.root == Root::Owned
        && local.scoped == scoped
        && local.ty == *types.entry(ty).or_insert(next)
        && input.types.get(local.ty) == Some(&TypeClass::LexicalResource)
}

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
    if matches!(
        graph.blocks.get(graph.entry).map(|b| b.edge),
        Some(Edge::Goto(_))
    ) {
        let visits = call_loans::iteration::reference(&body, graph)?;
        iteration::check(graph, cleanup, &visits)?;
        return compare(unit, cleanup, |owned| visits.calls.verify(unit, owned));
    }
    let loans = conditional::reference(&body, graph)?;
    let input = &cleanup.input;
    let guarded = graph.blocks.iter().filter(|b| b.guard.is_some()).count() == 2;
    if input.entry != graph.entry
        || input.blocks.len() != graph.blocks.len()
        || cleanup.traces.len() != if guarded { 4 } else { 2 }
        || (guarded
            && (input.locals.iter().any(|local| local.mutable)
                || cleanup.declarations.len() != 2
                || input.callees.len() != 2))
        || cleanup.reachable.is_some() != guarded
        || cleanup.reachable.as_ref().is_some_and(|paths| {
            paths.len() != loans.paths.len() || !loans.paths.iter().all(|p| paths.contains(p))
        })
        || !cleanup.moves().eq(loans.calls.moves())
    {
        return Err("A06: different paths or static handoffs".into());
    }
    let entry = &input.blocks[input.entry];
    if entry.statements.len() != loans.slots.len() || input.locals.len() != loans.slots.len() {
        return Err("A06: different entry owner".into());
    }
    let mut types = BTreeMap::new();
    for (i, &(symbol, span)) in loans.slots.iter().enumerate() {
        let init = &entry.statements[i];
        let ty = body
            .facts()
            .typed
            .symbol_type(symbol)
            .ok_or("A06: missing source type")?;
        if !matches!(init.op, Op::Init(slot) if slot == i)
            || init.span != span
            || !matches_resource_slot(input, &mut types, &input.locals[i], ty, false)
        {
            return Err("A06: different entry owner".into());
        }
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
    // 已按源码比对静态交付序列。按调用点逐块核销，块号重排不能改变交付顺序。
    let mut moves: BTreeMap<_, _> = loans.calls.moves().map(|m| (m.0, m)).collect();
    let mut handoffs = vec![vec![]; graph.blocks.len()];
    for (id, source) in graph.blocks.iter().enumerate() {
        let block = &input.blocks[id];
        let same_edge = match (source.edge, block.edge) {
            (Edge::Return, Edge::Return) => true,
            (Edge::Goto(a), Edge::Goto(b)) => a == b,
            (Edge::Branch(a, b), Edge::Branch(c, d)) => {
                (a, b) == (c, d)
                    && source.steps.last().map(|s| host::bytes(s.span)) == Some(block.span)
            }
            _ => false,
        };
        if !same_edge {
            return Err("A06: different guard or arm order".into());
        }
        if id == graph.entry {
            continue;
        }
        let mut statements = block.statements.iter();
        for step in &source.steps {
            let Kind::Call(call) = &step.kind else {
                continue;
            };
            if !matches!(call.target, UnitCallTarget::Declaration(_)) {
                continue;
            }
            let owner = check_handoff(
                cleanup,
                step,
                statements
                    .next()
                    .ok_or("A06: missing call on selected arm")?,
                moves.remove(&step.id).ok_or("A06: missing arm handoff")?,
                &loans.slots,
            )?;
            handoffs[id].push(owner);
        }
        if statements.next().is_some() {
            return Err("A06: extra handoff on selected arm".into());
        }
    }
    if !moves.is_empty() {
        return Err("A06: extra static handoff".into());
    }
    for path in &loans.paths {
        let mut expected = Vec::new();
        let mut live = vec![true; loans.slots.len()];
        for (step, &block) in path.iter().enumerate() {
            for (statement, &owner) in handoffs[block].iter().enumerate() {
                if !live[owner] {
                    return Err("A06: duplicate arm handoff".into());
                }
                live[owner] = false;
                expected.push(event(
                    owner,
                    step,
                    statement,
                    Disposition::Own { argument: 0 },
                ));
            }
        }
        let exit = path.len() - 1;
        let block = &input.blocks[path[exit]];
        if !matches!(block.edge, Edge::Return)
            || block.span != body.facts().exit_span(graph, path[exit])?
        {
            return Err("A06: different return site".into());
        }
        let end = handoffs[path[exit]].len();
        for (owner, retained) in live.into_iter().enumerate().rev() {
            if retained {
                expected.push(event(owner, exit, end, Disposition::Return));
            }
        }
        if cleanup.traces.get(path) != Some(&expected) {
            return Err("A06: different instance or path disposition".into());
        }
    }
    compare(unit, cleanup, |owned| loans.verify(unit, owned))
}

/// 条件臂和循环体都要核对实际的调用指令。事件中的槽号不能证明被调方和实参区间。
fn check_handoff(
    cleanup: &call_cleanup::Reference<'_>,
    step: &call_graph::Step,
    statement: &Statement,
    (site, value, root): (UnitExpressionId, UnitExpressionId, UnitSymbolId),
    slots: &[(UnitSymbolId, Span)],
) -> Result<usize, String> {
    let Kind::Call(call) = &step.kind else {
        return Err("A06: missing source call".into());
    };
    let Op::CallUnit {
        callee,
        arguments,
        reserved_receiver: false,
    } = &statement.op
    else {
        return Err("A06: expected an owning call".into());
    };
    let ([arg], [source], Some([formal])) = (
        arguments.as_slice(),
        call.arguments.as_slice(),
        cleanup.input.callees.get(*callee).map(Vec::as_slice),
    ) else {
        return Err("A06: expected one argument".into());
    };
    if site != step.id
        || statement.span != host::bytes(step.span)
        || cleanup
            .declarations
            .get(*callee)
            .copied()
            .map(UnitCallTarget::Declaration)
            != Some(call.target)
        || value != source.id
        || arg.span != host::bytes(source.span)
        || slots.get(arg.local).map(|slot| slot.0) != Some(root)
        || arg.field.is_some()
        || arg.element.is_some()
        || arg.receiver
        || arg.name.is_some()
        || formal.mode != Mode::Own
        || cleanup.input.locals.get(arg.local).map(|l| l.ty) != Some(formal.ty)
    {
        return Err("A06: different call or argument root".into());
    }
    Ok(arg.local)
}

fn compare(
    unit: &Unit<'_>,
    cleanup: &call_cleanup::Reference<'_>,
    verify: impl FnOnce(&CompilationUnitOwnership) -> Result<Evidence, String>,
) -> Result<(Evidence, call_cleanup::Comparison), String> {
    let input = &cleanup.input;
    let flags = flow_flags(input).map_err(|e| format!("{e:?}"))?;
    flow_paths::verify_bounded_returns(input, &flags, &cleanup.traces)
        .map_err(|e| format!("{e:?}"))?;
    let owned = unit.observe()?;
    let evidence = verify(&owned)?;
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
    for (text, [taken, skipped], owner) in short_circuit::cases() {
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
            let missing = cleanup.traces.remove(bypass).unwrap();
            assert!(check_paths(unit, "atJoin", &graph, &cleanup).is_err());
            cleanup.traces.insert(bypass.to_vec(), missing);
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

            // 换根、移动到跳过臂、换出口位置或类型槽后，纯资源计划仍然自洽。
            for fault in ["arm", "root", "exit", "type"] {
                let mut candidate = call_cleanup::lower(unit, "atJoin")?;
                let input = &mut candidate.input;
                match fault {
                    "arm" => input.blocks.swap(taken, skipped),
                    "root" => {
                        let Op::CallUnit { arguments, .. } =
                            &mut input.blocks[taken].statements[0].op
                        else {
                            return Err("expected a RHS handoff".into());
                        };
                        arguments[0].local = 1 - owner;
                    }
                    "exit" => input.blocks[3].span = input.blocks[input.entry].span,
                    "type" => {
                        input.types.push(TypeClass::LexicalResource);
                        input.locals[owner].ty = 1;
                        input.callees[0][0].ty = 1;
                    }
                    _ => unreachable!(),
                }
                cleanup.traces = trace::all_returns(input).unwrap();
                let flags = flow_flags(input).unwrap();
                flow_paths::verify_bounded_returns(input, &flags, &cleanup.traces).unwrap();
                assert!(candidate.resolve_bindings().is_err(), "B06 {fault}");
                cleanup.input = candidate.input;
                assert!(
                    check_paths(unit, "atJoin", &graph, &cleanup).is_err(),
                    "A06 {fault}"
                );
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn short_circuit_keeps_the_explicit_return_and_distinct_resource_types() -> Result<(), String> {
    let source = short_circuit::source("val result = flag && take(unrelated)")
        .replace("val original = Resource", "val original = Parcel")
        .replace("println(\"join\")", "println(\"join\")\n    return")
        + "\nclass Parcel(val name: String) { deinit() { println(this.name) } }\n";
    call_graph::with_source(&source, |unit| {
        let graph = unit.function("atJoin")?.project()?;
        let cleanup = call_cleanup::project(unit, "atJoin")?;
        let exit = cleanup.input.blocks[3].span;
        assert_eq!(&source[exit.start..exit.end], "return");
        assert_ne!(cleanup.input.locals[0].ty, cleanup.input.locals[1].ty);
        check_paths(unit, "atJoin", &graph, &cleanup)?;
        Ok(())
    })
}

#[test]
fn short_circuit_initializer_rejects_computed_sources_and_indirect_control() -> Result<(), String> {
    for text in [
        short_circuit::source("val result = flag && true"),
        short_circuit::source("val result: Boolean? = flag && take(unrelated)"),
        short_circuit::source("val result = flag || take(original)")
            .replace("own item", "borrow item"),
        short_circuit::source("val result = !flag && take(unrelated)"),
        short_circuit::source("val result = flag || !take(unrelated)"),
        short_circuit::source("val result = flag && take(make())")
            + "\nfun make(): Resource = Resource(\"temp\")\n",
        short_circuit::source(
            "val result = flag || take(original)\n    if (!result) consume(unrelated)",
        ),
    ] {
        call_graph::with_source(&text, |unit| {
            let body = unit.function("atJoin")?;
            let graph = body.project()?;
            body.verify(&graph)?;
            assert!(conditional::reference(&body, &graph).is_err(), "{text}");
            assert!(call_cleanup::lower(unit, "atJoin").is_err(), "{text}");
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_short_circuit_guard_has_no_linear_loan_witness() -> Result<(), String> {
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
            conditional::reference(&body, &graph)?;
            call_cleanup::lower(unit, "atJoin")?.resolve_bindings()?;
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

//! B05：诊断相同仍须核对每个操作数绑定的真实根和同步借用动作。
#[allow(dead_code)]
mod call_graph;
mod call_loans;
#[allow(dead_code)]
#[path = "baseline/compare.rs"]
mod compare;
#[path = "call_graph/guarded.rs"]
mod guarded;
#[allow(dead_code)]
mod host;
#[path = "call_cleanup/iteration.rs"]
mod iteration;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;
#[path = "call_cleanup/short_circuit.rs"]
mod short_circuit;

use call_loans::{Effect, Event, Evidence};
use lang_frontend::ownership_checking::{
    UnitIterationCleanupAction as Cleanup, UnitLoanAction as Action,
    kernel_projection::project_function,
};
use lang_frontend::type_checking::{BuiltinType, UnitCallTarget};
use lang_frontend_kernel::{
    input::{Edge, ElementIndex, Input, Op, Root},
    ownership::linear_diagnostics,
};

const AFTER: &str = include_str!("../../differential_cases/move-after-shared-call.ko");

#[test]
fn short_circuit_delivers_only_the_selected_rhs_root_and_defers_the_join() -> Result<(), String> {
    for (source, [rhs, skipped], owner) in short_circuit::cases() {
        call_graph::with_source(&source, |unit| {
            let body = unit.function("atJoin")?;
            let graph = body.project()?;
            let mut loans = call_loans::conditional::reference(&body, &graph)?;
            let Edge::Branch(yes, no) = graph.blocks[graph.entry].edge else {
                return Err("expected a guarded handoff".into());
            };
            assert_eq!([loans.paths[0][1], loans.paths[1][1]], [yes, no]);
            assert_eq!(loans.paths[0].last(), loans.paths[1].last());
            assert!(graph.blocks[skipped].steps.is_empty());
            assert_eq!(
                loans
                    .paths
                    .iter()
                    .filter(|path| path.contains(&rhs))
                    .count(),
                1
            );
            let [value, call] = graph.blocks[rhs].steps.as_slice() else {
                return Err("expected exactly one argument and one call".into());
            };
            let f = body.facts();
            assert!(f.unary_call(call.id.expression()).is_err());
            let (selected, arg) =
                f.unary_call_returning(call.id.expression(), BuiltinType::Boolean)?;
            assert_eq!(
                selected.target(),
                UnitCallTarget::Declaration(unit.function("take")?.declaration().id())
            );
            assert_eq!(f.id(arg), value.id);
            let root = f.named_symbol(arg)?;
            assert_eq!(loans.slots.len(), 2);
            assert_eq!(loans.slots[owner].0, root);
            assert!(loans.calls.moves().eq([(call.id, value.id, root)]));
            let owned = unit.observe()?;
            assert_eq!(loans.verify(unit, &owned)?, Evidence::DeliveriesOnly);
            assert_eq!(
                loans.calls.verify(unit, &owned).unwrap_err(),
                "B05: different deferred ownership facts"
            );
            // 合流延后并不豁免已发布的交付。漏掉 RHS 交付必须与真实前端记录不符。
            loans.calls.events.clear();
            assert_eq!(
                loans.verify(unit, &owned).unwrap_err(),
                "B05: different value delivery order"
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn short_guard_preserves_static_calls_and_the_two_actual_returns() -> Result<(), String> {
    // 依次枚举 flag 为真和假时 if 选中的臂。4 为真臂，5 为跳过臂。
    for (op, result, [yes, no]) in [
        ("&&", true, [4, 5]),
        ("&&", false, [5, 5]),
        ("||", true, [4, 4]),
        ("||", false, [4, 5]),
    ] {
        let source = short_circuit::guarded(op, result);
        call_graph::with_source(&source, |unit| {
            let body = unit.function("atJoin")?;
            let graph = body.project()?;
            let mut loans = call_loans::conditional::reference(&body, &graph)?;
            assert_eq!(loans.paths, [vec![0, 1, 3, yes, 6], vec![0, 2, 3, no, 6]]);
            let moves = loans.calls.moves().collect::<Vec<_>>();
            assert_eq!(moves.len(), 2);
            for ((site, arg, root), (name, slot, result)) in moves.into_iter().zip([
                ("take", 1, BuiltinType::Boolean),
                ("consume", 0, BuiltinType::Unit),
            ]) {
                let f = body.facts();
                let (selected, value) = f.unary_call_returning(site.expression(), result)?;
                assert_eq!(
                    selected.target(),
                    UnitCallTarget::Declaration(unit.function(name)?.declaration().id())
                );
                assert_eq!((arg, root), (f.id(value), loans.slots[slot].0));
            }
            let owned = unit.observe()?;
            assert_eq!(loans.verify(unit, &owned)?, Evidence::DeliveriesOnly);
            assert_eq!(owned.deferred().len(), 2);
            // 即使 && 右值恒假，普通表仍登记两个静态调用点，不能省去或逆序。
            loans.calls.events.reverse();
            assert_eq!(
                loans.verify(unit, &owned).unwrap_err(),
                "B05: different value delivery order"
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn short_circuit_requires_a_direct_owning_call_with_an_unused_result() -> Result<(), String> {
    for source in [
        short_circuit::source("flag && take(unrelated)").replace("own item", "borrow item"),
        short_circuit::source("flag || !take(unrelated)"),
        short_circuit::source("var result = flag && take(unrelated)"),
        short_circuit::source("flag || take(unrelated)\n    take(original)"),
    ] {
        call_graph::with_source(&source, |unit| {
            let body = unit.function("atJoin")?;
            let graph = body.project()?;
            body.verify(&graph)?;
            assert!(
                call_loans::conditional::reference(&body, &graph).is_err(),
                "{source}"
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn exclusive_calls_to_the_same_sink_are_different_static_deliveries() -> Result<(), String> {
    let source = include_str!("../../differential_cases/cleanup-conditional-after-join.ko")
        .replace(
            "consume(original)\n    }",
            "consume(original)\n    } else { consume(original) }",
        );
    call_graph::with_source(&source, |unit| {
        let body = unit.function("atJoin")?;
        let graph = body.project()?;
        assert_eq!(
            call_loans::reference(&body, &graph).err().as_deref(),
            Some("B05: unsupported control flow")
        );
        let loans = call_loans::conditional::reference(&body, &graph)?;
        let [(left, a, root), (right, b, other)] = loans.calls.moves().collect::<Vec<_>>()[..]
        else {
            return Err("expected both source calls".into());
        };
        assert_ne!(left, right);
        assert_ne!(a, b);
        assert_eq!(root, other);
        assert_eq!(loans.slots[0].0, root);
        assert_eq!(loans.paths, [vec![0, 1, 3], vec![0, 2, 3]]);
        assert_eq!(
            loans.verify(unit, &unit.observe()?)?,
            Evidence::ObservedPerTable
        );
        call_graph::with_source(&source, |other| {
            assert!(
                call_loans::conditional::reference(&body, &other.function("atJoin")?.project()?)
                    .is_err()
            );
            assert!(loans.verify(unit, &other.observe()?).is_err());
            Ok(())
        })?;
        Ok(())
    })
}

#[test]
fn only_repeating_a_move_on_the_same_arm_rejects_the_unit() -> Result<(), String> {
    let source =
        include_str!("../../differential_cases/cleanup-conditional-early-return-control.ko")
            .replace(
                "consume(original)",
                "consume(original)\n        consume(original)",
            );
    call_graph::with_source(&source, |unit| {
        let body = unit.function("atJoin")?;
        let loans = call_loans::conditional::reference(&body, &body.project()?)?;
        assert!(matches!(loans.calls.errors[..], [("L0131", _, _, Some(_))]));
        let owned = unit.observe()?;
        assert_eq!(loans.verify(unit, &owned)?, Evidence::Rejected);
        assert_eq!(
            compare::compare_observed(
                owned,
                body.facts().ast.source_id(),
                loans.calls.errors.into_iter()
            )?,
            compare::Comparison::Match
        );
        Ok(())
    })
}

fn with_projection(
    text: &str,
    check: impl FnOnce(&call_graph::Body<'_>, &call_graph::Graph<'_>, Input) -> Result<(), String>,
) -> Result<(), String> {
    call_graph::with_source(text, |unit| {
        let body = unit.function("transfer")?;
        let graph = body.project()?;
        body.verify(&graph)?;
        let f = body.facts();
        let projection = project_function(text, f.ast, f.names, f.typed, body.declaration())?;
        let mut input = projection.single()?.clone();
        // 显式 return 后，当前通用投影会创建一个空的不可达块。
        if let [entry, tail] = &input.blocks[..]
            && input.entry == 0
            && matches!((entry.edge, tail.edge), (Edge::Return, Edge::Return))
            && tail.statements.is_empty()
        {
            input.blocks.pop();
        }
        assert_eq!(projection.check(), Ok(()));
        check(&body, &graph, input)
    })
}

#[test]
fn swapping_equal_typed_slots_cannot_hide_behind_matching_diagnostics() -> Result<(), String> {
    let text = AFTER.replace("own second", "borrow second");
    with_projection(&text, |body, graph, mut input| {
        assert!(linear_diagnostics(&input).unwrap().is_empty());
        call_loans::slots::verify(body, graph, &input)?;
        let mut wrong = input.clone();
        let args = input.blocks[0]
            .statements
            .iter_mut()
            .find_map(|s| match &mut s.op {
                Op::CallUnit { arguments, .. } => Some(arguments),
                _ => None,
            })
            .unwrap();
        let [a, b] = args.as_mut_slice() else {
            panic!("expected two roots")
        };
        assert_ne!(a.local, b.local);
        std::mem::swap(&mut a.local, &mut b.local);
        assert!(linear_diagnostics(&input).unwrap().is_empty());
        assert!(call_loans::slots::verify(body, graph, &input).is_err());
        // 两个根都可返回，因此按槽号交错返回也不会改变诊断。
        let returned = wrong.blocks[0].statements.last_mut().unwrap();
        assert!(matches!(returned.op, Op::Move(0)));
        returned.op = Op::Move(1);
        assert!(linear_diagnostics(&wrong).unwrap().is_empty());
        assert!(call_loans::slots::verify(body, graph, &wrong).is_err());
        Ok(())
    })
}

const DURING: &str = include_str!("../../differential_cases/move-during-shared-call.ko");
const DISTINCT: &str = include_str!("../../differential_cases/exclusive-call-distinct-owner.ko");
const READ: &str = include_str!("../../differential_cases/receiver-reservation-completed-read.ko");
const HELD: &str = include_str!("../../differential_cases/receiver-reservation-live-shared.ko");
const MOVE: &str = include_str!("../../differential_cases/receiver-reservation-move.ko");

fn replay(source: &str, codes: &[&str], gaps: usize) -> Result<(), String> {
    call_graph::with_source(source, |unit| {
        let body = unit.function("transfer")?;
        let trace = call_loans::reference(&body, &body.project()?)?;
        assert!(
            trace
                .errors
                .iter()
                .map(|row| row.0)
                .eq(codes.iter().copied()),
            "{source} {:?}",
            trace.errors
        );
        let owned = unit.observe()?;
        match trace.verify(unit, &owned)? {
            Evidence::ObservedPerTable => assert!(codes.is_empty() && gaps == 0, "{source}"),
            Evidence::DeliveriesOnly => return Err("unexpected deferral on a straight path".into()),
            Evidence::Rejected => assert!(!codes.is_empty() && gaps == 0, "{source}"),
            Evidence::UnpublishedEnds(ids) => {
                assert!(codes.is_empty() && gaps != 0, "{source}");
                assert_eq!(ids.len(), gaps);
            }
        }
        assert_eq!(
            compare::compare_observed(
                owned,
                body.facts().ast.source_id(),
                trace.errors.into_iter()
            )?,
            compare::Comparison::Match,
            "{source}"
        );
        Ok(())
    })
}

#[test]
fn named_operands_keep_the_selected_formal_and_move_source() -> Result<(), String> {
    replay(AFTER, &[], 0)?;
    replay(DURING, &["L0135"], 0)?;
    replay(
        &DURING.replace("original, original", "second = original, first = original"),
        &["L0131"],
        0,
    )?;
    let reordered = AFTER.replace(
        "original, unrelated",
        "second = unrelated, first = original",
    );
    let text = format!("fun inspect(first: Int, own second: Resource) {{}}\n{reordered}");
    replay(&text, &[], 0)?;
    call_graph::with_source(&text, |unit| {
        let body = unit.function("transfer")?;
        let trace = call_loans::reference(&body, &body.project()?)?;
        let [(call, argument, root)] = trace.moves().collect::<Vec<_>>()[..] else {
            panic!("expected exactly one successful move")
        };
        let f = body.facts();
        assert_eq!(root, f.named_symbol(argument.expression())?);
        assert_eq!(
            f.typed.call(call).unwrap().arguments()[0].parameter_index(),
            1
        );
        assert!(
            matches!(&trace.events[..], [Event::Apply(Effect::Move, _), Event::Apply(Effect::Shared, a), Event::End(b)] if a == b)
        );
        Ok(())
    })
}

#[test]
fn explicit_inout_is_immediate_and_only_observable_ends_are_compared() -> Result<(), String> {
    replay(DISTINCT, &[], 1)?;
    let same = DISTINCT.replace("&original, unrelated", "&original, original");
    replay(&same, &["L0135"], 0)?;
    replay(
        &same.replace(
            "&original, original",
            "second = original, first = & /* 标记 */ original",
        ),
        &["L0135"],
        0,
    )?;
    replay(
        &DISTINCT.replace("var original", "val original"),
        &["L0134"],
        0,
    )?;
    replay(&HELD.replace("link(worker)", "link(output)"), &[], 1)
}

#[test]
fn only_live_reads_conflict_at_receiver_activation() -> Result<(), String> {
    replay(READ, &[], 0)?;
    replay(HELD, &["L0135"], 0)?;
    replay(MOVE, &["L0135"], 0)?;
    let text = READ
        .replace(
            "fun transfer",
            "fun look(h: Counter): Int = 0\nfun transfer",
        )
        .replace("worker.read()", "look(worker)");
    replay(&text, &[], 0)?;
    let mutation = READ
        .replace(
            "fun transfer",
            "fun bump(inout h: Counter): Int = 0\nfun transfer",
        )
        .replace("worker.read()", "bump(&worker)");
    replay(&mutation, &["L0135"], 0)
}

#[test]
fn copying_a_root_preserves_it_for_the_next_read() -> Result<(), String> {
    let text =
        "fun pair(own left: Int, own right: Int) {}\nfun transfer() { val n = 1; pair(n, n) }";
    replay(text, &[], 0)?;
    call_graph::with_source(text, |unit| {
        let body = unit.function("transfer")?;
        let trace = call_loans::reference(&body, &body.project()?)?;
        assert!(matches!(
            trace.events[..],
            [Event::Apply(Effect::Copy, _), Event::Apply(Effect::Copy, _)]
        ));
        Ok(())
    })
}

#[test]
fn missing_inner_end_or_early_activation_fails_even_with_matching_descriptors() -> Result<(), String>
{
    call_graph::with_source(READ, |unit| {
        let body = unit.function("transfer")?;
        let mut trace = call_loans::reference(&body, &body.project()?)?;
        let [
            Event::Apply(Effect::Reserve, receiver),
            Event::Apply(Effect::Shared, inner),
            Event::End(inner_end),
            Event::Apply(Effect::Temporary, _),
            Event::Activate(activated),
            Event::End(outer_end),
        ] = trace.events[..]
        else {
            panic!("unexpected nested receiver sequence")
        };
        assert_eq!(inner, inner_end);
        assert_eq!(receiver, activated);
        assert_eq!(receiver, outer_end);
        let observed = unit.observe()?;
        assert_eq!(trace.verify(unit, &observed)?, Evidence::ObservedPerTable);
        trace.events.swap(3, 4);
        // 两张 E2 表分别仍匹配。交付和激活跨表错序须由独立源码顺序检查发现。
        assert!(
            trace
                .verify_actions(observed.loan_action_observations()[0].actions())?
                .is_empty()
        );
        assert!(
            trace
                .verify(unit, &observed)
                .unwrap_err()
                .contains("source evaluation"),
            "activation before argument delivery"
        );
        trace.events.swap(3, 4);
        trace.events.swap(2, 4);
        assert!(trace.verify(unit, &observed).is_err());
        trace.events.swap(2, 4);
        trace.events.remove(2);
        assert!(trace.verify(unit, &observed).is_err());
        Ok(())
    })
}

#[test]
fn identical_source_cannot_cross_analysis_rounds() -> Result<(), String> {
    call_graph::with_source(AFTER, |unit| {
        let body = unit.function("transfer")?;
        let trace = call_loans::reference(&body, &body.project()?)?;
        call_graph::with_source(AFTER, |other| {
            let owned = other.observe()?;
            assert!(trace.verify(other, &owned).is_err());
            assert!(trace.verify(unit, &owned).is_err());
            Ok(())
        })
    })
}

#[test]
fn real_end_tokens_are_checked_in_reverse_order_including_the_inner_return() -> Result<(), String> {
    let source = AFTER.replace("own second", "borrow second");
    for text in [&source[..], READ] {
        call_graph::with_source(text, |unit| {
            let body = unit.function("transfer")?;
            let trace = call_loans::reference(&body, &body.project()?)?;
            let owned = unit.observe()?;
            assert_eq!(trace.verify(unit, &owned)?, Evidence::ObservedPerTable);
            let mut actions = owned.loan_action_observations()[0].actions().to_vec();
            let ends: Vec<_> = actions
                .iter()
                .enumerate()
                .filter_map(|(i, action)| {
                    matches!(
                        action,
                        Action::ReceiverEnd(_)
                            | Action::Cleanup {
                                action: Cleanup::EndCallLoan(_),
                                ..
                            }
                    )
                    .then_some(i)
                })
                .collect();
            let [first, second] = ends[..] else {
                panic!("expected two observable ends")
            };
            actions.swap(first, second);
            assert!(trace.verify_actions(&actions).is_err());
            actions.swap(first, second);
            actions.remove(first);
            assert!(trace.verify_actions(&actions).is_err());
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn missing_an_unpublished_end_still_breaks_the_reference_order() -> Result<(), String> {
    call_graph::with_source(DISTINCT, |unit| {
        let body = unit.function("transfer")?;
        let mut trace = call_loans::reference(&body, &body.project()?)?;
        let owned = unit.observe()?;
        assert!(matches!(
            trace.verify(unit, &owned)?,
            Evidence::UnpublishedEnds(_)
        ));
        assert!(matches!(trace.events.pop(), Some(Event::End(_))));
        assert!(trace.verify(unit, &owned).is_err());
        Ok(())
    })
}

#[test]
fn argument_loans_span_later_operands_but_not_the_next_call() -> Result<(), String> {
    let pre = "class R(val id: Int)
        fun look(r: R): Int = 0
        fun bump(inout r: R): Int = 0
        fun take(own r: R): Int = 0
        fun pair(left: R, own right: Int) {}
        fun write(inout left: R, own right: Int) {}
        fun transfer() { var a = R(1); ";
    for (body, codes) in [
        ("pair(a, look(a)); take(a)", &[][..]),
        (
            "pair(a, take(a)); take(a); look(a)",
            &["L0135", "L0131"][..],
        ),
        ("pair(a, bump(&a))", &["L0135"][..]),
        ("pair(a, take(a))", &["L0135"][..]),
        ("pair(right = take(a), left = a)", &["L0131"][..]),
        ("write(&a, look(a))", &["L0135"][..]),
    ] {
        replay(&format!("{pre}{body} }}"), codes, 0)?;
    }
    Ok(())
}

#[test]
fn uncovered_effects_do_not_count_as_matches() {
    for text in [
        AFTER.replace(
            "inspect(original, unrelated)",
            "if (true) { inspect(original, unrelated) }",
        ),
        AFTER
            .replace("first: Resource", "first: Int")
            .replace("inspect(original,", "inspect(original.id,"),
        AFTER.replace("val unrelated = Resource(2)", "val unrelated = original"),
        AFTER.replace("Resource(1)", "Resource(originalId())") + "\nfun originalId(): Int = 1\n",
    ] {
        let result = call_graph::with_source(&text, |unit| {
            let body = unit.function("transfer")?;
            call_loans::reference(&body, &body.project()?).map(|_| ())
        });
        assert!(
            result.unwrap_err().starts_with("B05: unsupported"),
            "{text}"
        );
    }
}

#[test]
fn a_marker_and_its_name_are_separate_projection_sites() -> Result<(), String> {
    let named = DISTINCT.replace(
        "&original, unrelated",
        "second = unrelated, first = & /* 写 */ original",
    );
    for source in [DISTINCT, &named] {
        with_projection(source, |body, graph, mut input| {
            call_loans::slots::verify(body, graph, &input)?;
            let marker = input.blocks[0]
                .statements
                .iter_mut()
                .find_map(|s| match &mut s.op {
                    Op::CallUnit { arguments, .. } => {
                        arguments.iter_mut().find(|a| a.name.is_some())
                    }
                    _ => None,
                })
                .unwrap();
            assert_eq!(&source[marker.span.start..marker.span.end], "&");
            let name = marker.name.unwrap();
            assert_eq!(&source[name.start..name.end], "original");
            marker.span.end = name.end;
            assert!(call_loans::slots::verify(body, graph, &input).is_err());
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn each_tracked_declaration_has_one_slot_with_its_own_capability() -> Result<(), String> {
    let text = AFTER
        .replace("own second", "borrow second")
        .replace("original, unrelated", "original, original");
    with_projection(&text, |body, graph, input| {
        call_loans::slots::verify(body, graph, &input)?;
        for edit in [
            |wrong: &mut Input| {
                let steps = &mut wrong.blocks[0].statements;
                steps[1].span = steps[0].span;
                let Op::CallUnit { arguments, .. } = &mut steps[2].op else {
                    panic!("expected a call")
                };
                arguments[1].local = 1;
            },
            |wrong: &mut Input| {
                wrong.blocks[0].statements.remove(1);
                wrong.locals.pop();
            },
            |wrong: &mut Input| {
                let Op::CallUnit { arguments, .. } = &mut wrong.blocks[0].statements[2].op else {
                    panic!("expected a call")
                };
                arguments[0].element = Some(ElementIndex::Unknown);
            },
            |wrong: &mut Input| wrong.locals[1].root = Root::Shared,
            |wrong: &mut Input| wrong.locals[1].scoped = true,
            |wrong: &mut Input| wrong.locals.push(wrong.locals[1].clone()),
        ] {
            let mut wrong = input.clone();
            edit(&mut wrong);
            assert!(
                call_loans::slots::verify(body, graph, &wrong).is_err(),
                "{wrong:?}"
            );
        }
        Ok(())
    })
}

#[test]
fn a_copyable_root_only_has_a_kernel_slot_after_exclusive_use() -> Result<(), String> {
    let pair =
        "fun pair(own left: Int, own right: Int) {}\nfun transfer() { val n = 1; pair(n, n) }";
    with_projection(pair, |body, graph, input| {
        assert!(input.locals.is_empty());
        assert!(
            call_loans::slots::verify(body, graph, &input)
                .unwrap_err()
                .starts_with("B05: unsupported")
        );
        Ok(())
    })?;
    let touch =
        "fun touch(inout n: Int) {}\nfun transfer(): Int { var n = 1; touch(&n); return n }";
    replay(touch, &[], 1)?;
    with_projection(touch, |body, graph, input| {
        assert_eq!(input.locals.len(), 1);
        assert!(matches!(
            input.blocks[0].statements.last().unwrap().op,
            Op::Move(0)
        ));
        call_loans::slots::verify(body, graph, &input)
    })
}

#[test]
fn a_call_without_operands_must_still_be_entered_and_dispatch() -> Result<(), String> {
    let text = "fun ping() {}\nfun transfer() { ping() }";
    call_graph::with_source(text, |unit| {
        let body = unit.function("transfer")?;
        let graph = body.project()?;
        let mut trace = call_loans::reference(&body, &graph)?;
        let owned = unit.observe()?;
        let [site] = &graph.blocks[graph.entry].steps[..] else {
            panic!("expected one call")
        };
        assert!(owned.call_site_was_entered(site.id));
        assert_eq!(owned.call_may_dispatch(site.id), Some(true));
        assert_eq!(trace.calls, std::collections::BTreeSet::from([site.id]));
        assert_eq!(trace.verify(unit, &owned)?, Evidence::ObservedPerTable);
        let f = body.facts();
        let lang_frontend::parser::Expression::Call { callee, .. } =
            *f.expression(site.id.expression())?.payload()
        else {
            panic!("missing callee")
        };
        // 错把函数名当成调用，实参、借用、交付三张表仍全为空。
        trace.calls.clear();
        trace.calls.insert(f.id(callee));
        assert!(trace.verify(unit, &owned).is_err());
        Ok(())
    })
}

#[test]
fn a_zero_argument_call_does_not_create_a_kernel_operand_or_hide_parameter_capabilities()
-> Result<(), String> {
    let text = "class R(val id: Int)
        fun ping() {}
        fun inspect(inout a: R, b: R, own c: R) {}
        fun transfer(inout a: R, b: R, own c: R) {
            ping()
            inspect(&a, b, c)
        }";
    replay(text, &[], 2)?;
    with_projection(text, |body, graph, mut input| {
        call_loans::slots::verify(body, graph, &input)?;
        assert_eq!(input.locals[0].root, Root::Exclusive);
        assert_eq!(input.locals[1].root, Root::Shared);
        assert_eq!(input.locals[2].root, Root::Owned);
        input.locals[0].root = Root::Owned;
        assert!(call_loans::slots::verify(body, graph, &input).is_err());
        Ok(())
    })
}

#[test]
fn a_loop_has_one_static_delivery_even_when_the_call_can_repeat() -> Result<(), String> {
    let source = iteration::handoff("a");
    call_graph::with_source(&source, |unit| {
        let body = unit.function("atJoin")?;
        let graph = body.project()?;
        let mut visits = call_loans::iteration::reference(&body, &graph)?;
        let [(site, value, root)] = visits.calls.moves().collect::<Vec<_>>()[..] else {
            return Err("expected exactly one static delivery".into());
        };
        assert_eq!(visits.paths.len(), 3);
        let f = body.facts();
        assert_eq!(root, f.named_symbol(value.expression())?);
        let (call, arg) = f.unary_call(site.expression())?;
        assert_eq!(f.id(arg), value);
        assert_eq!(
            call.target(),
            UnitCallTarget::Declaration(unit.function("consume")?.declaration().id())
        );
        let &(_, init, ty) = visits
            .sites
            .values()
            .find(|&&(symbol, ..)| symbol == root)
            .ok_or("missing source root")?;
        assert_eq!(f.typed.symbol_type(root), Some(ty));
        assert!(visits.scope.start < init.start && init.end < visits.scope.end);
        let owned = unit.observe()?;
        assert_eq!(
            visits.calls.verify(unit, &owned)?,
            Evidence::ObservedPerTable
        );
        let projection = project_function(&source, f.ast, f.names, f.typed, body.declaration())?;
        // 通用投影还跟踪可写布尔量。依靠声明和调用区间找到交付槽，不能沿用 B06 的槽号。
        let input = projection.single()?;
        assert_eq!(projection.check(), Ok(()));
        let resources = input.locals.iter().filter(|slot| {
            input.types[slot.ty] == lang_frontend_kernel::input::TypeClass::LexicalResource
        });
        assert_eq!(resources.count(), visits.sites.len());
        let site = host::bytes(f.expression(site.expression())?.span());
        let mut slot = None;
        let mut actual = None;
        for step in input.blocks.iter().flat_map(|b| &b.statements) {
            match &step.op {
                Op::Init(owner) if step.span == init => assert!(slot.replace(*owner).is_none()),
                Op::CallUnit {
                    callee, arguments, ..
                } if step.span == site => {
                    assert_eq!(
                        input.callees[*callee][0].mode,
                        lang_frontend_kernel::input::Mode::Own
                    );
                    let [source] = arguments.as_slice() else {
                        return Err("expected one projected argument".into());
                    };
                    assert_eq!(source.span, host::bytes(f.expression(arg)?.span()));
                    assert!(actual.replace(source.local).is_none());
                }
                _ => {}
            }
        }
        assert!(slot.is_some() && slot == actual);
        assert_eq!(
            lang_frontend_kernel::cleanup::trace::Replay::new(input).err(),
            Some(lang_frontend_kernel::Failure::Unsupported(
                "flow requires move-only locals"
            ))
        );
        visits.calls.events.clear();
        assert_eq!(
            visits.calls.verify(unit, &owned).unwrap_err(),
            "B05: different value delivery order"
        );
        Ok(())
    })
}

#[test]
fn moving_the_same_instance_twice_in_one_visit_is_rejected() -> Result<(), String> {
    let source = iteration::handoff("a").replace("consume(a)", "consume(a)\n        consume(a)");
    call_graph::with_source(&source, |unit| {
        let body = unit.function("atJoin")?;
        let calls = call_loans::iteration::reference(&body, &body.project()?)?.calls;
        assert!(matches!(calls.errors[..], [("L0131", _, _, Some(_))]));
        let owned = unit.observe()?;
        assert_eq!(calls.verify(unit, &owned)?, Evidence::Rejected);
        assert_eq!(
            compare::compare_observed(
                owned,
                body.facts().ast.source_id(),
                calls.errors.into_iter()
            )?,
            compare::Comparison::Match
        );
        Ok(())
    })
}

#[test]
fn a_backedge_alone_does_not_prove_three_reachable_returns() -> Result<(), String> {
    let source = iteration::handoff("a");
    for unsupported in [
        source.replace("own item", "borrow item"),
        source.replace("consume(a)", "consume(outer)"),
        source.replace("consume(a)", "consume(make())")
            + "\nfun make(): Resource = Resource(\"new\")\n",
        source.replace("current = next", "current = false"),
        source.replace("next = false", "next = true"),
        source.replace("next = second", "next = first"),
    ] {
        call_graph::with_source(&unsupported, |unit| {
            let body = unit.function("atJoin")?;
            let graph = body.project()?;
            body.verify(&graph)?;
            assert!(
                call_loans::iteration::reference(&body, &graph).is_err(),
                "{unsupported}"
            );
            Ok(())
        })?;
    }
    Ok(())
}

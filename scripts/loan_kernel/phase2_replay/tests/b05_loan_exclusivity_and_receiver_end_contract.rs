//! P1 / M2-B05 契约测试：借用互斥矩阵、两阶段接收者预留激活序及故障注入校验。
//!
//! 严格位于 ADR-0048 离线只读重放边界内：通过 `call_graph` + `call_loans::reference`
//! 独立生成借用事件序列，并与同轮 `lang-frontend` 诊断及 E2 借用动作表逐项核对。

#[allow(dead_code)]
mod call_graph;
#[allow(dead_code)]
mod call_loans;
#[allow(dead_code)]
#[path = "baseline/compare.rs"]
mod compare;
#[allow(dead_code)]
#[path = "call_graph/guarded.rs"]
mod guarded;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use call_loans::{Effect, Event, Evidence};
use lang_frontend::ownership_checking::kernel_projection::project_function;
use lang_frontend_kernel::input::{Edge, Root};

fn verify_loan_case(source: &str, expected_codes: &[&str], unpublished_ends: usize) -> Result<(), String> {
    call_graph::with_source(source, |unit| {
        let body = unit.function("transfer")?;
        let trace = call_loans::reference(&body, &body.project()?)?;
        assert!(
            trace
                .errors
                .iter()
                .map(|row| row.0)
                .eq(expected_codes.iter().copied()),
            "unexpected errors for:\n{source}\ngot: {:?}",
            trace.errors
        );
        let observed = unit.observe()?;
        match trace.verify(unit, &observed)? {
            Evidence::ObservedPerTable => {
                assert!(
                    expected_codes.is_empty() && unpublished_ends == 0,
                    "expected ObservedPerTable only when clean and all ends published"
                );
            }
            Evidence::DeliveriesOnly => {
                return Err("unexpected deferral on straight-line B05 case".into());
            }
            Evidence::Rejected => {
                assert!(
                    !expected_codes.is_empty() && unpublished_ends == 0,
                    "expected Rejected only when errors are non-empty"
                );
            }
            Evidence::UnpublishedEnds(ids) => {
                assert!(
                    expected_codes.is_empty() && unpublished_ends != 0,
                    "unexpected UnpublishedEnds count: {}",
                    ids.len()
                );
                assert_eq!(ids.len(), unpublished_ends);
            }
        }
        assert_eq!(
            compare::compare_observed(
                observed,
                body.facts().ast.source_id(),
                trace.errors.into_iter(),
            )?,
            compare::Comparison::Match,
            "diagnostic mismatch for:\n{source}"
        );
        Ok(())
    })
}

#[test]
fn b05_shared_inout_and_move_interaction_matrix_matches_frontend() -> Result<(), String> {
    let header = r#"
class Packet(val seq: Int)
fun dualShared(a: Packet, b: Packet): Unit {}
fun sharedThenInout(a: Packet, inout b: Packet): Unit {}
fun inoutThenShared(inout a: Packet, b: Packet): Unit {}
fun mutate(inout p: Packet): Unit {}
fun consume(own p: Packet): Unit {}
"#;
    for (body, codes, unpublished) in [
        ("var p = Packet(1); dualShared(p, p); consume(p)", &[][..], 0),
        ("var p = Packet(1); sharedThenInout(p, &p)", &["L0135"][..], 0),
        ("var p = Packet(1); inoutThenShared(&p, p)", &["L0135"][..], 0),
        ("val p = Packet(1); mutate(&p)", &["L0134"][..], 0),
        ("var p = Packet(1); mutate(&p); consume(p)", &[][..], 1),
    ] {
        let source = format!("{header}\nfun transfer() {{ {body} }}\n");
        verify_loan_case(&source, codes, unpublished)?;
    }
    Ok(())
}

#[test]
fn b05_two_phase_receiver_reservation_sequence_and_fault_injection() -> Result<(), String> {
    let base = r#"
class Channel(val id: Int) {
    fun read(): Int = 0
    inout fun write(own delta: Int): Unit {}
}
fun peek(c: Channel): Int = 0
fun bump(inout c: Channel): Int = 0
fun take(own c: Channel): Int = 0
"#;

    let ok_nested = format!("{base}\nfun transfer() {{ var ch = Channel(1); ch.write(ch.read()) }}\n");
    verify_loan_case(&ok_nested, &[], 0)?;

    // 验证两阶段预留 -> 内层共享借用 -> 内层结束 -> 临时实参交付 -> 激活 -> 外层结束 的精确序列，并注入乱序故障。
    call_graph::with_source(&ok_nested, |unit| {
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
            panic!("unexpected two-phase receiver event sequence: {:?}", trace.events);
        };
        assert_eq!(inner, inner_end);
        assert_eq!(receiver, activated);
        assert_eq!(receiver, outer_end);

        let observed = unit.observe()?;
        assert_eq!(trace.verify(unit, &observed)?, Evidence::ObservedPerTable);

        // 故障 1：激活早于临时实参交付。
        trace.events.swap(3, 4);
        assert!(trace.verify(unit, &observed).is_err());
        trace.events.swap(3, 4);

        // 故障 2：内层共享借用晚于接收者激活结束。
        trace.events.swap(2, 4);
        assert!(trace.verify(unit, &observed).is_err());
        trace.events.swap(2, 4);

        // 故障 3：漏掉内层共享借用结束事件。
        trace.events.remove(2);
        assert!(trace.verify(unit, &observed).is_err());
        Ok(())
    })?;

    // 已完成的普通共享调用不冲突；嵌套 inout 与 own 移出均与预留接收者冲突。
    for (expr, codes) in [
        ("ch.write(peek(ch))", &[][..]),
        ("ch.write(bump(&ch))", &["L0135"][..]),
        ("ch.write(take(ch))", &["L0135"][..]),
    ] {
        let source = format!("{base}\nfun transfer() {{ var ch = Channel(1); {expr} }}\n");
        verify_loan_case(&source, codes, 0)?;
    }
    Ok(())
}

#[test]
fn b05_copyable_copy_events_and_slot_capability_tamper_detection() -> Result<(), String> {
    let copy_src = "fun pair(own a: Int, own b: Int) {}\nfun transfer() { val x = 7; pair(x, x) }";
    verify_loan_case(copy_src, &[], 0)?;
    call_graph::with_source(copy_src, |unit| {
        let body = unit.function("transfer")?;
        let trace = call_loans::reference(&body, &body.project()?)?;
        assert!(matches!(
            trace.events[..],
            [Event::Apply(Effect::Copy, _), Event::Apply(Effect::Copy, _)]
        ));
        Ok(())
    })?;

    let inout_src = "fun touch(inout n: Int) {}\nfun transfer(): Int { var n = 7; touch(&n); return n }";
    verify_loan_case(inout_src, &[], 1)?;
    call_graph::with_source(inout_src, |unit| {
        let body = unit.function("transfer")?;
        let graph = body.project()?;
        body.verify(&graph)?;
        let f = body.facts();
        let projection = project_function(inout_src, f.ast, f.names, f.typed, body.declaration())?;
        let mut input = projection.single()?.clone();
        if let [entry, tail] = &input.blocks[..]
            && input.entry == 0
            && matches!((entry.edge, tail.edge), (Edge::Return, Edge::Return))
            && tail.statements.is_empty()
        {
            input.blocks.pop();
        }
        call_loans::slots::verify(&body, &graph, &input)?;
        // 篡改槽位根能力或作用域标记必须被 B05 槽位校验拒绝。
        let mut wrong_root = input.clone();
        wrong_root.locals[0].root = Root::Shared;
        assert!(call_loans::slots::verify(&body, &graph, &wrong_root).is_err());

        let mut wrong_scoped = input;
        wrong_scoped.locals[0].scoped = true;
        assert!(call_loans::slots::verify(&body, &graph, &wrong_scoped).is_err());
        Ok(())
    })
}

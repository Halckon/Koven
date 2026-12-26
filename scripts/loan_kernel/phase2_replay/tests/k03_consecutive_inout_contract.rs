//! K03：逐次核销同型根的调用。共享结束可观察，显式 inout 结束仅由源码边界证明。
#[allow(dead_code)]
mod call_graph;
#[allow(dead_code)]
mod call_loans;
#[allow(dead_code)]
#[path = "call_graph/guarded.rs"]
mod guarded;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use call_graph::Kind;
use call_loans::{Effect, Event, Evidence};
use lang_frontend::ownership_checking::{
    LoanKind, UnitDropPoint, UnitIterationCleanupAction as Cleanup, UnitLoanAction as Action,
    kernel_projection::project_function,
};

#[test]
fn borrow_same_root_twice_then_consume() -> Result<(), String> {
    consecutive_calls("left", "right")
}

#[test]
fn exchange_equal_typed_roots_then_consume_second_exclusive_root() -> Result<(), String> {
    consecutive_calls("right", "left")
}

fn consecutive_calls(write: &str, read: &str) -> Result<(), String> {
    let source = format!(
        "class Packet(val seq: Int)
         fun inspect(inout target: Packet, borrow other: Packet) {{}}
         fun consume(own packet: Packet) {{}}
         fun transfer() {{
             var left = Packet(1)
             var right = Packet(2)
             inspect(&left, right)
             inspect(&{write}, {read})
             consume({write})
         }}"
    );
    call_graph::with_source(&source, |unit| {
        let body = unit.function("transfer")?;
        let graph = body.project()?;
        let mut trace = call_loans::reference(&body, &graph)?;
        assert!(trace.errors.is_empty());
        let f = body.facts();
        let projection = project_function(&source, f.ast, f.names, f.typed, body.declaration())?;
        call_loans::slots::verify(&body, &graph, projection.single()?)?;
        assert_eq!(projection.check(), Ok(()));

        let calls: Vec<_> = graph.blocks[graph.entry]
            .steps
            .iter()
            .filter_map(|s| {
                let Kind::Call(call) = &s.kind else {
                    return None;
                };
                Some((s.id, call.arguments.as_slice()))
            })
            .collect();
        let [
            (first, [first_write, first_read]),
            (second, [second_write, second_read]),
            (take, [value]),
        ] = calls[..]
        else {
            return Err("expected two paired loans followed by one move".into());
        };
        assert_ne!(first, second);
        assert_ne!(first_write.id, second_write.id);
        let root = f.named_symbol(second_write.id.expression())?;
        assert_eq!(root, f.named_symbol(value.id.expression())?);
        assert_eq!(
            root == f.named_symbol(first_write.id.expression())?,
            write == "left"
        );
        assert!(trace.moves().eq([(take, value.id, root)]));
        assert_eq!(
            trace.events,
            [
                Event::Apply(Effect::Inout, first_write.id),
                Event::Apply(Effect::Shared, first_read.id),
                Event::End(first_read.id),
                Event::End(first_write.id),
                Event::Apply(Effect::Inout, second_write.id),
                Event::Apply(Effect::Shared, second_read.id),
                Event::End(second_read.id),
                Event::End(second_write.id),
                Event::Apply(Effect::Move, value.id),
            ]
        );
        let owned = unit.observe()?;
        assert_eq!(
            trace.verify(unit, &owned)?,
            Evidence::UnpublishedEnds(vec![first_write.id, second_write.id])
        );

        let [catalog] = owned.loan_action_observations() else {
            return Err("expected one source catalog".into());
        };
        let mut actions = catalog.actions().to_vec();
        // 即使同一根、同一形参，两次公开的独占开始也必须分别归属原调用和原实参。
        let begins: Vec<_> = actions
            .iter()
            .enumerate()
            .filter_map(|(index, action)| match action {
                Action::Begin(loan) if loan.kind() == LoanKind::Exclusive => {
                    Some((index, loan.call(), loan.argument()))
                }
                _ => None,
            })
            .collect();
        let [(i, site1, arg1), (j, site2, arg2)] = begins[..] else {
            return Err("expected two exclusive loan starts".into());
        };
        assert_eq!(
            [(site1, arg1), (site2, arg2)],
            [(first, first_write.id), (second, second_write.id)]
        );
        actions.swap(i, j);
        assert!(trace.verify_actions(&actions).is_err());
        actions.swap(i, j);

        // 保留公开的共享实参 token，仅把第一次结束错挂到第二次调用。
        let point = actions
            .iter_mut()
            .find_map(|action| match action {
                Action::Cleanup {
                    point,
                    action: Cleanup::EndCallLoan(loan),
                } if loan.argument() == first_read.id => Some(point),
                _ => None,
            })
            .ok_or("missing first shared end")?;
        assert_eq!(*point, UnitDropPoint::CallReturn(first));
        *point = UnitDropPoint::CallReturn(second);
        assert_eq!(
            trace.verify_actions(&actions).unwrap_err(),
            "B05: different E2 end point"
        );

        // 未发布的结束只能在参考轨迹上注错。跨调用交换、提前消费和任一缺失都须被拒绝。
        for (left, right) in [(3, 7), (7, 8)] {
            trace.events.swap(left, right);
            assert_eq!(
                trace.verify(unit, &owned).unwrap_err(),
                "B05: different source evaluation or loan order"
            );
            trace.events.swap(left, right);
        }
        for index in [3, 7] {
            let end = trace.events.remove(index);
            assert_eq!(
                trace.verify(unit, &owned).unwrap_err(),
                "B05: different source evaluation or loan order"
            );
            trace.events.insert(index, end);
        }
        Ok(())
    })
}

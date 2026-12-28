//! K03：逐次核销同型根的调用。共享结束可观察，显式 inout 结束仅由源码边界证明。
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
#[path = "k03_cases/input.rs"]
mod input;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;
#[path = "host/rejected.rs"]
mod rejected;

use call_graph::Kind;
use call_loans::{Effect, Event, Evidence};
use input::SecondCall::{self, Positional, ReversedNamed};
use lang_frontend::ownership_checking::{
    LoanKind, UnitDropPoint, UnitIterationCleanupAction as Cleanup, UnitLoanAction as Action,
    kernel_projection::project_function,
};
use lang_frontend_kernel::{
    Failure,
    input::{Mode, Op},
};

#[test]
fn second_call_conflict_follows_argument_order_and_selected_root() -> Result<(), String> {
    for style in [Positional, ReversedNamed] {
        for (root, name) in ["left", "right"].into_iter().enumerate() {
            let source = input::source_with_roots(name, name, style);
            check_conflict(&source, style, root)?;
        }
    }
    Ok(())
}

fn check_conflict(source: &str, style: SecondCall, root: usize) -> Result<(), String> {
    call_graph::with_source(source, |unit| {
        let body = unit.function("transfer")?;
        let graph = body.project()?;
        let trace = call_loans::reference(&body, &graph)?;
        let f = body.facts();
        let projection = project_function(source, f.ast, f.names, f.typed, body.declaration())?;
        let input = projection.single()?;
        call_loans::slots::verify(&body, &graph, input)?;
        let calls: Vec<_> = input.blocks[input.entry]
            .statements
            .iter()
            .filter_map(|s| {
                let Op::CallUnit {
                    callee, arguments, ..
                } = &s.op
                else {
                    return None;
                };
                Some((arguments.as_slice(), &input.callees[*callee]))
            })
            .collect();
        let [(first @ [_, _], _), ([earlier, later], modes), ([take], _)] = calls[..] else {
            return Err("expected two inspections followed by one consume".into());
        };
        assert_eq!([first[0].local, first[1].local], [0, 1]);
        assert_eq!([earlier.local, later.local, take.local], [root; 3]);
        let (roles, selected) = match style {
            Positional => ([Mode::Inout, Mode::Shared], 1),
            ReversedNamed => ([Mode::Shared, Mode::Inout], 0),
        };
        assert_eq!([modes[0].mode, modes[1].mode], roles);
        let parameters = unit.function("inspect")?.signature().parameters();
        let formal = host::bytes(parameters[selected].span());
        let expected = ("L0135", later.span, earlier.span, Some(formal));
        assert_eq!(trace.errors, [expected]);
        assert_eq!(
            projection.check(),
            Err(Failure::Reject {
                code: "LOAN_CONFLICT",
                local: root,
                span: later.span,
                conflict: Some(earlier.span),
            })
        );
        let owned = unit.observe()?;
        assert_eq!(trace.verify(unit, &owned)?, Evidence::Rejected);
        rejected::assert_unpublished(&owned);
        let id = f.ast.source_id();
        assert_eq!(
            compare::compare_observed(owned.clone(), id, trace.errors.into_iter())?,
            compare::Comparison::Match
        );

        // 分别把主位置或起点错挂到第一次调用的同根实参，或换成另一个同型形参。
        let prior = first[root].span;
        let other = host::bytes(parameters[1 - selected].span());
        for wrong in [
            ("L0135", prior, earlier.span, Some(formal)),
            ("L0135", later.span, prior, Some(formal)),
            ("L0135", later.span, earlier.span, Some(other)),
        ] {
            assert!(matches!(
                compare::compare_observed(owned.clone(), id, [wrong].into_iter())?,
                compare::Comparison::Different(_)
            ));
        }
        Ok(())
    })
}

#[test]
fn borrow_same_root_twice_then_consume() -> Result<(), String> {
    consecutive_calls(false, Positional)
}

#[test]
fn exchange_equal_typed_roots_then_consume_second_exclusive_root() -> Result<(), String> {
    consecutive_calls(true, Positional)
}

#[test]
fn reversed_named_arguments_follow_source_order_for_both_root_bindings() -> Result<(), String> {
    for exchange in [false, true] {
        consecutive_calls(exchange, ReversedNamed)?;
    }
    Ok(())
}

fn consecutive_calls(exchange: bool, style: SecondCall) -> Result<(), String> {
    let source = input::source(exchange, style);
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
            (second, [earlier, later]),
            (take, [value]),
        ] = calls[..]
        else {
            return Err("expected two paired loans followed by one move".into());
        };
        // 第二次的求值次序由源码决定。具名实参改写形参映射，不按形参顺序重新排列。
        let (second_write, second_read, effects, exclusive_end) = match style {
            Positional => (earlier, later, [Effect::Inout, Effect::Shared], 7),
            ReversedNamed => (later, earlier, [Effect::Shared, Effect::Inout], 6),
        };
        for (write, read) in [(first_write, first_read), (second_write, second_read)] {
            assert_eq!(
                (
                    write.selected.parameter_index(),
                    read.selected.parameter_index()
                ),
                (0, 1)
            );
        }
        assert_eq!(
            (
                earlier.selected.argument_index(),
                later.selected.argument_index()
            ),
            (0, 1)
        );
        assert!(earlier.span.end() <= later.span.start());
        assert_ne!(first, second);
        assert_ne!(first_write.id, second_write.id);
        let root = f.named_symbol(second_write.id.expression())?;
        assert_eq!(root, f.named_symbol(value.id.expression())?);
        let left = f.named_symbol(first_write.id.expression())?;
        let right = f.named_symbol(first_read.id.expression())?;
        assert_ne!(left, right);
        assert_eq!(
            (root, f.named_symbol(second_read.id.expression())?),
            if exchange {
                (right, left)
            } else {
                (left, right)
            }
        );
        assert!(trace.moves().eq([(take, value.id, root)]));
        assert_eq!(
            trace.events,
            [
                Event::Apply(Effect::Inout, first_write.id),
                Event::Apply(Effect::Shared, first_read.id),
                Event::End(first_read.id),
                Event::End(first_write.id),
                Event::Apply(effects[0], earlier.id),
                Event::Apply(effects[1], later.id),
                Event::End(later.id),
                Event::End(earlier.id),
                Event::Apply(Effect::Move, value.id),
            ]
        );
        if matches!(style, ReversedNamed) {
            // 沿用上次调用的第一个形参。源码实参下标和 Packet 类型仍一致。
            let mut wrong = graph.clone();
            let site = wrong.blocks[wrong.entry]
                .steps
                .iter_mut()
                .find(|s| s.id == second)
                .unwrap();
            let Kind::Call(call) = &mut site.kind else {
                return Err("missing second call".into());
            };
            call.arguments[0].selected = first_write.selected;
            assert!(body.verify(&wrong).is_err());
        }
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

        // 每个公开的共享结束都只能归还原调用的实参。
        for (read, call, other) in [(first_read, first, second), (second_read, second, first)] {
            let (i, point) = actions
                .iter_mut()
                .enumerate()
                .find_map(|(i, action)| match action {
                    Action::Cleanup {
                        point,
                        action: Cleanup::EndCallLoan(loan),
                    } if loan.argument() == read.id => Some((i, point)),
                    _ => None,
                })
                .ok_or("missing shared end")?;
            assert_eq!(*point, UnitDropPoint::CallReturn(call));
            *point = UnitDropPoint::CallReturn(other);
            assert_eq!(
                trace.verify_actions(&actions).unwrap_err(),
                "B05: different E2 end point"
            );
            actions[i] = catalog.actions()[i].clone();
        }

        // 未发布的结束只能在参考轨迹上注错。跨调用交换、提前消费和任一缺失都须被拒绝。
        for (left, right) in [(3, exclusive_end), (exclusive_end, 8)] {
            trace.events.swap(left, right);
            assert_eq!(
                trace.verify(unit, &owned).unwrap_err(),
                "B05: different source evaluation or loan order"
            );
            trace.events.swap(left, right);
        }
        for index in [3, exclusive_end] {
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

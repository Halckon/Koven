//! SPEC-1457：B04 不构造 when 图。直接使用通用投影，并从同源样例独立列出每条路径的预期。
#[path = "static_drops.rs"]
mod static_drops;

use super::*;
use lang_frontend::{
    ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitValueDeliveryKind, kernel_projection::project_function,
    },
    source::Span,
    type_checking::UnitCallTarget,
};
use lang_frontend_kernel::input::{Edge, Input, Op};
use std::collections::BTreeMap;

const CONSUME: &str = "consume(current)";

// 入口的真、假后继须分别对应 true 和 else。不能只看两条返回路径的集合。
fn arms(source: &str, input: &Input) -> Result<(usize, usize), String> {
    let entry = &input.blocks[input.entry];
    let Edge::Branch(yes, no) = entry.edge else {
        return Err("expected a two-way selector".into());
    };
    for (arm, index, assignment) in [(yes, 0, OVERWRITE), (no, 1, REINIT)] {
        let steps = &input.blocks[arm].statements;
        let Some(step) = steps.get(index) else {
            return Err("missing assignment".into());
        };
        if steps.len() != index + 1
            || !matches!(step.op, Op::ReplaceFresh(0))
            || Some(step.span.start) != source.find(assignment)
            || &source[step.span.start..step.span.end] != "current"
        {
            return Err("replacement belongs to another arm".into());
        }
    }
    Ok((yes, no))
}

fn check_paths(
    source: &str,
    input: &Input,
    early: Option<&str>,
    deliver: bool,
) -> Result<(), String> {
    assert!(source.contains("when (flag) {\n        true -> {"));
    let entry = &input.blocks[input.entry];
    let [old, sibling] = entry.statements.as_slice() else {
        return Err("expected two roots".into());
    };
    assert!(matches!(old.op, Op::Init(0)) && matches!(sibling.op, Op::Init(1)));
    assert_eq!(
        &source[old.span.start..old.span.end],
        r#"var current = Resource("old")"#
    );
    assert_eq!(
        &source[sibling.span.start..sibling.span.end],
        r#"val sibling = Resource("sibling")"#
    );
    let (yes, no) = arms(source, input)?;
    let overwritten = site(yes, 0);
    let reinitialized = site(no, 1);
    let matches_call = |call: &lang_frontend_kernel::input::Statement, at: usize| {
        let Op::CallUnit {
            arguments,
            reserved_receiver: false,
            ..
        } = &call.op
        else {
            return false;
        };
        let [arg] = arguments.as_slice() else {
            return false;
        };
        call.span.start == at
            && call.span.end == at + CONSUME.len()
            && arg.local == 0
            && !arg.receiver
            && arg.field.is_none()
            && arg.element.is_none()
            && arg.name.is_none()
            && arg.span.start == at + "consume(".len()
            && arg.span.end == call.span.end - 1
    };
    let consume = &input.blocks[no].statements[0];
    let first_call = source.find(CONSUME).unwrap();
    assert!(matches_call(consume, first_call));
    let mut wrong = consume.clone();
    let Op::CallUnit { arguments, .. } = &mut wrong.op else {
        return Err("missing consume argument".into());
    };
    arguments[0].span.start = first_call;
    arguments[0].span.end = first_call + "consume".len();
    assert!(
        !matches_call(&wrong, first_call),
        "callee is not the moved argument"
    );
    let replay = Replay::new(input).unwrap();
    let mut traces = BTreeMap::new();
    let mut join = None;
    for (assignment, first, new, other) in [
        (OVERWRITE, Overwrite, overwritten, reinitialized),
        (REINIT, Own { argument: 0 }, reinitialized, overwritten),
    ] {
        let mut path = vec![input.entry, new.block];
        let arm = &input.blocks[new.block];
        if early == Some(assignment) {
            assert!(matches!(arm.edge, Edge::Return));
        } else {
            let Edge::Goto(end) = arm.edge else {
                return Err("missing join".into());
            };
            assert_eq!(*join.get_or_insert(end), end);
            assert!(matches!(input.blocks[end].edge, Edge::Return));
            assert_eq!(input.blocks[end].statements.len(), usize::from(deliver));
            if deliver {
                let call = &input.blocks[end].statements[0];
                assert!(matches_call(call, source.rfind(CONSUME).unwrap()));
            }
            path.push(end);
        }
        let step = path.len() - 1;
        let end = if step == 1 {
            new.init_index + 1
        } else {
            usize::from(deliver)
        };
        let old = event(1, 0, 0, site(input.entry, 0), first);
        let sibling = event(step, end, 1, site(input.entry, 1), Return);
        let events = if deliver {
            vec![old, event(step, 0, 0, new, Own { argument: 0 }), sibling]
        } else {
            vec![old, sibling, event(step, end, 0, new, Return)]
        };
        replay.verify(&path, &events).unwrap();
        // 保留动作和槽号，只换成未选臂上生成的同型实例。
        let mut wrong = events.clone();
        wrong[if deliver { 1 } else { 2 }].instance.site = other;
        reject(&replay, &path, &wrong);
        let mut reversed = events.clone();
        reversed.swap(1, 2);
        reject(&replay, &path, &reversed);
        traces.insert(path, events);
    }
    let flags = cleanup::flow_flags(input).unwrap();
    flow_paths::verify_bounded_returns(input, &flags, &traces).unwrap();
    // 交换选择器方向仍有同一组可返回路径，必须能从源码识别。
    let mut swapped = input.clone();
    swapped.blocks[input.entry].edge = Edge::Branch(no, yes);
    flow_paths::verify_bounded_returns(&swapped, &flags, &traces).unwrap();
    assert!(arms(source, &swapped).is_err());
    Ok(())
}

#[test]
fn projected_when_paths_keep_the_selected_instance() -> Result<(), String> {
    for (early, deliver) in [
        (None, false),
        (Some(OVERWRITE), false),
        (Some(REINIT), false),
        (None, true),
    ] {
        let base = if deliver {
            input::deliver_at_join()
        } else {
            input::branch(early)
        };
        let source = input::as_when(&base);
        with_source(&source, |unit| {
            let body = unit.function("replace")?;
            let f = body.facts();
            let projected = project_function(&source, f.ast, f.names, f.typed, body.declaration())?;
            let owned = unit
                .observe()?
                .validate()
                .map_err(|_| "incomplete when ownership")?;
            // 汇合后交付的是哪个实例，由路径重放核对。
            let target = unit.function("consume")?;
            let moves = owned.ownership().value_deliveries();
            assert_eq!(moves.len(), if deliver { 2 } else { 1 });
            let calls: Vec<_> = source.match_indices(CONSUME).collect();
            assert_eq!(moves.len(), calls.len());
            for (delivery, (start, _)) in moves.iter().zip(calls) {
                let call = f.expression(delivery.call().expression())?.span();
                assert_eq!((call.start(), call.end()), (start, start + CONSUME.len()));
                assert_eq!(
                    f.typed.call(delivery.call()).unwrap().target(),
                    UnitCallTarget::Declaration(target.declaration().id())
                );
                assert_eq!(delivery.kind(), UnitValueDeliveryKind::Move);
                assert_eq!(
                    delivery.parameter_span(),
                    Some(target.signature().parameters()[0].span())
                );
                let span = f.expression(delivery.argument().expression())?.span();
                assert_eq!(delivery.span(), span);
                assert_eq!(
                    (span.start(), span.end()),
                    (start + "consume(".len(), call.end() - 1)
                );
                let root = f.named_symbol(delivery.argument().expression())?;
                assert!(
                    delivery
                        .place()
                        .is_some_and(|p| p.is_root() && p.root() == root)
                );
            }
            let actual: Vec<_> = owned
                .ownership()
                .drops()
                .iter()
                .map(|d| {
                    assert!(!d.is_conditional_temporary());
                    (d.point(), d.target(), d.value_origin())
                })
                .collect();
            check_paths(&source, projected.single()?, early, deliver)?;
            let expected = static_drops::expected(unit, &source, early, deliver)?;
            let check = |drops: &[static_drops::Row]| {
                if drops != expected {
                    return Err(format!(
                        "different static drops: {drops:?}, expected {expected:?}"
                    ));
                }
                Ok(())
            };
            check(&actual)?;
            // 两条 main 打印动作之前是 replace 的最后一次清理。交付后仅余 sibling。
            let last = actual.len() - 3;
            let sibling = if deliver { last } else { last - 1 };
            let mut wrong = actual.clone();
            wrong.swap(last - 1, last);
            assert!(check(&wrong).is_err(), "swapped cleanup order");
            // 在覆盖旧值处分别替换根、清理时机和来源，不改变路径或清理次数。
            let (point, current, old) = actual[2];
            for row in [
                (point, actual[sibling].1, old),
                (actual[last].0, current, old),
                (point, current, actual[last].2),
            ] {
                wrong.clone_from(&actual);
                wrong[2] = row;
                assert!(check(&wrong).is_err(), "wrong replacement: {row:?}");
            }
            if early.is_some() {
                // 两个出口清理同一槽，只交换两臂的构造来源。
                wrong.clone_from(&actual);
                wrong[last].2 = actual[4].2;
                assert!(check(&wrong).is_err(), "origin on the returning arm");
            }
            Ok(())
        })?;
    }
    Ok(())
}

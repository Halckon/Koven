//! A05：同一声明内的后续错误也必须对应同一次移动、借用和实际选中的形参。
#[allow(dead_code)]
mod call_graph;
#[allow(dead_code)]
#[path = "baseline/compare.rs"]
mod compare;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use call_graph::{Body, Graph, Kind};
use compare::Comparison;
use lang_frontend::{
    ownership_checking::kernel_projection::project_function,
    type_checking::{ParameterMode, UnitCallTarget},
};
use lang_frontend_kernel::{
    input::{Edge, ElementIndex, Input, Mode, Op, Span},
    ownership::linear_diagnostics,
};
use std::collections::BTreeMap;

const AFTER: &str = include_str!("../../differential_cases/move-after-shared-call.ko");
const DURING: &str = include_str!("../../differential_cases/move-during-shared-call.ko");
type Expected = (&'static str, Span, Span, Option<Span>);

/// 先逐条核对整根调用，即使两侧都接受，也不能漏掉一次交付。
/// 具名实参按源码求值，形参标签由选中声明中的参数下标决定。
fn parameters(
    body: &Body<'_>,
    graph: &Graph<'_>,
    input: &Input,
) -> Result<BTreeMap<(usize, Span), Span>, String> {
    let facts = body.facts();
    let mut pending = graph.blocks[graph.entry]
        .steps
        .iter()
        .filter_map(|step| match &step.kind {
            Kind::Call(call) => Some((host::bytes(step.span), call)),
            _ => None,
        });
    let mut labels = BTreeMap::new();
    for (index, step) in input.blocks[input.entry].statements.iter().enumerate() {
        let Op::CallUnit {
            callee,
            arguments,
            reserved_receiver,
        } = &step.op
        else {
            continue;
        };
        let (site, call) = pending.next().ok_or("unexpected projected call")?;
        let modes = input.callees.get(*callee).ok_or("missing callee")?;
        if site != step.span
            || *reserved_receiver
            || call.receiver.is_some()
            || arguments.len() != call.arguments.len()
            || modes.len() != arguments.len()
        {
            return Err("different projected call".into());
        }
        let UnitCallTarget::Declaration(target) = call.target else {
            return Err("expected a directly selected function".into());
        };
        let signature = facts
            .typed
            .signatures()
            .declaration(target)
            .and_then(|d| d.callable())
            .ok_or("missing selected signature")?;
        for ((actual, mode), arg) in arguments.iter().zip(modes).zip(&call.arguments) {
            // 只接收整根交付。即使投影抹掉了元素和根名，B04 仍保留源码的下标身份。
            if arg.element.is_some() {
                return Err("expected a whole-root argument".into());
            }
            let operand = host::bytes(facts.expression(arg.id.expression())?.span());
            let formal = signature
                .parameters()
                .get(arg.selected.parameter_index())
                .ok_or("missing selected parameter")?;
            if actual.span != operand
                || actual.field.is_some()
                || actual.element.is_some()
                || actual.receiver
                || actual.name.is_some()
                || formal.mode() != arg.selected.mode()
                || !matches!(
                    (formal.mode(), mode.mode),
                    (ParameterMode::Borrow, Mode::Shared) | (ParameterMode::Value, Mode::Own)
                )
            {
                return Err("different projected argument".into());
            }
            if labels
                .insert((index, operand), host::bytes(formal.span()))
                .is_some()
            {
                return Err("ambiguous projected argument".into());
            }
        }
    }
    if pending.next().is_some() {
        return Err("missing projected call".into());
    }
    Ok(labels)
}

fn replay(
    source: &str,
    change_input: impl FnOnce(&mut Input),
    edit: impl FnOnce(&mut Vec<Expected>),
) -> Result<Comparison, String> {
    call_graph::with_source(source, |unit| {
        let body = unit.function("transfer")?;
        let graph = body.project()?;
        body.verify(&graph)?;
        if graph.blocks.len() != 1 || !matches!(graph.blocks[graph.entry].edge, Edge::Return) {
            return Err("expected a straight-line body".into());
        }
        let facts = body.facts();
        let projection = project_function(
            source,
            facts.ast,
            facts.names,
            facts.typed,
            body.declaration(),
        )?;
        // 通用投影在显式 return 后留一个空的不可达续块。只消去这个空块，
        // 不把其他分支、非空尾部或缺失的返回当作直线程序。
        let mut input = projection.single()?.clone();
        if let [entry, tail] = &input.blocks[..]
            && input.entry == 0
            && matches!((entry.edge, tail.edge), (Edge::Return, Edge::Return))
            && tail.statements.is_empty()
        {
            input.blocks.pop();
        }
        change_input(&mut input);
        let labels = parameters(&body, &graph, &input)?;
        let mut expected = Vec::new();
        for error in linear_diagnostics(&input).map_err(|e| format!("{e:?}"))? {
            let step = &input.blocks[input.entry].statements[error.statement];
            let formal = match step.op {
                Op::CallUnit { .. } => Some(
                    *labels
                        .get(&(error.statement, error.span))
                        .ok_or("missing selected parameter for rejected operand")?,
                ),
                Op::Move(_) => None,
                _ => return Err("not a direct call or return move".into()),
            };
            let (code, origin) = match error.code {
                "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE" => ("L0131", error.prior_move),
                "LOAN_CONFLICT" => ("L0135", error.conflict),
                _ => return Err(format!("unsupported diagnostic {}", error.code)),
            };
            expected.push((code, error.span, origin.ok_or("missing origin")?, formal));
        }
        edit(&mut expected);
        // 先完成参考判定，再从同一轮 Phase 2 读取前端诊断。不得重新解析。
        let owned = unit.observe()?;
        compare::compare_observed(owned, facts.ast.source_id(), expected.into_iter())
    })
}

fn repeated() -> String {
    AFTER.replace(
        "    return original",
        r#"    inspect(second = unrelated, first = original)
    inspect(first = original, second = original)
    inspect(second = original, first = original)
    return unrelated"#,
    )
}

#[test]
fn reads_after_a_rejected_call_keep_the_last_successful_handoff() -> Result<(), String> {
    let overloaded = format!(
        "fun inspect(borrow first: Int, own second: Resource): Unit {{}}\n{}",
        repeated()
    );
    for (source, codes) in [
        (AFTER, &[][..]),
        (DURING, &["L0135"][..]),
        (
            repeated().as_str(),
            &["L0131", "L0135", "L0131", "L0131"][..],
        ),
        (
            overloaded.as_str(),
            &["L0131", "L0135", "L0131", "L0131"][..],
        ),
    ] {
        let result = replay(
            source,
            |_| {},
            |rows| {
                assert!(rows.iter().map(|r| r.0).eq(codes.iter().copied()));
            },
        )?;
        assert_eq!(result, Comparison::Match, "{source}");
    }
    Ok(())
}

#[test]
fn a_conditional_handoff_cannot_be_counted_as_a_linear_match() {
    let call = "inspect(original, unrelated)";
    for source in [
        AFTER.replace(call, &format!("if (true) {{ {call} }}")),
        AFTER
            .replace("transfer()", "transfer(flag: Boolean)")
            .replace("Unit {}", "Boolean = true")
            .replace(call, &format!("val matched = flag || {call}")),
    ] {
        assert_eq!(
            replay(&source, |_| {}, |_| {}),
            Err("expected a straight-line body".into())
        );
    }
}

#[test]
fn erasing_an_element_projection_cannot_turn_a_subscript_into_a_whole_root() {
    let text = "class Box1(val v: String)\n\
                fun pick(aux: Box1, source: Box1): borrow String from source = source.v\n\
                fun transfer(a: Box1, xs: List<Box1>): borrow String from a = pick(xs[0], a)";
    let erased = replay(
        text,
        |input| {
            let argument = input.blocks[input.entry]
                .statements
                .iter_mut()
                .find_map(|s| match &mut s.op {
                    Op::CallUnit { arguments, .. } => Some(&mut arguments[0]),
                    _ => None,
                })
                .expect("缺少 pick 调用");
            assert_eq!(argument.element.take(), Some(ElementIndex::Known(0)));
            assert!(argument.name.take().is_some());
        },
        |_| {},
    );
    assert_eq!(erased, Err("expected a whole-root argument".into()));
    assert_eq!(replay(text, |_| {}, |_| {}), erased);
}

#[test]
fn matching_diagnostics_cannot_hide_a_missing_or_misclassified_handoff() {
    let missing = replay(
        AFTER,
        |input| {
            input.blocks[0]
                .statements
                .retain(|s| !matches!(s.op, Op::CallUnit { .. }));
        },
        |_| {},
    );

    // 借用已移出的值与再次移出会报相同的 L0131。只比错误码和标签不能识别这个差异。
    let mode = replay(
        &repeated(),
        |input| {
            let callee = input.blocks[0]
                .statements
                .iter()
                .filter_map(|s| match s.op {
                    Op::CallUnit { callee, .. } => Some(callee),
                    _ => None,
                })
                .nth(1)
                .unwrap();
            assert_eq!(input.callees[callee][0].mode, Mode::Own);
            input.callees[callee][0].mode = Mode::Shared;
        },
        |_| {},
    );
    // 整根借用与所借根上的元素，即使诊断相同也不能互换。
    let element = replay(
        AFTER,
        |input| {
            let Op::CallUnit { arguments, .. } = &mut input.blocks[0].statements[2].op else {
                panic!("expected a call")
            };
            arguments[0].element = Some(ElementIndex::Unknown);
        },
        |_| {},
    );
    assert_eq!(element, Err("different projected argument".into()));
    assert_eq!(mode, Err("different projected argument".into()));
    assert_eq!(missing, Err("missing projected call".into()));
}

#[test]
fn keeping_the_first_error_does_not_excuse_a_wrong_later_diagnostic() -> Result<(), String> {
    let text = repeated();
    for mutate in [
        |rows: &mut Vec<Expected>| {
            rows.pop();
        },
        |rows: &mut Vec<Expected>| rows.swap(2, 3),
        |rows: &mut Vec<Expected>| rows[2].2 = rows[0].2,
        |rows: &mut Vec<Expected>| rows[2].3 = rows[0].3,
        |rows: &mut Vec<Expected>| rows[1].1.end -= 1,
        |rows: &mut Vec<Expected>| rows[1].0 = "L0131",
    ] {
        assert!(matches!(
            replay(&text, |_| {}, mutate)?,
            Comparison::Different(_)
        ));
    }
    Ok(())
}

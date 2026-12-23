//! P1 / M2-A05 契约测试：多诊断次序、命名与重载形参标签及故障注入校验。
//!
//! 严格位于 ADR-0048 离线只读重放边界内：通过 `call_graph` + `project_function` +
//! `linear_diagnostics` 与同轮 `lang-frontend` 诊断逐条核对主区间、诊断码、来源区间和选中形参标签。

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
    input::{Edge, Input, Mode, Op, Span},
    ownership::linear_diagnostics,
};
use std::collections::BTreeMap;

type Expected = (&'static str, Span, Span, Option<Span>);

const MULTI_ERROR_PROGRAM: &str = r#"
class Token(val id: Int)

fun audit(borrow tag: Int, own payload: Token): Unit {}
fun audit(borrow viewer: Token, own sink: Token): Unit {}
fun consume(own item: Token): Unit {}

fun transfer(): Token {
    val first = Token(1)
    val second = Token(2)
    audit(viewer = first, sink = first)
    consume(first)
    audit(sink = second, viewer = first)
    audit(viewer = second, sink = second)
    return first
}
"#;

fn bind_formal_labels(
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

fn replay_linear(
    source: &str,
    mutate_input: impl FnOnce(&mut Input),
    mutate_expected: impl FnOnce(&mut Vec<Expected>),
) -> Result<(Vec<Expected>, Comparison), String> {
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
        let mut input = projection.single()?.clone();
        if let [entry, tail] = &input.blocks[..]
            && input.entry == 0
            && matches!((entry.edge, tail.edge), (Edge::Return, Edge::Return))
            && tail.statements.is_empty()
        {
            input.blocks.pop();
        }
        mutate_input(&mut input);
        let labels = bind_formal_labels(&body, &graph, &input)?;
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
        mutate_expected(&mut expected);
        let observed = unit.observe()?;
        let cmp = compare::compare_observed(
            observed,
            facts.ast.source_id(),
            expected.iter().copied(),
        )?;
        Ok((expected, cmp))
    })
}

#[test]
fn a05_multi_call_chain_matches_codes_origins_and_overloaded_named_labels() -> Result<(), String> {
    let (rows, cmp) = replay_linear(MULTI_ERROR_PROGRAM, |_| {}, |_| {})?;
    assert_eq!(cmp, Comparison::Match);
    let codes: Vec<&str> = rows.iter().map(|r| r.0).collect();
    // 1) audit(viewer=first, sink=first) -> L0135 (with formal label)
    // 2) consume(first) succeeds -> first is moved
    // 3) audit(sink=second, viewer=first) -> second moved, viewer=first -> L0131 (with formal label)
    // 4) audit(viewer=second, sink=second) -> both L0131 after second moved (with formal labels)
    // 5) return first -> L0131 (formal = None)
    assert_eq!(codes, vec!["L0135", "L0131", "L0131", "L0131", "L0131"]);
    // 前 4 条来自调用实参，必须附带选中形参区间；最后一条来自 return，无形参标签。
    assert!(rows[..4].iter().all(|r| r.3.is_some()));
    assert!(rows[4].3.is_none());
    // 针对 first 的 L0131 与针对 second 的 L0131 必须各自指向不同的前序移动来源。
    assert_ne!(rows[1].2, rows[2].2);
    assert_eq!(rows[1].2, rows[4].2);
    assert_eq!(rows[2].2, rows[3].2);
    Ok(())
}

#[test]
fn a05_fault_injection_catches_swapped_order_wrong_origin_and_wrong_label() -> Result<(), String> {
    let mutations: [fn(&mut Vec<Expected>); 5] = [
        |rows| {
            rows.pop();
        },
        |rows| rows.swap(1, 2),
        |rows| rows[2].2 = rows[1].2,
        // rows[1] 指向 viewer 形参，rows[3] 指向 sink 形参，互换必破坏形参标签核对。
        |rows| rows[1].3 = rows[3].3,
        |rows| rows[0].1.start += 1,
    ];
    for mutate in mutations {
        let (_, cmp) = replay_linear(MULTI_ERROR_PROGRAM, |_| {}, mutate)?;
        assert!(matches!(cmp, Comparison::Different(_)));
    }
    Ok(())
}

#[test]
fn a05_tampering_projected_call_mode_or_dropping_call_fails_before_compare() {
    let dropped_last_call = replay_linear(
        MULTI_ERROR_PROGRAM,
        |input| {
            let pos = input.blocks[0]
                .statements
                .iter()
                .rposition(|s| matches!(s.op, Op::CallUnit { .. }))
                .expect("at least one call");
            input.blocks[0].statements.remove(pos);
        },
        |_| {},
    );
    assert_eq!(dropped_last_call, Err("missing projected call".into()));

    let dropped_first_call = replay_linear(
        MULTI_ERROR_PROGRAM,
        |input| {
            let pos = input.blocks[0]
                .statements
                .iter()
                .position(|s| matches!(s.op, Op::CallUnit { .. }))
                .expect("at least one call");
            input.blocks[0].statements.remove(pos);
        },
        |_| {},
    );
    assert_eq!(dropped_first_call, Err("different projected call".into()));

    let flipped_mode = replay_linear(
        MULTI_ERROR_PROGRAM,
        |input| {
            let callee = input.blocks[0]
                .statements
                .iter()
                .find_map(|s| match s.op {
                    Op::CallUnit { callee, .. } => Some(callee),
                    _ => None,
                })
                .expect("at least one call");
            input.callees[callee][0].mode = Mode::Own;
        },
        |_| {},
    );
    assert_eq!(flipped_mode, Err("different projected argument".into()));
}

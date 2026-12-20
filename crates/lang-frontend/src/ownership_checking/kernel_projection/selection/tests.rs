//! 在生产投影的中立图上检查路径。对照侧用原件中的声明、引用和调用区间，
//! 不读取 Builder 的选臂计划或正式 ownership 结论。
use super::super::{Projection, project_function};
use crate::{
    analysis::{UnitSourceDescriptor, analyze_unit_names},
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};
use lang_frontend_kernel::input::{BorrowKind, Edge, Input, Op, Span};
use std::collections::BTreeMap;

const SOURCE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../scripts/loan_kernel/phase2_replay/tests/selected_capture/cb01_selected_capture_repeat.ko"
));

fn projection(text: &str) -> Projection {
    let mut sources = SourceMap::new();
    let user = sources.add_source("probe.ko", text).unwrap();
    let (names, types) = standard_environments();
    let snapshot = analyze_unit_names(
        sources,
        vec![UnitSourceDescriptor::memory_document(user)],
        names,
    )
    .unwrap();
    let typed = check_compilation_unit_types(
        snapshot.sources(),
        &snapshot.inputs(),
        snapshot.validated_names().unwrap(),
        &types,
    )
    .unwrap()
    .validate()
    .unwrap();
    let decl = snapshot
        .names()
        .index()
        .declarations()
        .iter()
        .find(|d| d.name() == "probe")
        .unwrap();
    project_function(
        text,
        snapshot.parsed_files()[0].ast(),
        snapshot.names(),
        typed.types(),
        decl,
    )
    .unwrap()
}

#[derive(Debug, PartialEq)]
enum Event {
    Open { declaration: Span, reference: Span },
    Use(Span),
    End(Span),
    Release(Span),
}

type Row = (Span, Event);

/// 按输入值走实际后继。借用号关联到开启处的引用，源槽关联到当前路径中的初始化点。
fn trace(input: &Input, text: &str, left: bool, times: usize) -> Option<Vec<Row>> {
    let mut block = input.entry;
    let mut locals = BTreeMap::new();
    let mut held = BTreeMap::new();
    let mut rows = Vec::new();
    for _ in 0..input.blocks.len() {
        let current = input.blocks.get(block)?;
        for step in &current.statements {
            let event = match step.op {
                Op::Init(id) => {
                    locals.insert(id, step.span);
                    continue;
                }
                Op::BorrowOpen {
                    borrow,
                    source,
                    ref tail,
                    kind: BorrowKind::Shared,
                } if source.field.is_none()
                    && source.element.is_none()
                    && !source.receiver
                    && tail.is_empty() =>
                {
                    assert_eq!(held.insert(borrow, source.span), None);
                    Event::Open {
                        declaration: *locals.get(&source.local)?,
                        reference: source.span,
                    }
                }
                Op::BorrowUse(id) => Event::Use(*held.get(&id)?),
                Op::BorrowClose(id) => Event::End(held.remove(&id)?),
                Op::StorageDead(id) => Event::Release(locals.remove(&id)?),
                Op::StorageLive(_) | Op::CallUnit { .. } => continue,
                _ => return None,
            };
            rows.push((step.span, event));
        }
        block = match current.edge {
            Edge::Goto(next) => next,
            Edge::Return => return held.is_empty().then_some(rows),
            Edge::Branch(yes, no) => {
                let take = if block == input.entry {
                    left
                } else {
                    let test = text.get(current.span.start..current.span.end)?;
                    times > test.strip_prefix("times > ")?.parse::<usize>().ok()?
                };
                if take { yes } else { no }
            }
        };
    }
    None
}

/// 参考选择按调用者真实源序。两次同名 action() 用不同位置区分，不能只计次数。
fn expected(text: &str, left: bool, times: usize) -> Vec<Row> {
    let find = |anchor: &str, part: &str| {
        let start = text.find(anchor).unwrap() + anchor.find(part).unwrap();
        Span {
            start,
            end: start + part.len(),
        }
    };
    let call = "invoke(times, selected)";
    let at = find(call, call);
    let argument = find(call, "selected");
    let left_decl = "val onLeft: () -> Unit = { emit(a) }";
    let right_decl = "val onRight: () -> Unit = { emit(b) }";
    let a = find("emit(a)", "a");
    let b = find("emit(b)", "b");
    let mut rows = vec![
        (
            find(left_decl, left_decl),
            Event::Open {
                declaration: find(r#"val a = Payload("left")"#, r#"val a = Payload("left")"#),
                reference: a,
            },
        ),
        (
            find(right_decl, right_decl),
            Event::Open {
                declaration: find(r#"val b = Payload("right")"#, r#"val b = Payload("right")"#),
                reference: b,
            },
        ),
    ];
    let line = text.lines().find(|l| l.contains("val selected")).unwrap();
    let (yes, no) = line.split_once(" else ").unwrap();
    let name = if left {
        yes.split_whitespace().last().unwrap()
    } else {
        no
    };
    let leaf = find(line, name);
    let (kept, skipped) = if name == "onLeft" { (a, b) } else { (b, a) };
    rows.extend([
        (leaf, Event::End(skipped)),
        (leaf, Event::Use(kept)),
        (
            argument,
            Event::Open {
                declaration: leaf,
                reference: argument,
            },
        ),
    ]);
    for (start, site) in text.match_indices("action()").take(times) {
        let site = Span {
            start,
            end: start + site.len(),
        };
        rows.extend([(site, Event::Use(argument)), (site, Event::Use(kept))]);
    }
    rows.extend([
        (at, Event::End(argument)),
        (at, Event::End(kept)),
        (at, Event::Release(leaf)),
    ]);
    rows
}

#[test]
fn the_selected_capture_is_used_zero_once_or_twice_until_the_argument_returns() {
    let swapped = SOURCE.replace("onLeft else onRight", "onRight else onLeft");
    for text in [SOURCE, &swapped] {
        let projected = projection(text);
        assert_eq!(projected.check(), Ok(()));
        for left in [true, false] {
            for times in 0..=2 {
                assert_eq!(
                    trace(&projected.input, text, left, times),
                    Some(expected(text, left, times)),
                    "left={left}, times={times}"
                );
            }
        }
    }
}

#[test]
fn changing_a_root_edge_call_site_or_end_invalidates_the_path() {
    let mut projected = projection(SOURCE);
    let input = &mut projected.input;
    let Edge::Branch(left, right) = input.blocks[input.entry].edge else {
        panic!("missing choice")
    };
    let complete = Some(expected(SOURCE, true, 2));
    assert_eq!(trace(input, SOURCE, true, 2), complete);
    input.blocks[input.entry].edge = Edge::Branch(right, left);
    assert_ne!(trace(input, SOURCE, true, 2), complete);
    input.blocks[input.entry].edge = Edge::Branch(left, right);
    let capture = &mut input.blocks[input.entry].statements;
    let [_, _, first, second] = capture.as_mut_slice() else {
        panic!("missing two captures")
    };
    let (Op::BorrowOpen { source: a, .. }, Op::BorrowOpen { source: b, .. }) =
        (&mut first.op, &second.op)
    else {
        panic!("missing capture loans")
    };
    let original = std::mem::replace(&mut a.local, b.local);
    assert_ne!(trace(input, SOURCE, true, 2), complete);
    if let Op::BorrowOpen { source, .. } = &mut input.blocks[input.entry].statements[2].op {
        source.local = original;
    }
    let Edge::Goto(guard) = input.blocks[left].edge else {
        panic!("missing guard")
    };
    let Edge::Branch(one, end) = input.blocks[guard].edge else {
        panic!("missing first call")
    };
    let Edge::Goto(guard) = input.blocks[one].edge else {
        panic!("missing second guard")
    };
    let Edge::Branch(two, _) = input.blocks[guard].edge else {
        panic!("missing second call")
    };
    // 即使没有一次回调，未选捕获、实参和被选环境也必须各自结束，归还实参在先。
    let empty = Some(expected(SOURCE, true, 0));
    for (block, index) in [(left, 0), (end, 0), (end, 1), (end, 2)] {
        let missing = input.blocks[block].statements.remove(index);
        assert_ne!(trace(input, SOURCE, true, 0), empty);
        input.blocks[block].statements.insert(index, missing);
    }
    input.blocks[end].statements.swap(0, 1);
    assert_ne!(trace(input, SOURCE, true, 0), empty);
    input.blocks[end].statements.swap(0, 1);
    assert_eq!(trace(input, SOURCE, true, 0), empty);
    input.blocks.swap(one, two);
    input.blocks[one].edge = Edge::Goto(guard);
    input.blocks[two].edge = Edge::Goto(end);
    assert_ne!(trace(input, SOURCE, true, 2), complete);
    let mut projected = projection(SOURCE);
    let close = projected.input.blocks[end].statements.remove(1);
    assert_ne!(trace(&projected.input, SOURCE, true, 2), complete);
    projected.input.blocks[one].statements.push(close);
    assert_ne!(trace(&projected.input, SOURCE, true, 2), complete);
    assert!(matches!(
        projected.check(),
        Err(lang_frontend_kernel::Failure::Invalid(_))
    ));
}

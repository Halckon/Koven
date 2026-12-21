//! 在生产投影的中立图上检查路径。对照侧用原件中的声明、引用和调用区间，
//! 不读取 Builder 的选臂计划或正式 ownership 结论。
use super::super::{
    Builder, Projection, project_function,
    source::{Source, bytes},
};
use crate::{
    analysis::{UnitSourceDescriptor, analyze_unit_names},
    name_resolution::UnitDeclaration,
    parser::{FunctionBody, FunctionForm, Item},
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};
use lang_frontend_kernel::input::{BorrowKind, Edge, Input, Op, Span};
use std::collections::BTreeMap;

const SOURCE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../scripts/loan_kernel/phase2_replay/tests/selected_capture/cb01_selected_capture_repeat.ko"
));

fn with_probe<T>(text: &str, check: impl FnOnce(Source<'_>, &UnitDeclaration) -> T) -> T {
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
    let src = Source {
        ast: snapshot.parsed_files()[0].ast(),
        names: snapshot.names(),
        typed: typed.types(),
        unit: decl.source_unit(),
    };
    check(src, decl)
}

fn projection(text: &str) -> Projection {
    with_probe(text, |src, decl| {
        project_function(text, src.ast, src.names, src.typed, decl).unwrap()
    })
}

fn with_builder(
    text: &str,
    inspect: impl FnOnce(Builder<'_>, &[crate::ast::StatementId], super::Selection),
) {
    with_probe(text, |src, decl| {
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(block),
                    ..
                },
            ..
        } = src.item(decl.root()).unwrap()
        else {
            panic!("missing body")
        };
        let elements = src.block(*block).unwrap();
        let span = bytes(src.ast.items().get(decl.root()).unwrap().span());
        let mut builder = Builder::new(src, text, span, false).unwrap();
        builder.current = builder.block();
        let choice = builder.find_selection(elements, decl).unwrap().unwrap();
        builder.selection = Some(choice);
        inspect(builder, elements, choice);
    });
}

#[test]
fn selection_requires_the_entire_group_from_the_actual_declaration() {
    with_builder(&multi_source(), |mut builder, elements, choice| {
        let index = elements
            .iter()
            .position(|&s| s == choice.statement)
            .unwrap();
        for &id in &elements[..index] {
            builder.statement(id).unwrap();
        }
        let [left, right] = choice.holders;
        let group = |b: &Builder<'_>| b.selected_hold(left, choice.leaves[0], &elements[..=index]);
        assert_eq!(group(&builder).unwrap().0, [0, 1]);
        builder.loans[1].open = false;
        assert!(group(&builder).is_err());
        builder.loans[1].open = true;
        builder.loans[1].symbol = None;
        assert!(group(&builder).is_err());
        builder.loans[1].symbol = Some(left);
        builder.loans.swap(0, 1);
        assert!(group(&builder).is_err());
        builder.loans.swap(0, 1);
        assert!(group(&builder).is_ok());
        // 两组均完整且类型相同。把整组挂在另一声明下仍不得通过。
        for loan in &mut builder.loans {
            loan.symbol = Some(if loan.symbol == Some(left) {
                right
            } else {
                left
            });
        }
        assert!(group(&builder).is_err());
    });
}

#[test]
fn only_a_unique_pair_of_verified_conflicts_changes_the_origin_order() {
    let text = format!("fun take(own p: Payload) {{}}\n{SOURCE}")
        .replace("emit(b)", "emit(a)")
        .replace("onLeft else onRight", "onRight else onLeft")
        .replace(
            "invoke(times, selected)",
            "take(a)\n    invoke(times, selected)",
        );
    with_builder(&text, |mut builder, elements, _| {
        builder.statements(elements, false).unwrap();
        builder.close_loans(0);
        builder.finish(Edge::Return);
        let site = builder.selection.unwrap().conflict.unwrap();
        let mut projected = builder.into_projection().unwrap();
        let verdict = projected.check();
        let [left, right] = *projected.selected_conflicts.take().unwrap();
        assert_ne!(left, right);
        assert_eq!(verdict, Err(left));
        assert_eq!(projected.check(), Err(right));
        let entry = projected.input.entry;
        let Edge::Branch(yes, no) = projected.input.blocks[entry].edge else {
            panic!("the original branch must remain visible")
        };
        let reject = |projection: &mut Projection, reason: &str| {
            assert!(
                projection.prove_selected_conflicts(site).is_err(),
                "{reason}"
            );
            assert!(projection.selected_conflicts.is_none());
            assert!(matches!(projection.input.blocks[entry].edge,
                Edge::Branch(a, b) if (a, b) == (yes, no)));
        };
        let index = projected.input.blocks[yes]
            .statements
            .iter()
            .position(|step| &text[step.span.start..step.span.end] == "take(a)")
            .unwrap();
        // 仅假臂拒绝时没有证据，真臂缺少未选借用结束时也不应套用真臂标签。
        let access = projected.input.blocks[yes].statements.remove(index);
        reject(&mut projected, "missing access");
        projected.input.blocks[yes]
            .statements
            .insert(index, access.clone());
        let close = projected.input.blocks[yes].statements.remove(0);
        reject(&mut projected, "skipped capture still held");
        projected.input.blocks[yes].statements.insert(0, close);
        // 相同主区间、根和标签也不足以证明两条实际操作唯一对应。
        projected.input.blocks[yes].statements.insert(index, access);
        reject(&mut projected, "ambiguous access");
    });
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
    let mut rows = Vec::new();
    let mut holds = BTreeMap::new();
    // 测例的闭包体只逐个 emit(name)。按同一声明中的首次引用定位，跨臂同名也分开。
    for line in text
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("val on"))
    {
        let name = line
            .split_whitespace()
            .nth(1)
            .unwrap()
            .trim_end_matches(':');
        let mut captures = Vec::new();
        for arg in line.split("emit(").skip(1) {
            let root = arg.split_once(')').unwrap().0;
            let decl = text
                .lines()
                .map(str::trim)
                .find(|l| l.starts_with(&format!("val {root} = ")))
                .unwrap();
            let mut reference = find(line, &format!("emit({root})"));
            reference.start += "emit(".len();
            reference.end -= 1;
            if !captures.contains(&reference) {
                captures.push(reference);
                rows.push((
                    find(line, line),
                    Event::Open {
                        declaration: find(decl, decl),
                        reference,
                    },
                ));
            }
        }
        holds.insert(name, captures);
    }
    let line = text.lines().find(|l| l.contains("val selected")).unwrap();
    let (yes, no) = line.split_once(" else ").unwrap();
    let name = if left {
        yes.split_whitespace().last().unwrap()
    } else {
        no
    };
    let leaf = find(line, name);
    let kept = &holds[name];
    let skipped = &holds[if name == "onLeft" {
        "onRight"
    } else {
        "onLeft"
    }];
    rows.extend(skipped.iter().rev().map(|&root| (leaf, Event::End(root))));
    rows.extend(kept.iter().map(|&root| (leaf, Event::Use(root))));
    rows.push((
        argument,
        Event::Open {
            declaration: leaf,
            reference: argument,
        },
    ));
    for (start, site) in text.match_indices("action()").take(times) {
        let site = Span {
            start,
            end: start + site.len(),
        };
        rows.push((site, Event::Use(argument)));
        rows.extend(kept.iter().map(|&root| (site, Event::Use(root))));
    }
    rows.push((at, Event::End(argument)));
    rows.extend(kept.iter().rev().map(|&root| (at, Event::End(root))));
    rows.push((at, Event::Release(leaf)));
    rows
}

#[test]
fn the_selected_capture_is_used_zero_once_or_twice_until_the_argument_returns() {
    let multi = multi_source();
    for original in [
        SOURCE,
        &multi,
        &multi.replace("emit(d); ", ""),
        &multi.replace("emit(b)", "emit(a)"),
        &multi
            .replace("emit(d); ", "")
            .replace("emit(a)", "emit(d); emit(a)"),
    ] {
        let swapped = original.replace("onLeft else onRight", "onRight else onLeft");
        for text in [original, &swapped] {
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
}

fn multi_source() -> String {
    SOURCE
        .replace(
            "val onLeft",
            "val c = Payload(\"third\")\n    val d = Payload(\"fourth\")\n    val onLeft",
        )
        .replace("emit(a)", "emit(c); emit(a); emit(c)")
        .replace("emit(b)", "emit(d); emit(b)")
}

#[test]
fn omission_or_reordering_of_an_individual_root_invalidates_the_path() {
    let text = multi_source();
    let mut projected = projection(&text);
    let input = &mut projected.input;
    let Edge::Branch(left, _) = input.blocks[input.entry].edge else {
        panic!("missing choice")
    };
    let Edge::Goto(guard) = input.blocks[left].edge else {
        panic!("missing guard")
    };
    let Edge::Branch(one, end) = input.blocks[guard].edge else {
        panic!("missing first call")
    };
    let complete = Some(expected(&text, true, 2));
    assert_eq!(trace(input, &text, true, 2), complete);
    // 两个未选根的关闭、两个所选根的交付、每次调用的捕获使用和最后归还均单独比对。
    for (block, first) in [(left, 0), (left, 2), (one, 1), (end, 1)] {
        let missing = input.blocks[block].statements.remove(first + 1);
        assert_ne!(trace(input, &text, true, 2), complete);
        input.blocks[block].statements.insert(first + 1, missing);
        input.blocks[block].statements.swap(first, first + 1);
        assert_ne!(trace(input, &text, true, 2), complete);
        input.blocks[block].statements.swap(first, first + 1);
    }
    let close = input.blocks[end].statements.remove(1);
    input.blocks[one].statements.push(close);
    assert_ne!(trace(input, &text, true, 2), complete);
    assert!(matches!(
        projected.check(),
        Err(lang_frontend_kernel::Failure::Invalid(_))
    ));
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

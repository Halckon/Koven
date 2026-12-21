use super::cleanup_input;
use lang_frontend_kernel::{graph, input::Op, ownership};

const SOURCE: &str = include_str!("../../../differential_cases/cleanup-call-targets.ko");

#[test]
fn a_valid_same_signature_target_swap_changes_the_call_even_when_ownership_agrees() {
    cleanup_input::from_source(SOURCE, "atJoin").unwrap();
    let mut projected = cleanup_input::project_source(SOURCE, "atJoin").unwrap();
    let statements = &mut projected.input.blocks[3].statements;
    let [left, right] = statements.as_mut_slice() else {
        panic!("expected exactly the two source calls")
    };
    let (Op::CallUnit { callee: first, .. }, Op::CallUnit { callee: second, .. }) =
        (&mut left.op, &mut right.op)
    else {
        panic!("expected direct calls")
    };
    assert_ne!(first, second);
    assert_eq!(&SOURCE[left.span.start..left.span.end], "left(first)");
    assert_eq!(&SOURCE[right.span.start..right.span.end], "right(second)");
    std::mem::swap(first, second);
    ownership::analyze(graph::validate(projected.input.clone()).unwrap()).unwrap();
    assert!(projected.verify().is_err());
    let edited = SOURCE
        .replace("left(first)", "right(first)")
        .replace("right(second)", "left(second)");
    cleanup_input::from_source(&edited, "atJoin").unwrap();
}

#[test]
fn the_source_call_inventory_rejects_missing_repeated_extra_or_misanchored_calls() {
    for fault in ["missing", "repeat", "extra", "anchor", "out-of-range"] {
        let mut projected = cleanup_input::project_source(SOURCE, "atJoin").unwrap();
        let steps = &mut projected.input.blocks[3].statements;
        match fault {
            "missing" => {
                steps.remove(0);
            }
            "repeat" => steps.push(steps[0].clone()),
            "extra" => {
                let mut extra = steps[0].clone();
                let text = "left(item)";
                extra.span.start = SOURCE.find(text).unwrap();
                extra.span.end = extra.span.start + text.len();
                steps.push(extra);
            }
            "anchor" => steps[0].span.start += 1,
            "out-of-range" => {
                let Op::CallUnit { callee, .. } = &mut steps[0].op else {
                    unreachable!()
                };
                *callee = usize::MAX;
            }
            _ => unreachable!(),
        }
        assert!(projected.verify().is_err(), "{fault}");
    }
}

#[test]
fn one_declaration_can_be_called_twice_at_different_byte_offsets() {
    let source = SOURCE.replace(
        "    right(second)",
        "    // 同一声明的第二个调用\n    left(second)",
    );
    let input = cleanup_input::from_source(&source, "atJoin").unwrap();
    let calls: Vec<_> = input.blocks[3]
        .statements
        .iter()
        .map(|step| {
            let Op::CallUnit { callee, .. } = step.op else {
                panic!("expected a source sink")
            };
            (callee, &source[step.span.start..step.span.end])
        })
        .collect();
    assert_eq!(calls, [(0, "left(first)"), (0, "left(second)")]);
}

#[test]
fn valid_graphs_cannot_run_the_two_calls_in_the_wrong_order_or_on_the_wrong_paths() {
    use lang_frontend_kernel::input::Edge;
    for change in ["reverse", "true-only", "before-guard", "unreachable"] {
        let mut candidate = cleanup_input::project_source(SOURCE, "atJoin").unwrap();
        let blocks = &mut candidate.input.blocks;
        match change {
            "reverse" => blocks[3].statements.swap(0, 1),
            "true-only" => {
                let call = blocks[3].statements.remove(0);
                blocks[1].statements.push(call);
            }
            "before-guard" => {
                let calls = std::mem::take(&mut blocks[3].statements);
                blocks[0].statements.extend(calls);
            }
            "unreachable" => blocks[0].edge = Edge::Return,
            _ => unreachable!(),
        }
        ownership::analyze(graph::validate(candidate.input.clone()).unwrap()).unwrap();
        assert!(candidate.verify().is_err(), "{change}");
    }
}

#[test]
fn swapping_the_true_and_false_successors_cannot_reverse_the_condition_for_a_call() {
    let source = SOURCE.replace(
        "if (flag) println(\"branch\")\n    left(first)",
        "if (flag) left(first)",
    );
    cleanup_input::from_source(&source, "atJoin").unwrap();
    let mut candidate = cleanup_input::project_source(&source, "atJoin").unwrap();
    candidate.input.blocks[0].edge = lang_frontend_kernel::input::Edge::Branch(2, 1);
    ownership::analyze(graph::validate(candidate.input.clone()).unwrap()).unwrap();
    assert!(candidate.verify().is_err());
}

#[test]
fn an_element_move_cannot_stand_in_for_a_whole_resource_handoff() {
    use lang_frontend_kernel::input::ElementIndex;
    let mut candidate = cleanup_input::project_source(SOURCE, "atJoin").unwrap();
    let Op::CallUnit { arguments, .. } = &mut candidate.input.blocks[3].statements[0].op else {
        panic!("expected a direct source call")
    };
    let arg = &mut arguments[0];
    arg.element = Some(ElementIndex::Unknown);
    let mut name = arg.span;
    name.end = name.start + 1;
    arg.name = Some(name);
    // 独立来源核对本身就应拒绝，不能依赖后续清理图的准入限制。
    assert!(candidate.verify().is_err());
}

#[test]
fn matching_a_callee_still_requires_its_own_mode_and_the_resolved_root_operand() {
    use lang_frontend_kernel::input::Mode;
    for change in ["mode", "different-roots", "operand-anchor"] {
        let mut candidate = cleanup_input::project_source(SOURCE, "atJoin").unwrap();
        let [left, right] = candidate.input.blocks[3].statements.as_mut_slice() else {
            unreachable!()
        };
        let (
            Op::CallUnit {
                arguments: first, ..
            },
            Op::CallUnit {
                arguments: second, ..
            },
        ) = (&mut left.op, &mut right.op)
        else {
            unreachable!()
        };
        match change {
            "mode" => candidate.input.callees[0][0].mode = Mode::Shared,
            "different-roots" => std::mem::swap(&mut first[0].local, &mut second[0].local),
            "operand-anchor" => first[0].span.start += 1,
            _ => unreachable!(),
        }
        ownership::analyze(graph::validate(candidate.input.clone()).unwrap()).unwrap();
        assert!(candidate.verify().is_err(), "{change}");
    }
}

/// 工厂体内的调用随入场内联，必须恰好一次落在 `BindOwn` 与形参 `StorageDead` 之间。
#[test]
fn an_inlined_factory_call_must_stay_once_inside_its_factory_entry() {
    const FACTORY: &str = include_str!("../../../differential_cases/cleanup-live-replacement.ko");
    let source = FACTORY
        .replace("    println(\"handoff during rhs\")\n    replaceByHandoff()\n", "")
        .replace("val sibling =", "var sibling =")
        .replace(
            "original = fresh()",
            "original = sibling\n        sibling = fresh()\n        original = afterHandoff(original)",
        );
    let locate = |input: &lang_frontend_kernel::input::Input| {
        input
            .blocks
            .iter()
            .enumerate()
            .find_map(|(block, b)| {
                b.statements
                    .iter()
                    .position(|step| {
                        matches!(step.op, Op::CallUnit { .. })
                            && &source[step.span.start..step.span.end] == "consume(previous)"
                    })
                    .map(|index| (block, index))
            })
            .expect("the inlined sink call")
    };
    let projected = cleanup_input::project_source(&source, "replaceIf").unwrap();
    let (block, index) = locate(&projected.input);
    projected.verify().unwrap();
    for fault in ["delete", "repeat", "false-path", "before-entry"] {
        let mut candidate = cleanup_input::project_source(&source, "replaceIf").unwrap();
        let blocks = &mut candidate.input.blocks;
        match fault {
            "delete" => {
                blocks[block].statements.remove(index);
            }
            "repeat" => {
                let call = blocks[block].statements[index].clone();
                blocks[block].statements.insert(index + 1, call);
            }
            "false-path" => {
                let call = blocks[block].statements.remove(index);
                blocks[2].statements.push(call);
            }
            "before-entry" => {
                let call = blocks[block].statements.remove(index);
                blocks[block].statements.insert(0, call);
            }
            _ => unreachable!(),
        }
        assert!(candidate.verify().is_err(), "{fault}");
    }
}

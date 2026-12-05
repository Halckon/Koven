//! 比较工厂返回新实例与归还原实例时的所有权和析构次序。
use super::{cleanup_input, host};
use std::path::Path;

const SOURCE: &str = include_str!("../../../differential_cases/cleanup-live-replacement.ko");
const STDOUT: &str = include_str!("../../../differential_cases/cleanup-live-replacement.stdout");

fn guarded_source() -> String {
    SOURCE.replace(
        "    println(\"handoff during rhs\")\n    replaceByHandoff()\n",
        "",
    )
}

fn output(source: &str) -> Result<String, String> {
    let sites =
        cleanup_input::guarded_main_output_literals(source, Path::new("Main.ko"), "replaceIf")?;
    let mut output = String::new();
    for span in sites {
        // 这里的测试输入使用未转义的普通字符串。
        output.push_str(&source[span.start + 1..span.end - 1]);
        output.push('\n');
    }
    Ok(output)
}

#[test]
fn moving_a_sibling_after_a_factory_retires_the_factory_instance_once() {
    let direct = guarded_source().replace(
        "original = fresh()",
        "original = fresh()\n        original = sibling",
    );
    let named = direct.replace(
        "return Resource(\"fresh result\")",
        "val saved = Resource(\"fresh result\")\n    return saved",
    );
    for source in [direct, named] {
        assert_eq!(
            output(&source).unwrap(),
            "overwrite\nevaluate fresh\nold\nfresh result\njoin\nsibling\nretain\njoin\nsibling\nold\n"
        );
    }
}

#[test]
fn factory_refills_the_moved_slot_without_relabeling_the_transferred_instance() {
    let source = guarded_source()
        .replace("val sibling =", "var sibling =")
        .replace(
            "original = fresh()",
            "original = sibling\n        sibling = fresh()",
        );
    assert_eq!(
        output(&source).unwrap(),
        "overwrite\nold\nevaluate fresh\njoin\nfresh result\nsibling\nretain\njoin\nsibling\nold\n"
    );
}

#[test]
fn an_own_factory_receives_the_transferred_instance_after_the_source_is_refilled() {
    let source = guarded_source()
        .replace("val sibling =", "var sibling =")
        .replace(
            "original = fresh()",
            "original = sibling\n        sibling = fresh()\n        original = afterHandoff(original)",
        );
    assert_eq!(
        output(&source).unwrap(),
        "overwrite\nold\nevaluate fresh\nconsume\nsibling\nhandoff finished\njoin\nfresh result\nhandoff result\nretain\njoin\nsibling\nold\n"
    );
}

#[test]
fn construction_finishes_before_the_overwritten_instance_is_dropped() {
    let source = guarded_source();
    let expected = STDOUT.split_once("handoff during rhs\n").unwrap().0;
    assert_eq!(output(&source).unwrap(), expected);
    // 完整入口还执行无条件的移交，不能直接取两条布尔路径作为全部输出。
    assert!(output(SOURCE).is_err());
}

#[test]
fn each_of_two_factories_contributes_its_own_prints_and_returned_instance() {
    let source = guarded_source()
        .replace("    println(\"evaluate fresh\")\n", "")
        .replace(
            "original = fresh()",
            "original = fresh()\n        original = next()",
        )
        + "\nfun next(): Resource { println(\"next\"); println(\"next\"); return Resource(\"second\") }\n";
    assert_eq!(
        output(&source).unwrap(),
        "overwrite\nold\nnext\nnext\nfresh result\njoin\nsibling\nsecond\nretain\njoin\nsibling\nold\n"
    );
}

#[test]
fn well_typed_factories_with_unmodeled_effects_do_not_gain_replacement_evidence() {
    let source = guarded_source();
    for candidate in [
        source.replace("println(\"evaluate fresh\")", "sideEffect()")
            + "\nfun sideEffect(): Unit {}\n",
        source.replace(
            "return Resource(\"fresh result\")",
            "val saved = Resource(\"fresh result\")\n    sideEffect()\n    return saved",
        ) + "\nfun sideEffect(): Unit {}\n",
        source
            .replace("original = fresh()", "original = afterHandoff(original)")
            .replace("consume(previous)", "println(\"retained until return\")"),
    ] {
        host::with_source(&candidate, |_, _, _| Ok(())).unwrap();
        assert!(output(&candidate).is_err());
    }
}

#[test]
fn repeated_calls_keep_both_print_sites_and_replace_distinct_instances() {
    use koven_offline_kernel::cleanup::trace::{Disposition, replay};
    let source = guarded_source()
        .replace(
            "original = fresh()",
            "original = fresh()\n        original = fresh()",
        )
        .replace(
            "println(\"evaluate fresh\")",
            "println(\"同\")\n    println(\"同\")",
        );
    let sites =
        cleanup_input::guarded_main_output_literals(&source, Path::new("Main.ko"), "replaceIf")
            .unwrap();
    let offsets: Vec<_> = source
        .match_indices("\"同\"")
        .map(|(offset, _)| offset)
        .collect();
    let printed: Vec<_> = sites
        .into_iter()
        .filter(|s| &source[s.start..s.end] == "\"同\"")
        .map(|s| s.start)
        .collect();
    assert_eq!(printed, [offsets[0], offsets[1], offsets[0], offsets[1]]);

    let input = cleanup_input::from_source(&source, "replaceIf").unwrap();
    let events = replay(&input, &[0, 1, 3]).unwrap();
    let released: Vec<_> = events
        .iter()
        .map(|e| {
            (
                e.disposition,
                e.instance.site.block,
                e.instance.site.init_index,
            )
        })
        .collect();
    assert_eq!(
        released,
        [
            (Disposition::Overwrite, 0, 0),
            (Disposition::Overwrite, 1, 0),
            (Disposition::Return, 0, 1),
            (Disposition::Return, 1, 1)
        ]
    );
}

#[test]
fn factory_owns_the_argument_before_the_inner_sink_consumes_it() {
    use koven_offline_kernel::input::Op;
    let source = guarded_source()
        .replace(
            "original = fresh()",
            "original = afterHandoff(original)\n        original = afterHandoff(original)",
        )
        .replace(
            "    consume(previous)",
            "    println(\"before consume\")\n    consume(previous)",
        );
    let expected = "overwrite\nbefore consume\nconsume\nold\nhandoff finished\nbefore consume\nconsume\nhandoff result\nhandoff finished\njoin\nsibling\nhandoff result\nretain\njoin\nsibling\nold\n";
    assert_eq!(output(&source).unwrap(), expected);

    let input = cleanup_input::from_source(&source, "replaceIf").unwrap();
    let arm = &input.blocks[1].statements;
    let outer_arguments: Vec<_> = source
        .match_indices("original = afterHandoff(original)")
        .take(2)
        .map(|(start, text)| start + text.rfind("original").unwrap())
        .collect();
    let sink_call = source.find("consume(previous)").unwrap();
    let sink_arg = sink_call + "consume(".len();
    assert_eq!(arm.len(), 10);
    for (invocation, operations) in arm.chunks_exact(5).enumerate() {
        let [live, moved, sink, dead, install] = operations else {
            unreachable!()
        };
        let Op::StorageLive(formal) = live.op else {
            panic!("missing factory parameter lifetime")
        };
        assert!(input.locals[formal].scoped);
        assert!(matches!(moved.op, Op::BindOwn { from: 0, to } if to == formal));
        assert_eq!(
            (moved.span.start, moved.span.end),
            (
                outer_arguments[invocation],
                outer_arguments[invocation] + "original".len()
            )
        );
        let Op::CallUnit { arguments, .. } = &sink.op else {
            panic!("missing actual sink call")
        };
        assert_eq!(
            (sink.span.start, sink.span.end),
            (sink_call, sink_call + "consume(previous)".len())
        );
        assert_eq!(arguments.len(), 1);
        assert_eq!(arguments[0].local, formal);
        assert_eq!(
            (arguments[0].span.start, arguments[0].span.end),
            (sink_arg, sink_arg + "previous".len())
        );
        assert!(matches!(dead.op, Op::StorageDead(local) if local == formal));
        assert!(matches!(install.op, Op::ReplaceFresh(0)));
    }
}

#[test]
fn consuming_a_sibling_retires_the_target_only_after_the_factory_returns() {
    let source = guarded_source().replace("original = fresh()", "original = afterHandoff(sibling)");
    assert_eq!(
        output(&source).unwrap(),
        "overwrite\nconsume\nsibling\nhandoff finished\nold\njoin\nhandoff result\nretain\njoin\nsibling\nold\n"
    );
}

#[test]
fn a_second_handoff_reports_the_actual_argument_that_has_already_moved() {
    use koven_offline_kernel::{Failure, cleanup::trace, input::Span, ownership};
    let source = guarded_source().replace(
        "original = fresh()",
        "consume(sibling)\n        original = afterHandoff(sibling)",
    );
    // 被调方在调用点前后定义，首诊断都应指向调用方失败的实际实参。
    let begin = source.find("fun afterHandoff(").unwrap();
    let end = source[begin..].find("\n}").unwrap() + begin + 2;
    let reordered = format!(
        "{}{}\n{}",
        &source[..begin],
        &source[end..],
        &source[begin..end]
    );
    // 槽间移交也会移空实参，不能在工厂内派生形参不可用的诊断。
    let transferred = source.replace("consume(sibling)", "original = sibling");
    let repeated = source.replace("consume(sibling)", "original = afterHandoff(sibling)");
    for source in [&source, &reordered, &transferred, &repeated] {
        host::with_source(source, |_, _, _| Ok(())).unwrap();
        let input = cleanup_input::from_source(source, "replaceIf").unwrap();
        let start = source.rfind("afterHandoff(sibling)").unwrap() + "afterHandoff(".len();
        let prior = source[..start].rfind("sibling").unwrap();
        assert_eq!(
            ownership::unique_prior_move(&input),
            Ok(Some(Span {
                start: prior,
                end: prior + "sibling".len()
            }))
        );
        assert_eq!(
            trace::all_returns(&input).unwrap_err(),
            Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 1,
                span: Span {
                    start,
                    end: start + "sibling".len()
                },
                conflict: None
            }
        );
    }
    // 连续三次交付虽有共同来源，但第二、三次是两个不同的失败操作。
    let third = repeated.replacen(
        "original = afterHandoff(sibling)",
        "original = afterHandoff(sibling)\n        original = afterHandoff(sibling)",
        1,
    );
    let input = cleanup_input::from_source(&third, "replaceIf").unwrap();
    assert_eq!(ownership::unique_prior_move(&input), Ok(None));
}

#[test]
fn a_factory_cannot_return_its_consumed_parameter_or_use_an_unmodeled_sink() {
    let source =
        guarded_source().replace("original = fresh()", "original = afterHandoff(original)");
    for candidate in [
        source.replace("consume(previous)", "consume(Resource(\"different\"))"),
        source.replace("return Resource(\"handoff result\")", "return previous"),
        source.replace(
            "return Resource(\"handoff result\")",
            "return Resource(name = \"named\")",
        ),
        source.replace("consume(previous)", "consume(previous)\n    sideEffect()")
            + "\nfun sideEffect(): Unit {}\n",
    ] {
        host::with_source(&candidate, |_, _, _| Ok(())).unwrap();
        assert!(output(&candidate).is_err());
    }
}

fn passthrough_source(body: &str) -> String {
    guarded_source().replace("original = fresh()", body)
        + "\nfun passthrough(own previous: Resource): Resource { println(\"pass\"); return previous }\n"
}

#[test]
fn two_returns_to_the_argument_slot_preserve_the_original_resource() {
    use koven_offline_kernel::{
        cleanup::{
            ResourceId,
            trace::{Disposition, replay},
        },
        input::Op,
    };

    let source = passthrough_source(
        "original = passthrough(original)\n        original = passthrough(original)",
    );
    let graph = cleanup_input::from_source(&source, "replaceIf").unwrap();
    let steps = &graph.blocks[1].statements;
    assert_eq!(steps.len(), 8);
    let returned = source.rfind("return previous").unwrap() + "return ".len();
    for ops in steps.chunks_exact(4) {
        let [open, bind, give_back, close] = ops else {
            unreachable!()
        };
        let Op::StorageLive(formal) = open.op else {
            panic!("missing formal scope")
        };
        assert!(matches!(bind.op, Op::BindOwn {from:0,to} if to == formal));
        assert!(matches!(give_back.op, Op::Transfer {from,to:0} if from == formal));
        assert_eq!(
            (give_back.span.start, give_back.span.end),
            (returned, returned + "previous".len())
        );
        assert!(matches!(close.op, Op::StorageDead(slot) if slot == formal));
    }
    let at_return = |owner| {
        (
            Disposition::Return,
            owner,
            ResourceId {
                block: 0,
                init_index: owner,
            },
            1,
        )
    };
    for arm in [1, 2] {
        let events = replay(&graph, &[0, arm, 3]).unwrap();
        assert_eq!(
            events
                .iter()
                .map(|event| (
                    event.disposition,
                    event.owner,
                    event.instance.site,
                    event.instance.occurrence
                ))
                .collect::<Vec<_>>(),
            [at_return(1), at_return(0)]
        );
    }
    assert_eq!(
        output(&source).unwrap(),
        "overwrite\npass\npass\njoin\nsibling\nold\nretain\njoin\nsibling\nold\n"
    );
    let fresh = source.replace(
        "return previous",
        "val saved = Resource(\"fresh\"); return Resource(\"another\")",
    );
    host::with_source(&fresh, |_, _, _| Ok(())).unwrap();
    assert!(output(&fresh).is_err());
}

#[test]
fn returning_the_formal_waits_for_factory_locals_before_installing_the_result() {
    use koven_offline_kernel::input::Op;

    for (argument, tail) in [
        ("original", "join\nsibling\nold\n"),
        ("sibling", "old\njoin\nsibling\n"),
    ] {
        let call = format!("passthrough({argument})");
        let source = passthrough_source(&format!("original = {call}")).replace(
            "return previous",
            "val first = Resource(\"first\"); val last = Resource(\"last\"); return previous",
        );
        let graph = cleanup_input::from_source(&source, "replaceIf").unwrap();
        // 同根提前直回也会打印相同内容，必须检查关闭形参之后才提交赋值。
        let [.., give, last, first, close, install, end] = graph.blocks[1].statements.as_slice()
        else {
            panic!("missing factory exit");
        };
        let Op::BindOwn { from, to } = give.op else {
            panic!("missing returned instance");
        };
        assert_eq!(&source[give.span.start..give.span.end], "previous");
        assert!(matches!(last.op, Op::StorageDead(_)));
        assert!(matches!(first.op, Op::StorageDead(_)));
        assert!(matches!(close.op, Op::StorageDead(slot) if slot == from));
        let Op::ReplaceFrom {
            source: result,
            to: 0,
        } = install.op
        else {
            panic!("missing assignment after factory exit");
        };
        assert_eq!(result.local, to);
        assert_eq!(&source[result.span.start..result.span.end], call);
        assert!(matches!(end.op, Op::StorageDead(slot) if slot == to));
        assert_eq!(
            output(&source).unwrap(),
            format!("overwrite\npass\nlast\nfirst\n{tail}retain\njoin\nsibling\nold\n")
        );
    }
}

#[test]
fn a_consumed_formal_cannot_escape_but_a_shadowing_local_can() {
    let source = passthrough_source("original = passthrough(sibling)").replace(
        "return previous",
        "consume(previous); val saved = Resource(\"fresh\"); return previous",
    );
    host::with_source(&source, |_, _, _| Ok(())).unwrap();
    assert!(output(&source).is_err());
    let shadow = source.replace("val saved", "val previous");
    assert_eq!(
        output(&shadow.replace("consume(previous); ", "")).unwrap(),
        "overwrite\npass\nsibling\nold\njoin\nfresh\nretain\njoin\nsibling\nold\n"
    );
    assert_eq!(
        output(&shadow).unwrap(),
        "overwrite\npass\nconsume\nsibling\nold\njoin\nfresh\nretain\njoin\nsibling\nold\n"
    );
}

#[test]
fn returning_to_another_slot_retires_only_its_previous_instance() {
    let source = passthrough_source("original = passthrough(sibling)");
    assert_eq!(
        output(&source).unwrap(),
        "overwrite\npass\nold\njoin\nsibling\nretain\njoin\nsibling\nold\n"
    );

    let empty = passthrough_source("consume(original)\n        original = passthrough(sibling)");
    assert_eq!(
        output(&empty).unwrap(),
        "overwrite\nconsume\nold\npass\njoin\nsibling\nretain\njoin\nsibling\nold\n"
    );
}

#[test]
fn factory_transfers_preserve_the_instance_and_drop_at_the_last_holder() {
    for (argument, tail) in [
        ("original", "join\nsibling\nold\n"),
        ("sibling", "old\njoin\nsibling\n"),
    ] {
        let source = passthrough_source(&format!("original = passthrough({argument})")).replace(
            "return previous",
            "val first = previous; val original = first; return original",
        );
        assert_eq!(
            output(&source).unwrap(),
            format!("overwrite\npass\n{tail}retain\njoin\nsibling\nold\n")
        );
    }
    // 旧实例移到最后声明的槽，须先于 middle 析构。返回的 first 在调用方退出时析构。
    let source = passthrough_source("original = passthrough(original)").replace(
        "return previous",
        "val first = Resource(\"first\"); val middle = Resource(\"middle\"); val last = previous; return first",
    );
    assert_eq!(
        output(&source).unwrap(),
        "overwrite\npass\nold\nmiddle\njoin\nsibling\nfirst\nretain\njoin\nsibling\nold\n"
    );
}

#[test]
fn a_failed_factory_transfer_reports_the_second_read_in_either_declaration_order() {
    use koven_offline_kernel::{
        Failure,
        cleanup::trace,
        input::{Op, Span},
    };
    for body in [
        "val saved = previous; return previous",
        "val saved = previous; val again = previous; return again",
        "val saved = previous; consume(previous); return saved",
        "consume(previous); val saved = previous; return saved",
    ] {
        let source =
            passthrough_source("original = passthrough(original)").replace("return previous", body);
        let split = source.find("fun passthrough").unwrap();
        let reordered = format!("{}{}", &source[split..], &source[..split]);
        for source in [source, reordered] {
            let graph = cleanup_input::from_source(&source, "replaceIf").unwrap();
            let formal = graph.blocks[1]
                .statements
                .iter()
                .find_map(|step| match step.op {
                    Op::BindOwn { from: 0, to } => Some(to),
                    _ => None,
                })
                .unwrap();
            let start = source.find(body).unwrap() + body.rfind("previous").unwrap();
            assert_eq!(
                trace::all_returns(&graph).unwrap_err(),
                Failure::Reject {
                    code: "MOVE_UNAVAILABLE",
                    local: formal,
                    span: Span {
                        start,
                        end: start + "previous".len()
                    },
                    conflict: None,
                }
            );
        }
    }
}

#[test]
fn named_factory_handoffs_bind_the_value_and_report_its_exact_second_read() {
    use koven_offline_kernel::{Failure, cleanup::trace, input::Span};
    let call = "original = passthrough(previous = /* 交付 */ sibling)";
    let source = passthrough_source(&format!("{call}\n        {call}"));
    let graph = cleanup_input::from_source(&source, "replaceIf").unwrap();
    let start = source.rfind(call).unwrap() + call.find("sibling").unwrap();
    assert_eq!(
        trace::all_returns(&graph).unwrap_err(),
        Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 1,
            span: Span {
                start,
                end: start + "sibling".len()
            },
            conflict: None,
        }
    );

    // 标签与调用方局部同名时，仍由等号右侧选择交付的实例。
    let named = passthrough_source("original = passthrough(previous = original)")
        .replace("sibling", "previous")
        .replace("return previous", "val saved = previous; return saved");
    let other = "fun passthrough(previous: Int): Resource { return Resource(\"other\") }\n";
    for source in [format!("{other}{named}"), format!("{named}{other}")] {
        assert_eq!(
            output(&source).unwrap(),
            "overwrite\npass\njoin\nprevious\nold\nretain\njoin\nprevious\nold\n"
        );
    }
}

#[test]
fn factory_argument_labels_do_not_expand_other_call_shapes() {
    let source = passthrough_source("original = passthrough(previous = original)");
    for outside in [
        source.replace("previous = original)", "previous = fresh())"),
        source.replace("previous = original)", "previous = (original))"),
        source
            .replace(
                "fun passthrough(own previous:",
                "fun passthrough(inout previous:",
            )
            .replace("return previous", "return Resource(\"other\")")
            .replace("previous = original)", "previous = &original)"),
        source.replace(
            "original = passthrough(previous = original)",
            "consume(previous = original)",
        ),
    ] {
        host::with_source(&outside, |_, _, _| Ok(())).unwrap();
        assert!(output(&outside).is_err());
    }
    assert!(output(&source.replace("previous = original)", "wrong = original)")).is_err());
}

#[test]
fn another_handoff_requires_refilling_the_argument_slot() {
    use koven_offline_kernel::{
        Failure,
        cleanup::trace,
        input::{Op, Span},
    };
    let call = "original = passthrough(sibling)";
    let source = passthrough_source(&format!("{call}\n        {call}"));
    let graph = cleanup_input::from_source(&source, "replaceIf").unwrap();
    let start = source.rfind("passthrough(sibling)").unwrap() + "passthrough(".len();
    assert_eq!(
        trace::all_returns(&graph).unwrap_err(),
        Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 1,
            span: Span {
                start,
                end: start + "sibling".len()
            },
            conflict: None,
        }
    );
    let refilled = passthrough_source(&format!(
        "{call}\n        sibling = Resource(\"next\")\n        {call}"
    ))
    .replace("val sibling", "var sibling");
    let graph = cleanup_input::from_source(&refilled, "replaceIf").unwrap();
    let results: Vec<_> = graph.blocks[1]
        .statements
        .iter()
        .filter_map(|step| {
            if let Op::ReplaceFrom { source, to: 0 } = step.op {
                assert_eq!(
                    &refilled[source.span.start..source.span.end],
                    "passthrough(sibling)"
                );
                Some(source.local)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(results.len(), 2);
    assert_ne!(results[0], results[1]);
    assert_eq!(
        output(&refilled).unwrap(),
        "overwrite\npass\nold\npass\nsibling\njoin\nnext\nretain\njoin\nsibling\nold\n"
    );
}

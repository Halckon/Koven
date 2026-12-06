//! 完整 caller 源码经 Phase 2 提供语句和调用事实，再由独立内核检查最后使用。
use super::{LAST_USE, LIVE_SOURCE, at, origin_input::with_straight_caller};
use koven_offline_kernel::return_origin::caller::{self, Outcome, Rejection};

// 这些单文件样例只有被选中的调用方可能出错。投影失败时没有可供对照的结论。
fn replay_all(source: &str) -> Result<(Outcome, Vec<Rejection>), String> {
    let (outcome, rejected) = with_straight_caller(
        source,
        "leaf",
        "nameOf",
        "main",
        "view",
        |proof, input, order| {
            let outcome = caller::check_with_order(proof, input, order)?;
            let rejected = caller::diagnostics(proof, input, order)?.collect::<Vec<_>>();
            Ok((outcome, rejected))
        },
    )?;
    super::baseline::assert_diagnostics(
        source,
        rejected
            .iter()
            .map(|r| (r.code, r.primary, r.origin, r.parameter)),
    );
    Ok((outcome, rejected))
}

fn replay(source: &str) -> Result<Outcome, String> {
    replay_all(source).map(|(outcome, _)| outcome)
}

fn assert_not_projected(source: &str) {
    // 查询本身总会成功，只有投影拒绝才能让这个断言通过。
    let projected =
        with_straight_caller(source, "leaf", "nameOf", "main", "view", |_, _, _| Ok(()));
    assert!(projected.is_err(), "{source}");
}

fn accepted(source: usize, end: usize) -> Outcome {
    Outcome::Accepted {
        source,
        field: 0,
        end,
    }
}

#[test]
fn chosen_owner_is_available_after_the_last_complete_read() {
    assert_eq!(replay_all(LAST_USE).unwrap(), (accepted(0, 460), vec![]));
    assert_eq!(
        replay(LIVE_SOURCE).unwrap(),
        Outcome::Rejected {
            code: "L0135",
            local: 0,
            primary: at(436, "source"),
            origin: at(409, "source"),
            parameter: at(43, "own h: Holder"),
        }
    );
}

#[test]
fn unused_results_and_successive_reads_have_different_end_points() {
    let unused = LAST_USE.replace("    println(view)\n", "");
    assert_eq!(replay(&unused).unwrap(), accepted(0, 423));
    let reads = LAST_USE.replace(
        "    println(view)",
        "    println(view)\n    /* 第二次 */ println( view  )",
    );
    let last = "println( view  )";
    assert_eq!(
        replay(&reads).unwrap(),
        accepted(0, reads.rfind(last).unwrap() + last.len())
    );
}

#[test]
fn an_earlier_read_cannot_end_a_loan_needed_by_a_later_statement() {
    let source = LIVE_SOURCE.replace(
        "    consume(source)",
        "    println(view)\n    consume(source)",
    );
    let operand = source.find("consume(source)").unwrap() + "consume(".len();
    assert_eq!(
        replay(&source).unwrap(),
        Outcome::Rejected {
            code: "L0135",
            local: 0,
            primary: at(operand, "source"),
            origin: at(409, "source"),
            parameter: at(43, "own h: Holder"),
        }
    );
}

#[test]
fn a_second_handoff_after_release_points_back_to_the_first_move() {
    let source = LAST_USE.replace(
        "    consume(source)\n",
        "    consume(source)\n    consume(source)\n",
    );
    assert_eq!(
        replay(&source).unwrap(),
        Outcome::Rejected {
            code: "L0131",
            local: 0,
            primary: at(493, "source"),
            origin: at(473, "source"),
            parameter: at(43, "own h: Holder"),
        }
    );
}

#[test]
fn the_second_source_formal_keeps_its_actual_occurrence_when_both_actuals_alias() {
    let source = LIVE_SOURCE
        .replace(
            "from source = leaf(second, source)",
            "from second = leaf(source, second)",
        )
        .replace("nameOf(source, other)", "nameOf(source, source)");
    let a = source.find("source, source)").unwrap() + "source, ".len();
    let m = source.find("consume(source)").unwrap() + "consume(".len();
    assert_eq!(
        replay(&source).unwrap(),
        Outcome::Rejected {
            code: "L0135",
            local: 0,
            primary: at(m, "source"),
            origin: at(a, "source"),
            parameter: at(43, "own h: Holder"),
        }
    );
}

#[test]
fn unsupported_code_cannot_publish_a_partial_verdict() {
    let hidden_read = LAST_USE.replace("    println(view)", "    if (true) { println(view) }");
    let before_loan = LAST_USE.replace(
        "    borrow val view",
        "    consume(source)\n    borrow val view",
    );
    let after_conflict = LIVE_SOURCE.replace(
        "    println(view)",
        "    println(view)\n    if (true) { println(view) }",
    );
    let nested = LAST_USE.replace("Holder(\"other\")", "Holder(source.name)");
    let opaque = LAST_USE.replace("{ println(h.name) }", "{ consume(h) }");
    for source in [hidden_read, before_loan, after_conflict, nested, opaque] {
        assert_not_projected(&source);
    }
}

#[test]
fn an_unrelated_owner_uses_its_own_type_and_selected_consumer_parameter() {
    let source = LAST_USE
        .replace(
            "fun main()",
            "class Another(val id: Int)\nfun consume(own x: Another): Unit {}\nfun main()",
        )
        .replace(
            "    val source =",
            "    val extra = Another(1)\n    val source =",
        )
        .replace("    println(view)", "    consume(extra)\n    println(view)");
    let end = source.find("println(view)").unwrap() + "println(view)".len();
    assert_eq!(replay(&source).unwrap(), accepted(1, end));
    let twice = source.replace(
        "    consume(extra)",
        "    consume(extra)\n    consume(extra)",
    );
    let argument = "extra";
    let first = twice.find("consume(extra)").unwrap() + "consume(".len();
    let second = twice.rfind("consume(extra)").unwrap() + "consume(".len();
    let parameter = "own x: Another";
    assert_eq!(
        replay(&twice).unwrap(),
        Outcome::Rejected {
            code: "L0131",
            local: 0,
            primary: at(second, argument),
            origin: at(first, argument),
            parameter: at(twice.find(parameter).unwrap(), parameter),
        }
    );
}

#[test]
fn named_order_preserves_the_selected_formal_and_the_consumed_binding() {
    let named = "nameOf(second = other, source = source)";
    let source = LAST_USE.replace("nameOf(source, other)", named);
    let last = source.find("println(view)").unwrap() + "println(view)".len();
    assert_eq!(replay(&source).unwrap(), accepted(0, last));

    let other = source.replace(
        "from source = leaf(second, source)",
        "from second = leaf(source, second)",
    );
    assert_eq!(
        replay(&other).unwrap(),
        Outcome::Rejected {
            code: "L0135",
            local: 1,
            primary: at(
                other.find("consume(other)").unwrap() + "consume(".len(),
                "other"
            ),
            origin: at(
                other.find("second = other").unwrap() + "second = ".len(),
                "other"
            ),
            parameter: at(43, "own h: Holder"),
        }
    );
}

#[test]
fn repeated_named_actuals_point_to_the_first_occurrence_when_it_supplies_the_second_formal() {
    let source = LIVE_SOURCE
        .replace(
            "from source = leaf(second, source)",
            "from second = leaf(source, second)",
        )
        .replace(
            "nameOf(source, other)",
            "nameOf(second = source, source = source)",
        );
    let origin = source.find("second = source").unwrap() + "second = ".len();
    let moved = source.find("consume(source)").unwrap() + "consume(".len();
    assert_eq!(
        replay(&source).unwrap(),
        Outcome::Rejected {
            code: "L0135",
            local: 0,
            primary: at(moved, "source"),
            origin: at(origin, "source"),
            parameter: at(43, "own h: Holder"),
        }
    );
}

#[test]
fn different_parameter_types_follow_the_named_binding_in_reverse_order() {
    let source = LAST_USE
        .replace("class Holder", "class Spare(val id: Int)\nclass Holder")
        .replace("fun leaf(", "fun consume(own x: Spare): Unit {}\nfun leaf(")
        .replace("borrow spare: Holder", "borrow spare: Spare")
        .replace("borrow second: Holder", "borrow second: Spare")
        .replace("Holder(\"other\")", "Spare(3)")
        .replace(
            "nameOf(source, other)",
            "nameOf(second = other, source = source)",
        );
    let end = source.find("println(view)").unwrap() + "println(view)".len();
    assert_eq!(replay(&source).unwrap(), accepted(0, end));
    let mismatched = source.replace(
        "second = other, source = source",
        "second = source, source = other",
    );
    assert_not_projected(&mismatched);
}

#[test]
fn failed_handoffs_keep_the_selected_occurrence_until_the_borrow_ends() {
    let named = LIVE_SOURCE
        .replace(
            "nameOf(source, other)",
            "nameOf(second = source, source = source)",
        )
        .replace(
            "    println(view)",
            concat!(
                "    consume(source)\n",
                "    println(view)\n",
                "    consume(other)\n",
                "    consume(source)\n",
                "    consume(source)",
            ),
        );
    let second = named.replace(
        "from source = leaf(second, source)",
        "from second = leaf(source, second)",
    );
    for (text, label) in [(&named, "source = "), (&second, "second = ")] {
        let uses: Vec<_> = text
            .match_indices("consume(source)")
            .map(|(start, _)| at(start + "consume(".len(), "source"))
            .collect();
        let rejection = |code, primary, origin| Rejection {
            code,
            local: 0,
            primary,
            origin,
            parameter: at(43, "own h: Holder"),
        };
        let borrowed = at(text.rfind(label).unwrap() + label.len(), "source");
        let (_, rejected) = replay_all(text).unwrap();
        assert_eq!(
            rejected,
            [
                rejection("L0135", uses[0], borrowed),
                rejection("L0135", uses[1], borrowed),
                rejection("L0131", uses[3], uses[2]),
            ]
        );
    }
}

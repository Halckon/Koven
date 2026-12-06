use super::{REPLACE, SOURCE, project};
use crate::cleanup_input::project_counted;
use koven_offline_kernel::{Failure, cleanup::flow_flags, input::Span};

fn diagnostic(text: &str) -> (Failure, Result<Option<Span>, Failure>) {
    let error = project_counted(text, "observe")
        .unwrap()
        .move_diagnostic()
        .unwrap()
        .unwrap();
    (error.failure, error.prior)
}

fn name(start: usize, value: &str) -> Span {
    Span {
        start,
        end: start + value.len(),
    }
}

fn missing(local: usize, span: Span) -> Failure {
    Failure::Reject {
        code: "MOVE_UNAVAILABLE",
        local,
        span,
        conflict: None,
    }
}

#[test]
fn a_body_error_precedes_a_failure_derived_from_the_next_iteration() {
    for next in [
        "consume(original)",
        "if (round < limit) { consume(original); return }",
        "if (round < limit) { consume(original) }",
    ] {
        let text = SOURCE.replace(REPLACE, &format!("val saved = original\n        {next}"));
        let prior = name(
            text.find("saved = original").unwrap() + "saved = ".len(),
            "original",
        );
        let read = name(text.rfind("original").unwrap(), "original");
        // 整图仍包含回边。即使返回臂不能重复，另一臂也能把空槽带回绑定处。
        let input = project(&text, "observe").unwrap();
        assert_eq!(flow_flags(&input).unwrap_err(), missing(0, prior));
        assert_eq!(diagnostic(&text), (missing(0, read), Ok(Some(prior))));
    }
}

#[test]
fn the_reported_owner_and_the_prior_site_come_from_the_same_pass() {
    let text = SOURCE.replace(
        REPLACE,
        "val saved = original\n        consume(saved)\n        consume(saved)",
    );
    let first = name(
        text.find("consume(saved)").unwrap() + "consume(".len(),
        "saved",
    );
    let last = name(text.rfind("saved").unwrap(), "saved");
    assert_eq!(diagnostic(&text), (missing(1, last), Ok(Some(first))));

    let text = SOURCE.replace(
        REPLACE,
        "val saved = original\n        val a = original\n        val b = original",
    );
    let read = name(
        text.find("a = original").unwrap() + "a = ".len(),
        "original",
    );
    assert_eq!(diagnostic(&text), (missing(0, read), Ok(None)));
}

#[test]
fn only_a_body_error_can_suppress_a_second_failure_on_the_backedge() {
    let text = SOURCE
        .replace(
            "var round",
            "val other = Resource(\"other\")\n    var round",
        )
        .replace(REPLACE, "consume(original)");
    let twice = "consume(other)\n    consume(other)";
    for (text, body) in [
        (
            text.replace("var round", &format!("{twice}\n    var round")),
            false,
        ),
        (
            text.replace(
                "consume(original)",
                &format!("{twice}\n        consume(original)"),
            ),
            true,
        ),
    ] {
        let first = name(
            text.find("consume(other)").unwrap() + "consume(".len(),
            "other",
        );
        let last = name(text.rfind("other").unwrap(), "other");
        assert_eq!(
            diagnostic(&text),
            (missing(1, last), Ok(body.then_some(first)))
        );
    }
}

#[test]
fn a_valid_first_iteration_does_not_erase_the_backedge_error() {
    let text = SOURCE.replace(REPLACE, "val saved = original");
    let read = name(text.rfind("original").unwrap(), "original");
    assert_eq!(diagnostic(&text), (missing(0, read), Ok(Some(read))));
}

#[test]
fn success_and_ambiguous_consumption_keep_their_distinct_results() {
    assert!(
        project_counted(SOURCE, "observe")
            .unwrap()
            .move_diagnostic()
            .unwrap()
            .is_none()
    );
    let text = SOURCE.replace(REPLACE,
        "if (round < limit) { consume(original) } else { consume(original) }\n        consume(original)");
    let read = name(text.rfind("original").unwrap(), "original");
    assert_eq!(diagnostic(&text), (missing(0, read), Ok(None)));
}

#[test]
fn a_limited_prior_query_cannot_replace_the_primary_error() {
    let text = SOURCE
        .replace(
            "var round",
            "var other = Resource(\"other\")\n    var round",
        )
        .replace(
            REPLACE,
            "other = original\n        consume(original)\n        original = Resource(\"again\")",
        );
    let input = project(&text, "observe").unwrap();
    // 每轮恢复根，首轮和整图只有同一处失败。原样保留内核对槽间赋值的查询结果。
    let prior = koven_offline_kernel::ownership::unique_prior_move(&input);
    let read = name(
        text.find("consume(original)").unwrap() + "consume(".len(),
        "original",
    );
    assert_eq!(diagnostic(&text), (missing(0, read), prior));
}

#[test]
fn only_a_consumption_on_the_continuing_path_can_cause_a_backedge_error() {
    for (yes, no, last) in [
        ("consume(original); return", "consume(original)", true),
        ("consume(original)", "consume(original); return", false),
        // 每轮先刷新再消费，只有下一轮的返回臂会读空槽。
        (
            "consume(original); return",
            "original = Resource(\"again\"); consume(original)",
            true,
        ),
    ] {
        let text = SOURCE.replace(
            REPLACE,
            &format!("if (round < limit) {{ {yes} }} else {{ {no} }}"),
        );
        let call = "consume(original)";
        let start = if last {
            text.rfind(call)
        } else {
            text.find(call)
        }
        .unwrap()
            + "consume(".len();
        let origin = name(start, "original");
        assert_eq!(diagnostic(&text), (missing(0, origin), Ok(Some(origin))));
    }
}

#[test]
fn a_replaced_move_cannot_locate_an_ambiguous_backedge() {
    let text = SOURCE.replace(
        REPLACE,
        "consume(original); original = Resource(\"again\")
        if (round < limit) { val saved = original } else { consume(original) }",
    );
    let first = name(
        text.find("saved = original").unwrap() + "saved = ".len(),
        "original",
    );
    // 绑定和另一臂的消费都能到达回边。选首区间不代表已证明唯一来源。
    assert_eq!(diagnostic(&text), (missing(0, first), Ok(None)));
}

#[test]
fn an_inherited_move_can_precede_the_first_arms_replacement() {
    let text = SOURCE.replace(
        REPLACE,
        "consume(original)
        if (round < limit) { original = Resource(\"again\"); consume(original) }",
    );
    // 假臂沿用分支前的消费，不能按遍历分支的次序选中真臂的新消费。
    let first = name(
        text.find("consume(original)").unwrap() + "consume(".len(),
        "original",
    );
    assert_eq!(diagnostic(&text), (missing(0, first), Ok(None)));
}

#[test]
fn the_first_backedge_diagnostic_selects_the_root_and_span_together() {
    let source = SOURCE.replace(
        "var round",
        "var other = Resource(\"other\")\n    var round",
    );
    let text = source.replace(
        REPLACE,
        "if (round < limit) { consume(original); consume(other); return }
         else { consume(other); consume(original) }",
    );
    let first = name(text.rfind("other").unwrap(), "other");
    assert_eq!(diagnostic(&text), (missing(1, first), Ok(None)));

    // 下一轮只在返回臂读取旧 other。删掉这条读取后，每轮都先覆盖 other。
    let text = text.replace("else {", "else { other = Resource(\"again\");");
    let first = name(text.rfind("other").unwrap(), "other");
    assert_eq!(diagnostic(&text), (missing(1, first), Ok(None)));
    let text = text.replace("consume(other); return", "return");
    let first = name(text.rfind("original").unwrap(), "original");
    assert_eq!(diagnostic(&text), (missing(0, first), Ok(Some(first))));
}

#[test]
fn a_root_overwritten_before_any_read_cannot_displace_a_live_root() {
    let text = SOURCE
        .replace(
            "var round",
            "var other = Resource(\"other\")\n    var round",
        )
        .replace(
            REPLACE,
            "other = Resource(\"again\"); consume(other)
        if (round < limit) { consume(original) } else { consume(original) }",
        );
    let first = name(
        text.find("consume(original)").unwrap() + "consume(".len(),
        "original",
    );
    assert_eq!(diagnostic(&text), (missing(0, first), Ok(None)));
}

#[test]
fn both_next_reads_can_point_to_a_consumption_outside_either_arm() {
    let arm = r#"consume(original); original = Resource("reset")"#;
    let text = SOURCE.replace(
        REPLACE,
        &format!("if (round < limit) {{ {arm} }} else {{ {arm} }}\n        consume(original)"),
    );
    let input = project(&text, "observe").unwrap();
    // 两个读取都可能失败，原有单操作查询必须保留 None。
    assert_eq!(
        koven_offline_kernel::ownership::unique_prior_move(&input),
        Ok(None)
    );
    let origin = name(text.rfind("original").unwrap(), "original");
    assert_eq!(diagnostic(&text), (missing(0, origin), Ok(Some(origin))));
}

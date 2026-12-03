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

//! 唯一一次字段调用位于省略 else 的 if 臂：交付只发生在一条路径上，出口按占用标志清理。
use crate::project;
use crate::whole_call_input::projection;
use koven_offline_kernel::{
    Failure,
    cleanup::{
        OwnerResources, dag_flags,
        trace::{self, Disposition::*},
    },
    input::{Edge, Op, Span, TypeClass::*},
};

const GUARDED: &str = "class Resource(val id: Int) { deinit() {} }

fun inspect(borrow first: Int, own second: Resource): Unit {}

fun transfer(flag: Boolean): Resource {
    val original = Resource(1)
    val unrelated = Resource(2)
    if (flag) {
        inspect(original.id, unrelated)
    }
    return original
}
";

fn at(text: &str, needle: &str) -> Span {
    let start = text.find(needle).unwrap();
    Span {
        start,
        end: start + needle.len(),
    }
}

fn owners(slots: &[OwnerResources]) -> Vec<(usize, bool)> {
    slots.iter().map(|s| (s.owner, s.always_owned)).collect()
}

#[test]
fn the_guarded_call_becomes_one_arm_and_the_omitted_else_joins_at_the_return() {
    let input = project(GUARDED, "transfer").unwrap();
    assert!(matches!(
        input.blocks.iter().map(|b| b.edge).collect::<Vec<_>>()[..],
        [Edge::Branch(1, 2), Edge::Goto(2), Edge::Return]
    ));
    let guard = at(GUARDED, "if (flag)").start + "if (".len();
    assert_eq!(
        input.blocks[0].span,
        Span {
            start: guard,
            end: guard + "flag".len()
        }
    );
    let close = GUARDED.find("unrelated)\n    }").unwrap() + "unrelated)\n    ".len();
    assert_eq!(
        input.blocks[1].span,
        Span {
            start: close,
            end: close + 1
        }
    );
    assert!(matches!(
        input.blocks[1].statements[..],
        [ref call] if matches!(call.op, Op::CallSharedFieldOwn { .. })
            && call.span == at(GUARDED, "inspect(original.id, unrelated)")
    ));
    assert!(matches!(input.blocks[2].statements[0].op, Op::Move(0)));
}

#[test]
fn only_the_delivering_path_clears_the_flag_of_the_second_root() {
    let input = project(GUARDED, "transfer").unwrap();
    assert_eq!(input.types, [LexicalResource, Copyable]);
    let plan = dag_flags(&input).unwrap();
    assert_eq!(owners(&plan.returns[&2]), [(1, false)]);
    assert_eq!(plan.flags, [1].into());
    let writes = plan
        .writes
        .iter()
        .flat_map(|(&block, writes)| writes.iter().map(move |w| (block, w.statement, w.owned)))
        .collect::<Vec<_>>();
    assert_eq!(writes, [(0, 1, true), (1, 0, false)]);
    // 两条路径的轨迹：交付路径在调用处消费，跳过路径在出口析构。
    let traces = trace::all_returns(&input).unwrap();
    let summary = |path: &[usize]| {
        traces[path]
            .iter()
            .map(|e| (e.disposition, e.owner))
            .collect::<Vec<_>>()
    };
    assert_eq!(summary(&[0, 1, 2]), [(Own { argument: 1 }, 1), (Move, 0)]);
    assert_eq!(summary(&[0, 2]), [(Move, 0), (Return, 1)]);
}

#[test]
fn a_pure_second_root_shares_the_flag_but_is_released_immediately() {
    let text = format!(
        "class Packet(val id: Int)\n{}",
        GUARDED
            .replace("own second: Resource", "own second: Packet")
            .replace("unrelated = Resource(2)", "unrelated = Packet(2)")
    );
    let input = project(&text, "transfer").unwrap();
    assert_eq!(input.types, [LexicalResource, PureMoveOnly, Copyable]);
    let plan = dag_flags(&input).unwrap();
    assert!(plan.returns[&2].is_empty());
    assert_eq!(owners(&plan.immediate.returns[&2]), [(1, false)]);
    assert_eq!(plan.flags, [1].into());
    // 纯移动根在轨迹中没有事件，只剩词法根的返回移出。
    for events in trace::all_returns(&input).unwrap().values() {
        let kinds = events
            .iter()
            .map(|e| (e.disposition, e.owner))
            .collect::<Vec<_>>();
        assert_eq!(kinds, [(Move, 0)]);
    }
}

#[test]
fn a_conflict_in_the_arm_and_a_return_after_one_path_delivered_are_rejected() {
    let same = GUARDED.replace(
        "inspect(original.id, unrelated)",
        "inspect(original.id, original)",
    );
    let input = project(&same, "transfer").unwrap();
    let call = at(&same, "inspect(original.id, original)");
    assert_eq!(
        dag_flags(&input),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: Span {
                start: call.end - "original)".len(),
                end: call.end - 1,
            },
            conflict: Some(at(&same, "original.id")),
        })
    );
    let returned = GUARDED.replace("return original", "return unrelated");
    let input = project(&returned, "transfer").unwrap();
    let error = dag_flags(&input).unwrap_err();
    let Failure::Reject {
        code: "MOVE_UNAVAILABLE",
        local: 1,
        span,
        ..
    } = error
    else {
        panic!("{error:?}")
    };
    let value = returned.rfind("unrelated").unwrap();
    assert_eq!(
        span,
        Span {
            start: value,
            end: value + "unrelated".len()
        }
    );
}

#[test]
fn shapes_outside_the_single_guarded_field_call_are_not_projected() {
    let call = "        inspect(original.id, unrelated)\n";
    for (case, reason, text) in [
        (
            "explicit else",
            "expected one if without else around the call",
            GUARDED.replace("    }\n    return", "    } else {\n    }\n    return"),
        ),
        (
            "second statement in the arm",
            "expected exactly one call in the guarded arm",
            GUARDED.replace(call, &format!("{call}        val extra = Resource(3)\n")),
        ),
        (
            "literal guard",
            "expected a resolved direct local name",
            GUARDED.replace("if (flag)", "if (true)"),
        ),
        (
            "non-Boolean parameter",
            "expected zero parameters or one Boolean guard",
            GUARDED
                .replace("flag: Boolean", "flag: Int")
                .replace("if (flag)", "if (flag == 0)"),
        ),
        (
            "unguarded call after a guard parameter",
            "expected one if without else around the call",
            GUARDED.replace("    if (flag) {\n", "").replace(
                &format!("{call}    }}\n"),
                "    inspect(original.id, unrelated)\n",
            ),
        ),
        (
            "whole-value call in the arm",
            "the guarded arm requires a field borrow call",
            GUARDED
                .replace("borrow first: Int", "borrow first: Resource")
                .replace("inspect(original.id,", "inspect(original,"),
        ),
    ] {
        assert_eq!(
            projection(&text, "transfer").err().as_deref(),
            Some(reason),
            "{case}"
        );
    }
}

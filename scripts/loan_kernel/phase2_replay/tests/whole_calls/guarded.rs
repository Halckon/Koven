//! 唯一一次字段调用位于省略 else 的 if 臂：交付只发生在一条路径上，出口按占用标志清理。
use crate::compare::{Comparison, compare_diagnostics};
use crate::project;
use crate::whole_call_input::{project_with_parameters, projection};
use koven_offline_kernel::{
    Failure,
    cleanup::{
        OwnerResources, dag_flags,
        trace::{self, Disposition::*},
    },
    input::{Edge, Op, Span, TypeClass::*},
    ownership::unique_prior_move,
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
    assert!(matches!(
        input.blocks[0].statements[..],
        [ref a, ref b] if matches!((&a.op, &b.op), (Op::Init(0), Op::Init(1)))
    ));
    assert!(matches!(
        input.blocks[2].statements[..],
        [ref ret] if matches!(ret.op, Op::Move(0))
    ));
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
    let (input, formals) = project_with_parameters(&same, "transfer").unwrap();
    let call = at(&same, "inspect(original.id, original)");
    let owned = Span {
        start: call.end - "original)".len(),
        end: call.end - 1,
    };
    assert_eq!(
        dag_flags(&input),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: owned,
            conflict: Some(at(&same, "original.id")),
        })
    );
    // 多块投影不经逐条诊断；直接用内核首错对照 Phase 2 前端的完整诊断。
    assert_eq!(formals[1], at(&same, "own second: Resource"));
    let expected = [("L0135", owned, at(&same, "original.id"), Some(formals[1]))];
    assert_eq!(
        compare_diagnostics(&same, expected.into_iter()),
        Ok(Comparison::Match)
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
    // 先前移交只在调用臂上发生，仍唯一指向调用中的实参。
    let delivered = at(&returned, "unrelated)");
    let delivered = Span {
        end: delivered.end - 1,
        ..delivered
    };
    assert_eq!(unique_prior_move(&input), Ok(Some(delivered)));
    let expected = [("L0131", span, delivered, None)];
    assert_eq!(
        compare_diagnostics(&returned, expected.into_iter()),
        Ok(Comparison::Match)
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
            "a transfer before the guard",
            "a guarded caller allows only one guarded call before return",
            GUARDED.replace("    if (flag)", "    val saved = original\n    if (flag)"),
        ),
        (
            "unbraced arm",
            "expected a braced control body",
            GUARDED
                .replace("if (flag) {\n", "if (flag)\n")
                .replace("unrelated)\n    }\n", "unrelated)\n"),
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

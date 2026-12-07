//! 通用投影的回归：固定差分源码的判定和首个拒绝位置与前端一致，范围外构造显式报告。
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use koven_offline_kernel::Failure;
use koven_offline_kernel::ownership::check_flow;

const STRAIGHT: &str = include_str!("../../differential_cases/move-to-local.ko");
const STRAIGHT_ERR: &str = include_str!("../../differential_cases/use-after-move.ko");
const BRANCH: &str = include_str!("../../differential_cases/move-other-owner-before-join.ko");
const BRANCH_ERR: &str = include_str!("../../differential_cases/use-after-conditional-move.ko");
const LOOP: &str = include_str!("../../differential_cases/fresh-owner-on-loop-backedge.ko");
const LOOP_ERR: &str = include_str!("../../differential_cases/use-after-loop-backedge.ko");
const CALL: &str = include_str!("../../differential_cases/move-after-shared-call.ko");

/// 返回首个拒绝的主区间文本；通过时返回 None。
fn verdict(source: &str, function: &str) -> Option<String> {
    let projection = project(source, function).expect("投影应在范围内");
    assert!(projection.tracked > 0, "固定样例都含有移动专属槽");
    match check_flow(projection.input) {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => {
            Some(format!("{code} {}", &source[span.start..span.end]))
        }
        Err(other) => panic!("内核未给出判定：{other:?}"),
    }
}

#[test]
fn the_six_whole_value_pairs_reject_exactly_where_the_frontend_reports_the_later_use() {
    // 前端对三份拒例的 L0131 均指向最后的 `return original` 名称；正例全部通过。
    for source in [STRAIGHT, BRANCH, LOOP] {
        assert_eq!(verdict(source, "transfer"), None);
    }
    for source in [STRAIGHT_ERR, BRANCH_ERR] {
        assert_eq!(
            verdict(source, "transfer").as_deref(),
            Some("MOVE_UNAVAILABLE original")
        );
    }
    // 回边样例在第二轮循环体内再次移出 original。
    assert_eq!(
        verdict(LOOP_ERR, "transfer").as_deref(),
        Some("MOVE_UNAVAILABLE original")
    );
}

#[test]
fn call_arguments_take_the_modes_selected_by_phase_2() {
    // inspect(borrow, own)：借用 original、交付 unrelated，之后仍可返回 original。
    assert_eq!(verdict(CALL, "transfer"), None);
    let consumed = CALL.replace(
        "inspect(original, unrelated)",
        "inspect(unrelated, original)",
    );
    assert_eq!(
        verdict(&consumed, "transfer").as_deref(),
        Some("MOVE_UNAVAILABLE original")
    );
}

#[test]
fn early_returns_close_nested_storage_and_loops_reach_their_exits() {
    let source = "class Resource(val id: Int)\n\
fun sink(own value: Resource) {}\n\
fun run(flag: Boolean) {\n    val root = Resource(0)\n    while (flag) {\n        val inner = Resource(1)\n        if (flag) {\n            sink(inner)\n            return\n        }\n        sink(inner)\n        if (flag) { break }\n    }\n    sink(root)\n}\n";
    assert_eq!(verdict(source, "run"), None);
    let twice = source.replace(
        "        sink(inner)\n        if",
        "        sink(root)\n        if",
    );
    assert_eq!(
        verdict(&twice, "run").as_deref(),
        Some("MOVE_UNAVAILABLE root")
    );
}

#[test]
fn constructs_that_touch_tracked_values_are_reported_out_of_scope() {
    let base =
        "class Resource(val id: Int)\nfun sink(own value: Resource) {}\nfun maybe(): Int? = null\n";
    for (body, reason) in [
        (
            "val r = Resource(1)\n    val f = { sink(r) }",
            "lambda captures",
        ),
        (
            "val r = Resource(1)\n    var n = 0\n    val f = { n = n + 1 }",
            "lambda writes",
        ),
        (
            "val r = Resource(1)\n    val k = maybe() ?: return",
            "jump inside an expression",
        ),
        (
            "val r = Resource(1)\n    val s = if (r.id > 0) 1 else 2",
            "control flow inside an expression",
        ),
    ] {
        let source = format!("{base}fun run() {{\n    {body}\n}}\n");
        let error = match project(&source, "run") {
            Ok(_) => panic!("{body} 应在范围外"),
            Err(error) => error,
        };
        assert!(error.contains(reason), "{body}: {error}");
    }
}

const PARTIAL: &str = include_str!(
    "../../../../crates/lang-frontend/tests/fixtures/phase3/structural-fail/partial-move.ko"
);
const FIELD_DURING: &str =
    include_str!("../../differential_cases/move-during-field-borrow-call.ko");
const IMMUTABLE: &str = include_str!("../../differential_cases/exclusive-call-immutable-owner.ko");
const WRITEBACK: &str = include_str!("../../differential_cases/owned-field-writeback.ko");
const FIELD_AFTER: &str = include_str!("../../differential_cases/field-move-read-after-consume.ko");

#[test]
fn partial_moves_stay_out_of_scope_instead_of_being_read() {
    // Guide 禁止部分移出；投影若把 `pair.first` 当作读取，就会在前端拒绝处给出通过。
    let error = project(PARTIAL, "fail").err().expect("部分移出应在范围外");
    assert!(error.contains("moves a component"), "{error}");
}

#[test]
fn field_borrows_hold_the_root_for_the_whole_call() {
    // `inspect(original.id, original)`：字段借用持续到调用结束，同一调用交付整根即冲突。
    assert_eq!(
        verdict(FIELD_DURING, "transfer").as_deref(),
        Some("LOAN_CONFLICT original")
    );
    // 同一根的不同字段分别借出且其一独占时，根级模型无法区分字段，报告范围外而不是误判
    // 为对不可变根的独占借用（前端接受此例）。
    let error = project(WRITEBACK, "main")
        .err()
        .expect("字段级独占借用应在范围外");
    assert!(
        error.contains("exclusive borrow of an untracked place"),
        "{error}"
    );
}

#[test]
fn diagnostic_spans_follow_the_frontend_conventions() {
    // 独占借用的主区间从 `&` 开始；读取已移出根的字段时标在字段名上。
    assert_eq!(
        verdict(IMMUTABLE, "transfer").as_deref(),
        Some("LOAN_IMMUTABLE &original")
    );
    assert_eq!(
        verdict(FIELD_AFTER, "fail").as_deref(),
        Some("LOAN_UNAVAILABLE second")
    );
}

#[test]
fn exclusive_access_through_components_or_borrowed_parameters_stays_out_of_scope() {
    // 前端对这些写法按字段可变性或借用形参的只读性拒绝（L0134/L0135）；根级模型不表达，
    // 投影必须报告范围外，而不是把 `&` 降为共享借用或把写入当作读取后接受。
    let base = "class Resource(var id: Int)\nclass Holder(var left: String, var right: String)\n\
value class Point(var x: Int, val r: Resource)\nfun bump(inout v: Int): Unit {}\n\
fun visit(inout target: String, borrow whole: Holder): Unit {}\n\
fun mutate(inout item: Resource): Unit {}\n\
fun two(inout a: Int, inout b: Int): Unit {}\nvalue class Pair(var x: Int)\n";
    for (signature, body) in [
        (
            "",
            "var first = Holder(\"a\", \"b\")\n    visit(&first.right, first)",
        ),
        ("", "val p = Point(1, Resource(0))\n    bump(&p.x)"),
        (
            "borrow input: Resource",
            "val keep = Resource(0)\n    mutate(&input)",
        ),
        (
            "borrow input: Resource",
            "val keep = Resource(0)\n    input.id = 2",
        ),
        ("", "val keep = Resource(0)\n    keep.id = 2"),
        // Copyable 值上的可变性与同一调用内的别名冲突（L0134/L0135）同样不由根级模型表达。
        ("", "val keep = Resource(0)\n    val n = 1\n    bump(&n)"),
        ("", "val keep = Resource(0)\n    var n = 1\n    two(&n, &n)"),
        (
            "",
            "val keep = Resource(0)\n    val q = Pair(1)\n    q.x += 1",
        ),
    ] {
        let source = format!("{base}fun run({signature}) {{\n    {body}\n}}\n");
        // 必须是投影自身的范围外原因，而不是源码有名称或类型错误。
        match project(&source, "run") {
            Ok(projection) => panic!("{body} 应在范围外，实际 tracked={}", projection.tracked),
            Err(error) => assert!(error.starts_with("general: "), "{body}: {error}"),
        }
    }
}

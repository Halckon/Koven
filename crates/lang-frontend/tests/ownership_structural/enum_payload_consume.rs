//! SPEC-0935：MoveOnly enum 的消费式匹配。owned subject 在 `is` 分支读取 MoveOnly payload
//! 时整体消费 subject；借用 subject 仍只能借用读取。

use super::*;

const PRELUDE: &str = "class Resource {}\n\
    enum class Msg { Text(body: Resource, n: Int), Pair2(a: Resource, b: Resource), Quit }\n\
    fun take(own item: Resource): Unit {}\n\
    fun look(m: Msg): Unit {}\n";

fn primaries(sources: &SourceMap, diagnostics: &[Diagnostic]) -> Vec<(String, String)> {
    diagnostics
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code().to_string(),
                sources
                    .slice(diagnostic.primary_span())
                    .unwrap()
                    .to_string(),
            )
        })
        .collect()
}

fn check(body: &str, expected: &[(&str, &str)]) {
    let text = format!("{PRELUDE}{body}");
    checked_each(&text, |sources, _, _, checked| {
        let expected = expected
            .iter()
            .map(|(code, slice)| (code.to_string(), slice.to_string()))
            .collect::<Vec<_>>();
        assert_eq!(
            primaries(sources, checked.diagnostics()),
            expected,
            "{text}"
        );
    });
}

/// owned 形参与局部 `val` 的 `is` 分支可把 MoveOnly payload 移出；分支之间互不影响。
#[test]
fn owned_subject_payload_moves_out_in_each_branch() {
    check(
        "fun param(own m: Msg): Unit = when (m) {\n\
             is Msg.Text -> take(m.body)\n\
             is Msg.Pair2 -> take(m.b)\n\
             is Msg.Quit -> {}\n\
         }\n\
         fun local(): Unit {\n\
             val m = Msg.Pair2(Resource(), Resource())\n\
             if (m is Msg.Pair2) take(m.a)\n\
         }",
        &[],
    );
}

/// 任一分支消费后，`when` 之后 subject 处于 maybe-moved，再使用报 L0131。
#[test]
fn consumed_subject_is_maybe_moved_after_the_when() {
    check(
        "fun after(own m: Msg): Unit {\n\
             when (m) {\n\
                 is Msg.Text -> take(m.body)\n\
                 is Msg.Pair2 -> {}\n\
                 is Msg.Quit -> {}\n\
             }\n\
             look(m)\n\
         }",
        &[("L0131", "m")],
    );
}

/// 取走一个 payload 即消费整个 subject：同一 case 的其余 payload 已随之 drop，不能再取。
#[test]
fn a_second_payload_move_from_the_same_subject_is_use_after_move() {
    check(
        "fun both(own m: Msg): Unit = when (m) {\n\
             is Msg.Pair2 -> { take(m.a); take(m.b) }\n\
             is Msg.Text -> {}\n\
             is Msg.Quit -> {}\n\
         }",
        &[("L0131", "b")],
    );
}

/// Copyable payload 的读取是复制，不消费 subject；之后仍可取走 MoveOnly payload。
#[test]
fn copyable_payload_reads_do_not_consume_the_subject() {
    check(
        "fun copyFirst(own m: Msg): Int = when (m) {\n\
             is Msg.Text -> { val n = m.n; take(m.body); n }\n\
             is Msg.Pair2 -> 0\n\
             is Msg.Quit -> 0\n\
         }",
        &[],
    );
}

/// 借用 subject 不取得 owner，移出 payload 仍被拒绝。
#[test]
fn borrowed_subject_payload_move_stays_rejected() {
    check(
        "fun borrowed(m: Msg): Unit = when (m) {\n\
             is Msg.Text -> take(m.body)\n\
             is Msg.Pair2 -> {}\n\
             is Msg.Quit -> {}\n\
         }",
        &[("L0133", "body")],
    );
}

/// 整体消费会析构其余 payload，因此仍借用着其余 payload 时取出必须报 loan 冲突。
#[test]
fn taking_a_payload_conflicts_with_a_live_loan_on_a_sibling_payload() {
    check(
        "fun look2(r: Resource): Unit {}\n\
         fun sibling(own m: Msg): Unit = when (m) {\n\
             is Msg.Pair2 -> { borrow val b: Resource = m.b; take(m.a); look2(b) }\n\
             is Msg.Text -> {}\n\
             is Msg.Quit -> {}\n\
         }",
        &[("L0135", "a")],
    );
}

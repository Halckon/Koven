//! 逐层共用同一局部的运行时选择链：检查次数随层数线性增长，而不是每层翻倍。
use super::*;
use std::fmt::Write;

#[test]
fn shared_selection_locals_are_checked_once_each() {
    let visits = |depth: usize| {
        let mut client = String::from(
            "package p\nimport q.accept\nfun up(x: Int): Int = x + 1\nfun down(x: Int): Int = x - 1\n\
             fun entry(p: Boolean): Unit {\nval f0 = if (p) ::up else ::down\n",
        );
        for level in 1..=depth {
            let source = level - 1;
            writeln!(client, "val f{level} = if (p) f{source} else f{source}").unwrap();
        }
        writeln!(client, "accept(f{depth})\n}}").unwrap();
        let fixture = Fixture::new(
            "package q\nfun accept(callback: (Int) -> Int): Unit {}",
            &client,
        );
        fixture.plan().callable_plan().callable_join_visits
    };
    let (short, long) = (visits(6), visits(12));
    assert!(short > 0, "the selection chain must reach the join check");
    assert_eq!(
        long,
        2 * short - visits(0),
        "each extra level costs the same"
    );
}

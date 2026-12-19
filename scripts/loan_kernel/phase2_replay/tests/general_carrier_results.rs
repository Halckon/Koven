//! carrier 结果函数体（Guide 12 N1a，剩余分组 2 的 W）：`View<T> from source` 的返回值是把来源
//! 交给范围构造或另一 carrier 调用的新描述符。只有受信标准源码能声明 carrier 生产者（用户源码
//! 报 L0164），这里逐个投影标准库 `ranges.ko` 的函数；期望值与前端对照（全部接受）。
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::{project_range, project_trusted_ranges};
use lang_frontend_kernel::Failure;

const RANGES: &str = host::standard::SOURCES[0].1;

/// 每个顶层 `fun`/`borrow fun` 声明所在的区间（到下一个声明为止）。
fn functions(text: &str) -> Vec<(usize, usize)> {
    let starts: Vec<usize> = text
        .match_indices('\n')
        .map(|(at, _)| at + 1)
        .filter(|&at| text[at..].starts_with("fun ") || text[at..].starts_with("borrow fun "))
        .collect();
    let ends = starts.iter().skip(1).copied().chain([text.len()]);
    starts.iter().copied().zip(ends).collect()
}

#[test]
fn standard_carrier_producers_project_and_are_accepted() {
    let all: Vec<_> = functions(RANGES)
        .into_iter()
        .filter(|&(start, end)| RANGES[start..end].contains("): View<"))
        .collect();
    assert_eq!(all.len(), 12, "ranges.ko 有 take/drop/dropLast 各四个重载");
    for range in all {
        let text = &RANGES[range.0..range.1];
        let projection = project_range(RANGES, Some("ranges.ko"), range)
            .unwrap_or_else(|e| panic!("{text}: {e}"));
        // 来源形参建槽（receiver `this` 是 Borrow receiver，不建槽），内核确有可拒绝的对象。
        let receiver = text.starts_with("borrow fun");
        assert_eq!(projection.tracked > 0, !receiver, "{text}");
        assert_eq!(projection.check(), Ok(()), "{text}");
    }
}

/// 受信 ranges 源码（标准库原文加测试辅助）中追加的 `f`：内核拒绝时返回码与相对 `f` 行首的
/// 偏移；投影报告范围外时返回 Err。
fn trusted(function: &str) -> Result<Option<(&'static str, usize)>, String> {
    let text =
        format!("{RANGES}\nclass Res(val n: Int)\nfun eatl(own xs: List<Res>) {{}}\n{function}\n");
    let base = text.trim_end().rfind('\n').expect("测试函数") + 1;
    match project_trusted_ranges(&text, "f")?.check() {
        Ok(()) => Ok(None),
        Err(Failure::Reject { code, span, .. }) => Ok(Some((code, span.start - base))),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn carrier_bodies_follow_the_frontend() {
    // 期望值逐例经前端核对。
    for (function, expected) in [
        // 前端接受：范围构造、carrier 调用、receiver 来源，以及每个返回都交付来源的多个返回。
        (
            "fun f(source: List<Res>): View<Res> from source = rangeView(source, 0, 1)",
            None,
        ),
        (
            "fun f(source: List<Res>): View<Res> from source = take(source, source.size)",
            None,
        ),
        (
            "fun f(source: List<Res>): View<Res> from source = source.take(1)",
            None,
        ),
        (
            "borrow fun List<Res>.f(): View<Res> from this = rangeView(this, 0, 1)",
            None,
        ),
        (
            "fun f(source: List<Res>, c: Boolean): View<Res> from source { while (c) { return rangeView(source, 0, 1) }; return take(source, 1) }",
            None,
        ),
        // 被调方是唯一末尾返回、转发到已证明生产者的函数（前端接受）。
        (
            "fun g(source: List<Res>): View<Res> from source { val n = 1; return take(source, n) }\nfun f(source: List<Res>): View<Res> from source = g(source)",
            None,
        ),
        // 前端 L0133：Borrow 来源不可移出。
        (
            "fun f(source: List<Res>): View<Res> from source { eatl(source); return rangeView(source, 0, 1) }",
            Some(("MOVE_BORROWED", 55)),
        ),
        // 前端 L0131：已移出的值不可再读。
        (
            "fun f(source: List<Res>, own xs: List<Res>): View<Res> from source { eatl(xs); return rangeView(source, 0, xs.size) }",
            Some(("LOAN_UNAVAILABLE", 107)),
        ),
    ] {
        assert_eq!(trusted(function), Ok(expected), "{function}");
    }
}

#[test]
fn unproven_carrier_sources_stay_out_of_scope() {
    for function in [
        // 前端 L0162：来源实参不是声明的来源。
        "fun f(source: List<Res>, other: List<Res>): View<Res> from source = rangeView(other, 0, 1)",
        "fun f(source: List<Res>, other: List<Res>): View<Res> from source = take(other, 2)",
        "borrow fun List<Res>.f(other: List<Res>): View<Res> from this = rangeView(other, 0, 1)",
        // 前端 L0162：派生 View 局部不是声明的来源。
        "fun f(source: List<Res>): View<Res> from source { borrow val v = take(source, 2); return take(v, 1) }",
        // 前端 L0164：条件表达式不是生产者返回。
        "fun f(source: List<Res>, c: Boolean): View<Res> from source = if (c) rangeView(source, 0, 1) else rangeView(source, 1, 2)",
        // 前端 L0164：被调方不是已证明的生产者（自递归、互递归、多个返回），复审。
        "fun f(source: List<Res>): View<Res> from source = f(source)",
        "fun f(source: List<Res>, c: Boolean): View<Res> from source { if (c) { return f(source, false) }; return take(source, 1) }",
        "fun g(source: List<Res>): View<Res> from source = f(source)\nfun f(source: List<Res>): View<Res> from source = g(source)",
        "fun g(source: List<Res>, c: Boolean): View<Res> from source { if (c) { return take(source, 1) }; return take(source, 2) }\nfun f(source: List<Res>): View<Res> from source = g(source, true)",
        "fun g(source: List<Res>, other: List<Res>): View<Res> from source = take(other, 1)\nfun f(source: List<Res>, other: List<Res>): View<Res> from source = g(source, other)",
        "borrow fun List<Res>.g(c: Boolean): View<Res> from this { if (c) { return take(this, 1) }; return take(this, 2) }\nfun f(source: List<Res>): View<Res> from source = source.g(true)",
    ] {
        assert!(trusted(function).is_err(), "{function}");
    }
}

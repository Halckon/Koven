//! 通用投影：受信标准扩展的 `borrow` receiver（Guide 05 只开放这类扩展，receiver 只能是 `borrow`）。
//! `this` 按 Borrow 形参处理：读取与按 Borrow 传递是读取，移出、存入局部或赋值报告范围外。
//! 标准源码在带标准源码的编译单元中分析，与 CLI 一致；期望值与同一单元上的前端对照。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::{project, project_with_standard};
use host::standard::SOURCES;
use koven_offline_kernel::ownership::check_flow;

const TEXT: &str = SOURCES[2].1;

#[test]
fn standard_string_extensions_project_with_a_borrowed_receiver() {
    // 这些扩展只读取 `this`、按 Borrow 传给标准内部函数；原先整体报告范围外。
    assert_eq!(SOURCES[2].0, "koven/text/text.ko");
    let mut tracked = 0;
    for name in [
        "byteLength",
        "toBytes",
        "sliceBytes",
        "checkedPlus",
        "startsWith",
        "endsWith",
        "indexOfBytes",
        "contains",
        "trim",
        "trimStart",
        "trimEnd",
        "toCharArray",
        "lines",
        "split",
    ] {
        let projection =
            project_with_standard(TEXT, "text.ko", name).unwrap_or_else(|e| panic!("{name}: {e}"));
        tracked += projection.tracked;
        assert_eq!(check_flow(projection.input), Ok(()), "{name}");
    }
    // 这些扩展只有移动专属的 Borrow 形参（Shared 根，只被共享使用），与前端同为接受。
    assert_eq!(tracked, 6);
}

#[test]
fn receivers_outside_the_trusted_standard_extensions_never_reach_the_projection() {
    // 用户扩展在前端类型阶段即以 L0164 拒绝（Guide 05 只开放受信标准扩展），宿主不会对它们投影；
    // 因此“移出或存入 `this`”这类写法只可能出现在已被前端拒绝的程序里，无法构造对照例。
    let pre = "class R(val id: Int)\nfun keep(own r: R): R = r\nfun look(r: R): Boolean = true\n";
    for function in [
        "borrow fun R.f(): R = keep(this)",
        "borrow fun R.f(): Boolean = look(this)",
        "fun R.f(): Boolean = look(this)",
    ] {
        let reason = project(&format!("{pre}{function}\n"), "f").err();
        assert!(
            reason
                .as_deref()
                .is_some_and(|r| r.contains("L0164") || r.contains("diagnostics")),
            "{function}: {reason:?}"
        );
    }
}

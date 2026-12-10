//! 通用投影按源码区间选择函数：同一文件中的重载同名函数各自投影，语料统计据此逐个对照。
//! 期望值与固定前端（`analyze_basic_unit_ownership`）对照：第一个 `f` 报 L0131，第二个接受。
mod general_input;
// 共享宿主的其余辅助函数供其他投影使用。
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::{project, project_range};
use koven_offline_kernel::{Failure, ownership::check_flow};

const SOURCE: &str = "class R(val id: Int)\n\
fun take(own r: R) {}\n\
fun f(own h: R) { take(h); take(h) }\n\
fun f(own h: R, n: Int) { take(h) }\n";

/// 第 `nth` 个 `fun f` 所在行的区间。
fn range(nth: usize) -> (usize, usize) {
    let start = SOURCE.match_indices("fun f").nth(nth).expect("重载").0;
    let end = start + SOURCE[start..].find('\n').expect("行尾");
    (start, end)
}

#[test]
fn overloads_with_the_same_name_are_projected_one_by_one() {
    // 按名称无法区分，统计会把它们都记为范围外。
    assert!(project(SOURCE, "f").is_err());
    let first = project_range(SOURCE, None, range(0)).expect("第一个 f");
    let (start, _) = range(0);
    // L0131 "h" @32
    match check_flow(first.input) {
        Err(Failure::Reject { code, span, .. }) => {
            assert_eq!((code, span.start - start), ("MOVE_UNAVAILABLE", 32))
        }
        other => panic!("{other:?}"),
    }
    let second = project_range(SOURCE, None, range(1)).expect("第二个 f");
    assert!(second.tracked > 0);
    assert_eq!(check_flow(second.input), Ok(()));
}

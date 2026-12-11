//! SPEC-0923（E1b）：声明初始化全分支终止与解构 `Nothing` 源类型。
use super::{codes, diagnostic_spans, unit_entries::checked_entries};

/// E1b 原见证（SPEC-0326 §5）：局部 `val`/`var` 的 initializer 全分支 return 时声明不正常
/// 完成，函数末尾不可达，不得报 L0088；SPEC-0392 §26 修复后由本测试锁定。
#[test]
fn local_initializer_returning_on_every_branch_terminates_the_body_in_both_unit_entries() {
    let text = "fun fail(): Nothing { return fail() }
                fun viaIf(flag: Boolean): Int { val result = if (flag) return 1 else return 2 }
                fun viaWhen(n: Int): Int {
                    val result = when (n) {
                        0 -> return 10
                        else -> return 20
                    }
                }
                fun annotated(flag: Boolean): Int {
                    val r: Int = if (flag) { return 1 } else { return 2 }
                }
                fun mutable(flag: Boolean): Int {
                    var r = if (flag) return 1 else return 2
                }
                fun subjectless(flag: Boolean): Int {
                    val r = when {
                        flag -> return 3
                        else -> return 4
                    }
                }
                fun viaNothingCall(flag: Boolean): Int {
                    val r = if (flag) return 1 else fail()
                }
                fun nested(flag: Boolean): Int {
                    block {
                        val r = if (flag) return 1 else return 2
                    }
                }";
    let (_, _, entries) = checked_entries(text);
    for (_, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.validate().is_ok());
    }
}

/// 只有一条分支终止时 initializer 仍可正常完成，函数末尾可达，继续报 L0088。
#[test]
fn local_initializer_with_a_completing_branch_still_reports_missing_return() {
    let text = "fun partial(flag: Boolean): Int {
                    val r = if (flag) 1 else return 2
                }";
    let (_, _, entries) = checked_entries(text);
    for (_, typed) in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0088"]);
    }
}

/// Guide v0.73：解构的源类型为 `Nothing` 时没有可匹配的分量，Phase 2 以 L0172 拒绝；
/// primary 为解构 pattern，label 指向 initializer。不得退化为 deferred（最终准入 L0165），
/// 也不因声明不正常完成而额外报 L0088。
#[test]
fn destructuring_a_nothing_initializer_reports_l0172_in_both_unit_entries() {
    let text = "fun fail(): Nothing { return fail() }
                fun viaIf(flag: Boolean): Int {
                    val (a, b) = if (flag) return 1 else return 2
                }
                fun viaCall(): Int {
                    val (first, second) = fail()
                }";
    let (sources, _, entries) = checked_entries(text);
    for (_, typed) in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0172", "L0172"]);
        assert_eq!(
            diagnostic_spans(&sources, &typed.diagnostics()[0]),
            ("(a, b)", "if (flag) return 1 else return 2")
        );
        assert_eq!(
            diagnostic_spans(&sources, &typed.diagnostics()[1]),
            ("(first, second)", "fail()")
        );
    }
}

//! SPEC-1089：整根替换先求值。用同一轮正式检查核对主区间及冲突来源。
use super::{PRE, check_first};

const MOVED: (&str, &str) = ("L0131", "MOVE_UNAVAILABLE");
const PARTIAL: (&str, &str) = ("L0132", "MOVE_COMPONENT");
const BORROWED: (&str, &str) = ("L0133", "MOVE_BORROWED");
const CONFLICT: (&str, &str) = ("L0135", "LOAN_CONFLICT");

fn check(body: &str, expected: Option<(&str, &str)>) -> Result<(), String> {
    let source = format!(
        "{PRE}class Wrap(var first: Node, var second: Node)\n\
         fun consume(own w: Node) {{}}\n\
         fun getNode(own n: Node): Node = n\n\
         fun take(own x: Res): Int = x.id\n\
         fun make(g: () -> Int): Node = Node(Holder(Res(1), Res(2), Res(3), 4), Res(g()))\n\
         fun read(x: Res): Int = x.id\n\
         fun readNode(n: Node) {{}}\n\
         fun f(own w: Node, own other: Node, own wrapper: Wrap, ref: Node, c: Boolean) {{\n\
             var a = w; {body}\n}}"
    );
    check_first(&source, body, expected)
}

#[test]
fn moved_argument_precedes_the_target() -> Result<(), String> {
    check(
        "consume(other); borrow val v = a.inner.left; a = getNode(other); read(v)",
        Some(MOVED),
    )
}

#[test]
fn held_argument_reports_the_rhs_access_and_its_loan() -> Result<(), String> {
    check(
        "borrow val v = a.inner.left; a = getNode(a); read(v)",
        Some(CONFLICT),
    )?;
    // 参数和目标分别被借用，冲突标签须指向参数的持有者。
    check(
        "borrow val v = a.inner.left; borrow val h = other; a = getNode(other); read(v); readNode(h)",
        Some(CONFLICT),
    )
}

#[test]
fn component_argument_precedes_the_target() -> Result<(), String> {
    check(
        "borrow val v = a.inner.left; a = getNode(wrapper.first); read(v)",
        Some(PARTIAL),
    )
}

#[test]
fn borrowed_argument_precedes_the_target() -> Result<(), String> {
    check(
        "borrow val v = a.inner.left; a = getNode(ref); read(v)",
        Some(BORROWED),
    )
}

#[test]
fn then_arm_precedes_the_joined_target() -> Result<(), String> {
    check(
        "borrow val v = a.inner.left; a = if(c) wrapper.first else other; read(v)",
        Some(PARTIAL),
    )
}

#[test]
fn else_arm_precedes_the_joined_target() -> Result<(), String> {
    check(
        "borrow val v = a.inner.left; a = if(c) other else wrapper.first; read(v)",
        Some(PARTIAL),
    )
}

#[test]
fn only_a_failed_rhs_preempts_this_replacement() -> Result<(), String> {
    for (body, outcome) in [
        (
            "borrow val v = a.inner.left; a = getNode(other); read(v)",
            Some(CONFLICT),
        ),
        (
            "borrow val v = a; a = if(c) getNode(other) else other; readNode(v)",
            Some(CONFLICT),
        ),
        (
            "borrow val v = a; a = getNode(wrapper.first); readNode(v)",
            Some(PARTIAL),
        ),
        (
            "consume(other); consume(other); borrow val v = a; a = getNode(ref); readNode(v)",
            Some(MOVED),
        ),
        (
            "borrow val v = a.inner.left; var b = other; b = getNode(b); read(v)",
            None,
        ),
        ("borrow val v = a.inner.left; read(v); a = getNode(a)", None),
        (
            "borrow val v = a.inner.left; a = getNode(other); consume(other); read(v)",
            Some(CONFLICT),
        ),
    ] {
        check(body, outcome)?;
    }
    Ok(())
}

#[test]
fn independent_and_nested_replacements_keep_their_own_rhs() -> Result<(), String> {
    for (assignments, expected) in [
        ("a = getNode(wrapper.first); b = getNode(ref)", PARTIAL),
        ("a = getNode(ref); b = getNode(a)", BORROWED),
        ("a = if(c) { b = getNode(ref); b } else b", BORROWED),
        (
            "a = Node(Holder(Res(1), Res(2), Res(3), 4), Res(5)); b = getNode(ref)",
            CONFLICT,
        ),
    ] {
        let body = format!(
            "var b = other; borrow val v = a; borrow val h = b; {assignments}; readNode(v); readNode(h)"
        );
        check(&body, Some(expected))?;
    }
    Ok(())
}

#[test]
fn first_round_and_lambda_body_use_their_own_evaluation_order() -> Result<(), String> {
    check(
        "borrow val v = a; while(c) { a = getNode(ref); readNode(v) }",
        Some(BORROWED),
    )?;
    check(
        "val run = { var q = Node(Holder(Res(1), Res(2), Res(3), 4), Res(5)); \
         borrow val v = q; q = getNode(q); readNode(v) }; run()",
        Some(CONFLICT),
    )
}

#[test]
fn only_a_checked_lambda_in_this_rhs_precedes_the_conflict() -> Result<(), String> {
    for (body, expected) in [
        (
            "borrow val v = a; a = make({ val z = Res(1); take(z); take(z) }); readNode(v)",
            MOVED,
        ),
        (
            "borrow val v = a; a = if(c) { val go = { val z = Res(1); take(z); take(z) }; other } \
             else other; readNode(v)",
            MOVED,
        ),
        (
            "val run = { var x = Node(Holder(Res(1), Res(2), Res(3), 4), Res(5)); borrow val v = x; \
             x = make({ val z = Res(1); take(z); take(z) }); readNode(v) }; run()",
            MOVED,
        ),
        (
            "borrow val v = a; a = make({ val z = Res(1); take(z) }); readNode(v)",
            CONFLICT,
        ),
        (
            "borrow val v = a; a = getNode(other); val go = { val z = Res(1); take(z); take(z) }; readNode(v)",
            CONFLICT,
        ),
        // 捕获已不可用，前端不进入体内。不能选中源码位置更早的重复移出。
        (
            "consume(other); borrow val v = a; a = make({ val z = Res(1); take(z); take(z); \
             readNode(other); 0 }); readNode(v)",
            ("L0131", "LOAN_UNAVAILABLE"),
        ),
    ] {
        check(body, Some(expected))?;
    }
    Ok(())
}

#[test]
fn recovery_cannot_promote_a_back_edge_error_over_the_first_target_conflict() -> Result<(), String>
{
    // 末尾异根赋值的两槽都可能为空，触发联合路径恢复。other 仅从第二轮才不可用。
    for (rhs, expected) in [
        ("getNode(other)", CONFLICT),
        ("if(c) getNode(other) else other", CONFLICT),
        ("if(c) other else getNode(other)", CONFLICT),
        ("if(c) getNode(ref) else other", BORROWED),
        ("if(c) getNode(other) else ref", BORROWED),
    ] {
        let body = format!(
            "var b = Node(Holder(Res(1), Res(2), Res(3), 4), Res(5)); borrow val v = a; \
             while(c) {{ a = {rhs}; readNode(v) }}; if(c) consume(b); b = other"
        );
        check(&body, Some(expected))?;
    }
    // 后续无关循环和异根赋值都不能取消前面已失败的右值。
    for suffix in ["", "while(c) { readNode(y) }; "] {
        let body = format!(
            "borrow val v = a; a = getNode(ref); readNode(v); var x = other; \
             var y = Node(Holder(Res(1), Res(2), Res(3), 4), Res(5)); \
             {suffix}if(c) {{ consume(x) }} else {{ consume(y) }}; x = y"
        );
        check(&body, Some(BORROWED))?;
    }
    Ok(())
}

//! 通用投影：调用实参的一级字段（字段级 place 提案 K1）。跟踪槽的一级字段作为 Borrow 或 Inout 实参时
//! 以字段身份交给内核：不同字段不重叠，同一字段与整根重叠（Guide 10）。字段的可写性（K2）见
//! `general_field_writability`。期望值与固定前端（`analyze_basic_unit_ownership`）逐例对照，注释为
//! 前端诊断；偏移从 `fun f` 起算，None 为双方接受。
#[path = "general_field_arguments/assignment.rs"]
mod assignment;
#[allow(dead_code)]
mod call_graph;
mod general_input;
#[allow(dead_code)]
mod host;
#[path = "general_field_arguments/nested.rs"]
mod nested;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::project;
use lang_frontend::{
    diagnostic::DiagnosticDetail, ownership_checking::kernel_projection::project_function,
};
use lang_frontend_kernel::Failure;

const PRE: &str = "class Res(val id: Int) { fun peek(inout o: Res) {} }\n\
class Holder(var left: Res, var right: Res, val fixed: Res, var n: Int)\n\
class Node(var inner: Holder, var other: Res)\n\
value class VR(var a: Res, var b: Res)\n\
fun ivr(inout a: Res, own p: VR) {}\n\
fun visit(borrow seen: Res, inout target: Res) {}\n\
fun both(inout a: Res, inout b: Res) {}\n\
fun pk(inout a: Res, own h: Holder) {}\n\
fun pp(own h: Holder, inout a: Res) {}\n\
fun hold(inout a: Res, h: Holder) {}\n\
fun sh(a: Res, b: Res) {}\n\
fun ownin(own a: Int, inout b: Int) {}\n\
fun inown(inout a: Int, own b: Int) {}\n\
fun valin(a: Int, inout b: Int) {}\n";

const H: &str = "var h = Holder(Res(1), Res(2), Res(3), 0);";

fn source(function: &str) -> String {
    format!("{PRE}{}\n", function.replace("$H", H))
}

fn judged(function: &str) -> Option<(&'static str, usize)> {
    let source = source(function);
    let base = source.rfind("fun f").expect("测试函数");
    let projection = project(&source, "f").unwrap_or_else(|e| panic!("{function}: {e}"));
    assert!(projection.tracked > 0, "{function}");
    match projection.check() {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => Some((code, span.start - base)),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn distinct_fields_do_not_overlap_and_a_field_overlaps_itself_and_its_root() {
    for (function, expected) in [
        ("fun f() { $H visit(h.left, &h.right) }", None),
        (
            "fun f() { var n = Node(Holder(Res(1), Res(2), Res(3), 0), Res(4)); visit(n.inner.left, &n.other) }",
            None,
        ),
        ("fun f() { $H both(&h.left, &h.right) }", None),
        ("fun f() { $H sh(h.left, h.left) }", None),
        ("fun f(inout h: Holder) { visit(h.left, &h.right) }", None),
        // 命名实参按源码次序求值。
        ("fun f() { $H both(b = &h.left, a = &h.right) }", None),
        // 移动专属 value class 根。
        (
            "fun f() { var p = VR(Res(1), Res(2)); both(&p.a, &p.b) }",
            None,
        ),
        // Copyable 字段复制给 own 形参是瞬时读取，之后的独占借用不冲突。
        ("fun f() { $H ownin(h.n, &h.n) }", None),
        // L0135 `&`：同一字段先共享或独占、再独占。
        (
            "fun f() { $H visit(h.left, &h.left) }",
            Some(("LOAN_CONFLICT", 67)),
        ),
        (
            "fun f() { $H both(&h.left, &h.left) }",
            Some(("LOAN_CONFLICT", 67)),
        ),
        (
            "fun f() { $H valin(h.n, &h.n) }",
            Some(("LOAN_CONFLICT", 64)),
        ),
        (
            "fun f(inout h: Holder) { visit(h.right, &h.right) }",
            Some(("LOAN_CONFLICT", 40)),
        ),
        // L0135 `h`：字段独占之后交付或共享整根。
        (
            "fun f() { $H pk(&h.right, h) }",
            Some(("LOAN_CONFLICT", 66)),
        ),
        (
            "fun f() { $H hold(&h.right, h) }",
            Some(("LOAN_CONFLICT", 68)),
        ),
        (
            "fun f() { $H both(b = &h.left, a = &h.left) }",
            Some(("LOAN_CONFLICT", 75)),
        ),
        (
            "fun f() { var p = VR(Res(1), Res(2)); ivr(&p.a, p) }",
            Some(("LOAN_CONFLICT", 48)),
        ),
        // L0131 `left`：根已移出时字段共享借用不可用。
        (
            "fun f() { $H val g = h; visit(h.left, &h.right) }",
            Some(("LOAN_UNAVAILABLE", 72)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn an_unavailable_root_under_an_exclusive_field_is_reported_at_the_field_name() {
    // 前端先在实参名称处判定可用性（L0131 放在字段名 `right` @62、`left` @72），再在 `&` 处判定
    // 可变性与冲突；投影在实参求值处放置可用性检查点（SPEC-0976）。
    for (function, expected) in [
        (
            "fun f() { $H pp(h, &h.right) }",
            Some(("LOAN_UNAVAILABLE", 62)),
        ),
        (
            "fun f() { $H val g = h; both(&h.left, &h.right) }",
            Some(("LOAN_UNAVAILABLE", 72)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn field_receivers_and_reserved_roots_stay_out_of_scope() {
    for (function, reason) in [
        // 整根交付与失败的字段移出不同。后续嵌套求值不得重用待交付的根。
        (
            "fun take(own x: Holder, n: Int) {}\nfun read(x: Res): Int = x.id\nfun f(own h: Holder) { take(h, read(h.left)) }",
            "general: operand touches a root reserved by the same call",
        ),
        // 前端接受：字段 receiver 仍折算为整根共享借用，与同根的字段独占同在一次调用中
        // 会被误判为冲突，报告范围外。
        (
            "fun f() { $H h.left.peek(&h.right) }",
            "general: folded member and exclusive field on one root",
        ),
    ] {
        let error = project(&source(function), "f").err();
        assert_eq!(error.as_deref(), Some(reason), "{function}");
    }
}

/// SPEC-1073：与同一轮正式检查的首错及借用来源逐字节对照，避免后续拒绝掩盖首错。
#[test]
fn field_delivery_checks_earlier_arguments_in_source_order() -> Result<(), String> {
    let declarations = "fun left(x: Res, own y: Res) {}\n\
        fun named(own y: Res, x: Res) {}\n\
        fun write(inout x: Res, own y: Res) {}\n\
        fun whole(x: Holder, own y: Res) {}\n\
        fun moveBoth(own x: Holder, own y: Res) {}\n\
        fun double(x: Res, own y: Res, own z: Res) {}\n\
        fun prior(x: Res, y: Res, own z: Res) {}\n\
        fun take(own x: Res) {}\n\
        fun gone(own x: Holder) {}\n\
        fun grouped(h: Holder, own x: Res, n: Int) {}\n\
        fun after(x: Res, own y: Res, n: Int) {}\n\
        fun read(x: Res): Int = x.id\n\
        fun edit(inout x: Res): Int = x.id\n\
        fun twice(own a: Int, b: Int) {}\n\
        fun nested(x: Res, n: Int) {}\n\
        fun watch(x: Holder, n: Int) {}\n\
        fun takeInt(own x: Res): Int = x.id\n\
        fun four(x: Res, own y: Res, own n: Int, k: Int) {}\n\
        fun three(x: Res, own a: Int, b: Int) {}\n\
        fun consume(own h: Holder): Int = 0\n\
        fun first(own h: Holder, own n: Int) {}\n\
        fun many(a: Res, b: Res, c: Res, own y: Res) {}";
    let overlap = Some(("L0135", "LOAN_CONFLICT"));
    let unavailable = Some(("L0131", "LOAN_UNAVAILABLE"));
    let moved = Some(("L0131", "MOVE_UNAVAILABLE"));
    let partial = Some(("L0132", "MOVE_COMPONENT"));
    let borrowed = Some(("L0133", "MOVE_BORROWED"));
    for (root, call, outcome) in [
        ("own ", "left(h.left, h.left)", overlap),
        ("own ", "named(x=(h.left), y=(h.left))", overlap),
        ("own ", "write(&h.left, h.left)", overlap),
        ("own ", "whole(h, h.left)", overlap),
        ("own ", "many(h.right, (h.left), h.left, h.left)", overlap),
        ("own ", "left(h.left, h.right)", partial),
        ("own ", "left(y=h.left, x=h.left)", partial),
        ("own ", "moveBoth(h, h.left)", moved),
        ("own ", "double(h.left, h.left, other.left)", overlap),
        (
            "own ",
            "take(moved); prior(moved, h.left, h.left)",
            unavailable,
        ),
        ("", "left(h.left, h.left)", borrowed),
        ("inout ", "left(h.left, h.left)", borrowed),
        ("own ", "whole((h), h.left)", overlap),
        ("own ", "gone(h); twice((h).n, read(h.left))", unavailable),
        ("own ", "first(h, (h).n)", moved),
        ("own ", "inown(&h.n, (h).n)", overlap),
        ("own ", "gone(h); whole((h), h.left)", unavailable),
        (
            "own ",
            "gone(h); grouped((h), h.left, read(h.left))",
            unavailable,
        ),
        (
            "own ",
            "gone(h); after(h.left, h.left, read(h.left))",
            unavailable,
        ),
        ("own ", "left((h).left, ((h).left))", overlap),
        ("own ", "left((h).left, (h).right)", partial),
        ("own ", "after(h.left, h.right, read(h.left))", partial),
        ("own ", "after(h.left, h.left, read(h.left))", overlap),
        ("own ", "after(h.left, h.right, edit(&h.left))", partial),
        ("own ", "after(h.left, h.left, edit(&h.right))", overlap),
        ("own ", "after(h.left, other.right, edit(&h.left))", partial),
        // 实际借用继续保留，只有先行完成的瞬时复制不再占用整根。
        ("own ", "nested(h.left, edit(&h.left))", overlap),
        ("own ", "nested(h.left, edit(&h.right))", None),
        ("own ", "twice((h).n, read(h.left))", None),
        ("own ", "twice((h).n, consume(h))", None),
        ("own ", "three(h.left, (h).n, read(h.left))", None),
        ("own ", "three(h.left, (h).n, consume(h))", overlap),
        (
            "own ",
            "four(h.left, h.right, (h).n, read(h.left))",
            partial,
        ),
        ("own ", "four(h.left, h.left, (h).n, read(h.left))", overlap),
        // 嵌套交付仍先查根权限，括号不改变字段身份。
        ("", "watch((h), takeInt(h.left))", borrowed),
        ("inout ", "nested((h).left, takeInt((h).left))", borrowed),
        ("own ", "watch((h), takeInt(h.left))", overlap),
        ("own ", "nested((h).left, takeInt((h).left))", overlap),
        ("own ", "nested((h).left, takeInt((h).right))", partial),
    ] {
        let source = format!(
            "{PRE}{declarations}\nfun f({root}h: Holder, own other: Holder, own moved: Res) {{ {call} }}"
        );
        check_first(&source, call, outcome)?;
    }
    Ok(())
}

#[test]
fn held_fields_use_the_root_capability_and_preserve_siblings() -> Result<(), String> {
    for (root, binding, expression, code) in [
        (
            "",
            "h.left",
            "take(h.left); read(v)",
            ("L0133", "MOVE_BORROWED"),
        ),
        (
            "inout ",
            "h.left",
            "val z = (h).left; read(v)",
            ("L0133", "MOVE_BORROWED"),
        ),
        (
            "own ",
            "h.left",
            "take(h.left); read(v)",
            ("L0135", "LOAN_CONFLICT"),
        ),
        (
            "own ",
            "h.right",
            "take((h).left); read(v)",
            ("L0132", "MOVE_COMPONENT"),
        ),
        (
            "own ",
            "(h).right",
            "borrow val u = v; take(h.left); read(u)",
            ("L0132", "MOVE_COMPONENT"),
        ),
        (
            "own ",
            "h.left",
            "read(v); take(h.left)",
            ("L0132", "MOVE_COMPONENT"),
        ),
    ] {
        let source = format!(
            "{PRE}fun take(own x: Res) {{}}\nfun read(x: Res): Int = x.id\n\
             fun f({root}h: Holder) {{ borrow val v = {binding}; {expression} }}"
        );
        check_first(&source, expression, Some(code))?;
    }
    Ok(())
}

#[test]
fn a_shared_field_chain_reserves_its_prefix_but_not_siblings() -> Result<(), String> {
    let overlap = Some(("L0135", "LOAN_CONFLICT"));
    let partial = Some(("L0132", "MOVE_COMPONENT"));
    let borrowed = Some(("L0133", "MOVE_BORROWED"));
    for (root, call, outcome) in [
        ("own ", "see(h.left.id, h.left)", overlap),
        ("own ", "see(((h).left.id), h.right)", partial),
        ("own ", "see(y = h.left, n = h.left.id)", partial),
        (
            "own ",
            "three(x = h.left, n = h.right.id, y = h.left)",
            overlap,
        ),
        (
            "own ",
            "gone(h); see(h.left.id, h.left)",
            Some(("L0131", "LOAN_UNAVAILABLE")),
        ),
        ("inout ", "see(h.left.id, h.left)", borrowed),
        ("own ", "use(h.left.id, take(h.left))", overlap),
        ("own ", "use(h.left.id, take(h.right))", partial),
        ("own ", "use(h.left.id, edit(&h.left))", overlap),
        ("own ", "use(h.left.id, edit(&h.right))", None),
        (
            "own ",
            "var a = h; use(a.left.id, if (true) { a = other; 1 } else 2)",
            overlap,
        ),
        (
            "own ",
            "var a = h; use(a.left.id, if (true) { a = Holder(Res(0), Res(1), Res(2), 0); 1 } else 2)",
            overlap,
        ),
    ] {
        let source = format!(
            "{PRE}fun see(n: Int, own y: Res) {{}}\n\
             fun three(x: Res, own y: Res, n: Int) {{}}\n\
             fun gone(own h: Holder) {{}}\n\
             fun take(own x: Res): Int = x.id\n\
             fun edit(inout x: Res): Int = x.id\n\
             fun use(n: Int, m: Int) {{}}\n\
             fun f({root}h: Holder, own other: Holder) {{ {call} }}"
        );
        check_first(&source, call, outcome)?;
    }
    Ok(())
}

#[test]
fn deeper_holds_distinguish_siblings_from_prefixes() -> Result<(), String> {
    let conflict = Some(("L0135", "LOAN_CONFLICT"));
    let sibling = Some(("L0132", "MOVE_COMPONENT"));
    for (call, outcome) in [
        (
            "borrow val v = w.inner.left; take(w.inner.right); read(v)",
            sibling,
        ),
        (
            "borrow val v = w.inner.left; take(w.inner.left); read(v)",
            conflict,
        ),
        (
            "borrow val v = w.inner.left; borrow val u = v; take(w.inner.right); read(u)",
            sibling,
        ),
        (
            "borrow val v = w.inner.left; borrow val u = w.inner.right; take(w.inner.right); read(v); read(u)",
            conflict,
        ),
        ("pair(w.inner.left, w.inner.left)", conflict),
        ("pair(w.inner.left, w.inner.right)", sibling),
        ("pair(x = (w.inner).left, y = ((w).inner.left))", conflict),
        ("pair(y = w.inner.left, x = w.inner.left)", sibling),
        ("pair(pick(w.inner.left), w.inner.left)", conflict),
        ("pair(pick(w.inner.left), w.inner.right)", sibling),
        (
            "bothDeep(w.inner.right, w.inner.left, w.inner.left)",
            conflict,
        ),
        ("checkParent(&w.inner, w.inner.left)", conflict),
        ("checkSibling(&w.other, w.inner.left)", sibling),
        ("readRoot(w, w.inner.left)", conflict),
        (
            "moveRoot(w, w.inner.left)",
            Some(("L0131", "MOVE_UNAVAILABLE")),
        ),
        (
            "consume(w); borrow val v = ((w).inner).right; read(v)",
            Some(("L0131", "LOAN_UNAVAILABLE")),
        ),
        (
            "consume(w); copy(w.inner.left.id, w.inner.right)",
            Some(("L0131", "LOAN_UNAVAILABLE")),
        ),
        (
            "consume(w); pair(pick(w.inner.left), w.inner.right)",
            Some(("L0131", "LOAN_UNAVAILABLE")),
        ),
        ("copy(w.inner.left.id, w.inner.left)", sibling),
        (
            "borrow val v = pick(w.inner.left); take(w.inner.right); read(v)",
            sibling,
        ),
        (
            "borrow val v = w.inner; borrow val r = v.left; take(w.inner.right); read(r)",
            conflict,
        ),
        (
            "borrow val v = w.inner.right; pair(w.inner.left, w.inner.left); read(v)",
            conflict,
        ),
        (
            "borrow val v = w.inner.left; pair(w.inner.left, w.inner.left); read(v)",
            conflict,
        ),
        (
            "borrow val v = w.inner.right; pair(w.inner.right, w.inner.left); read(v)",
            sibling,
        ),
        (
            "useBorrow(pick(w.inner.left), take(w.inner.right))",
            sibling,
        ),
        (
            "useBorrow(pick(w.inner.left), take(w.inner.left))",
            conflict,
        ),
        ("use(w.inner.left.id, take(w.inner.right))", sibling),
        ("use(((w).inner.left).id, take(w.inner.left))", conflict),
        ("use(w.inner.left.id, takeHolder(w.inner))", conflict),
        ("use(w.inner.left.id, take(w.other))", sibling),
    ] {
        let source = format!(
            "{PRE}fun take(own x: Res): Int = x.id\n\
             fun takeHolder(own x: Holder): Int = 1\n\
             fun read(x: Res): Int = x.id\n\
             fun pair(x: Res, own y: Res) {{}}\n\
             fun pick(x: Res): borrow Res from x = x\n\
             fun bothDeep(x: Res, z: Res, own y: Res) {{}}\n\
             fun checkParent(inout x: Holder, own y: Res) {{}}\n\
             fun checkSibling(inout x: Res, own y: Res) {{}}\n\
             fun readRoot(x: Node, own y: Res) {{}}\n\
             fun moveRoot(own x: Node, own y: Res) {{}}\n\
             fun consume(own w: Node) {{}}\n\
             fun copy(own n: Int, own x: Res) {{}}\n\
             fun useBorrow(x: Res, n: Int) {{}}\n\
             fun use(n: Int, m: Int) {{}}\n\
             fun f(own w: Node) {{ {call} }}"
        );
        check_first(&source, call, outcome)?;
    }
    Ok(())
}

#[test]
fn a_held_field_allows_the_rhs_to_fail_before_replacing_its_root() -> Result<(), String> {
    for (body, outcome) in [
        (
            "consume(other); borrow val v = a.inner.left; a = other; read(v)",
            ("L0131", "MOVE_UNAVAILABLE"),
        ),
        (
            "borrow val v = a.inner.left; a = other; read(v)",
            ("L0135", "LOAN_CONFLICT"),
        ),
        (
            "borrow val v = a.inner.left; a = a; read(v)",
            ("L0135", "LOAN_CONFLICT"),
        ),
        (
            "borrow val v = a.inner.left; borrow val b = other.inner.left; a = other; read(v); read(b)",
            ("L0135", "LOAN_CONFLICT"),
        ),
        (
            "borrow val v = a.inner.left; a = wrapper.first; read(v)",
            ("L0132", "MOVE_COMPONENT"),
        ),
        (
            "borrow val v = a.inner.left; borrow val b = other; a = b; read(v)",
            ("L0133", "MOVE_BORROWED"),
        ),
    ] {
        let source = format!(
            "{PRE}class Wrapper(var first: Node)\n\
             fun consume(own w: Node) {{}}\n\
             fun read(x: Res): Int = x.id\n\
             fun f(own w: Node, own other: Node, own wrapper: Wrapper) {{ var a = w; {body} }}"
        );
        check_first(&source, body, Some(outcome))?;
    }
    // 嵌套调用失败时写入目标的更早区间不能盖住右值，现有整根替换无法证明此类首错。
    let complex = source(
        "fun use(n: Int, m: Int) {}\nfun create(own x: Node): Node = x\n\
         fun f(own w: Node) { var a = w; use(a.inner.left.id, if (true) { a = create(a); 1 } else 2) }",
    );
    assert_eq!(
        project(&complex, "f").err().as_deref(),
        Some("general: operand touches a root reserved by the same call"),
    );
    Ok(())
}

#[test]
fn iteration_sources_preserve_field_paths_and_leaf_read_positions() -> Result<(), String> {
    for (body, expected) in [
        (
            "consume(w); for (n in ((w).inner).items) { seen(n) }",
            ("L0131", "LOAN_UNAVAILABLE"),
        ),
        (
            "for (n in w.inner.items) { taken(w.inner.items) }",
            ("L0135", "LOAN_CONFLICT"),
        ),
        (
            "for (n in ((w.inner.items))) { taken(w.inner.items) }",
            ("L0135", "LOAN_CONFLICT"),
        ),
        (
            "for (n in ((w.inner.items))) { taken(w.inner.other) }",
            ("L0132", "MOVE_COMPONENT"),
        ),
        (
            "for (n in w.inner.items) { taken(w.inner.other) }",
            ("L0132", "MOVE_COMPONENT"),
        ),
    ] {
        let source = format!(
            "class H(val items: List<Int>, val other: List<Int>)\n\
             class Node(val inner: H)\n\
             fun consume(own w: Node) {{}}\n\
             fun taken(own x: List<Int>) {{}}\n\
             fun seen(n: Int) {{}}\n\
             fun f(own w: Node) {{ {body} }}"
        );
        check_first(&source, body, Some(expected))?;
    }
    Ok(())
}

#[test]
fn copyable_fields_are_read_before_later_arguments_touch_the_root() -> Result<(), String> {
    let overlap = Some(("L0135", "LOAN_CONFLICT"));
    let unavailable = Some(("L0131", "LOAN_UNAVAILABLE"));
    let moved = Some(("L0131", "MOVE_UNAVAILABLE"));
    let declarations = "fun twice(own a: Int, b: Int) {}\n\
        fun again(own a: Int, own b: Int, c: Int) {}\n\
        fun watch(x: Res, own a: Int, b: Int) {}\n\
        fun first(own x: Holder, own n: Int) {}\n\
        fun read(x: Res): Int = x.id\n\
        fun edit(inout x: Int): Int = x\n\
        fun editRes(inout x: Res): Int = x.id\n\
        fun consume(own h: Holder): Int = 0\n";
    for field in ["(h).n", "h.n", "((h.n))"] {
        for (body, outcome) in [
            ("twice($field, consume(h))", None),
            ("twice($field, read(h.left))", None),
            ("twice($field, edit(&h.n)); read(h.left)", None),
            ("again($field, h.n, consume(h))", None),
            ("twice($field, consume(h)); read(h.left)", unavailable),
            ("consume(h); twice($field, read(h.left))", unavailable),
            ("twice(b = consume(h), a = $field)", moved),
            ("watch(h.left, $field, editRes(&h.right))", None),
            ("watch(h.left, $field, editRes(&h.left))", overlap),
            ("watch(h.left, $field, consume(h))", overlap),
            (
                "borrow val v = h.left; twice($field, consume(h)); read(v)",
                overlap,
            ),
            ("inown(&h.n, $field)", overlap),
            ("first(h, $field)", moved),
        ] {
            let call = body.replace("$field", field);
            let source = format!("{PRE}{declarations}fun f(own h: Holder) {{ {call} }}");
            check_first(&source, &call, outcome)?;
        }
    }
    Ok(())
}

#[test]
fn nullable_field_copies_borrow_the_wrapper_after_reading_the_source() -> Result<(), String> {
    let overlap = Some(("L0135", "LOAN_CONFLICT"));
    let unavailable = Some(("L0131", "LOAN_UNAVAILABLE"));
    let partial = Some(("L0132", "MOVE_COMPONENT"));
    let declarations = "class H(var n: Int)\n\
        class W(var h: H, var g: H, var n: Int, var maybe: Int?) {\n\
            inout fun optional(a: Int?) {}\n\
            inout fun loan(a: Int) {}\n\
        }\n\
        fun use(x: Int?, own y: Int, z: Int) {}\n\
        fun see(x: Int?, z: Int) {}\n\
        fun plain(x: Int, own y: Int, z: Int) {}\n\
        fun consume(own w: W): Int = 0\n\
        fun take(own w: W, x: Int?) {}\n\
        fun before(inout x: H, n: Int?) {}\n\
        fun same(inout x: Int, n: Int?) {}\n\
        fun later(x: Int?, inout h: H) {}\n\
        fun after(x: Int?, own h: H) {}\n\
        fun afterW(x: Int?, own h: W) {}\n\
        fun mixed(inout a: H, x: Int?, own h: H) {}\n\
        fun watch(a: Int?, b: Int, own w: W) {}\n\
        fun echo(x: Int): borrow Int from x = x\n\
        fun edit(inout h: H): Int = h.n\n\
        fun mutate(inout n: Int): Int = n\n";
    for (body, expected) in [
        ("use(w.h.n, w.n, consume(w))", None),
        ("use(w.n, w.n, consume(w))", None),
        ("see(((w).h).n, consume(w))", None),
        ("see(w.h.n, edit(&w.h))", None),
        ("see(w.n, mutate(&w.n))", None),
        ("after(w.h.n, w.h)", partial),
        ("afterW((w.h.n), w)", None),
        ("later(w.h.n, &w.h)", None),
        ("w.optional(w.h.n)", None),
        ("w.optional(w.n)", None),
        // 同为 Borrow 形参，只有发生转换才借临时包装。原字段已可空时仍借原字段。
        ("w.optional(w.maybe)", overlap),
        ("w.loan(w.n)", overlap),
        ("plain(w.h.n, w.n, consume(w))", overlap),
        ("use(w.maybe, w.n, consume(w))", overlap),
        ("watch(w.h.n, w.g.n, w)", overlap),
        ("afterW(echo(w.h.n), w)", None),
        // 复制前已经交付或独占不能忽略，诊断指向真正读取的末级名称。
        ("consume(w); see(w.h.n, consume(w))", unavailable),
        ("take(w, w.n)", unavailable),
        ("afterW(h = w, x = w.h.n)", unavailable),
        ("same(&w.n, (w.n))", overlap),
        ("before(&w.h, ((w.h).n))", overlap),
        ("before(&w.g, w.h.n)", None),
        ("mixed(&w.g, w.h.n, w.h)", partial),
    ] {
        let source = format!("{declarations}fun f(own w: W) {{ {body} }}");
        check_first(&source, body, expected)?;
    }
    Ok(())
}

#[test]
fn copying_a_whole_value_does_not_keep_its_nullable_field_borrowed() -> Result<(), String> {
    let body = "var c = C(1); poke(&c); all(c, c.n, &c.n)";
    let source = format!(
        "value class C(var n: Int)\nfun poke(inout c: C) {{}}\n\
         fun all(own c: C, x: Int?, inout y: Int) {{}}\nfun f() {{ {body} }}"
    );
    check_first(&source, body, None)
}

#[test]
fn the_nested_handoff_is_the_move_source_after_a_field_copy() -> Result<(), String> {
    let source = source(
        "fun twice(own a: Int, b: Int) {}\nfun consume(own h: Holder): Int = 0\n\
         fun read(x: Res): Int = x.id\n\
         fun f(own h: Holder) { twice(h.n, consume(h)); read(h.left) }",
    );
    call_graph::with_source(&source, |unit| {
        let body = unit.function("f")?;
        let facts = body.facts();
        let projection = project_function(
            &source,
            facts.ast,
            facts.names,
            facts.typed,
            body.declaration(),
        )?;
        let prior = lang_frontend_kernel::ownership::unique_prior_move(projection.single()?);
        let owned = unit.observe()?;
        let first = &owned.diagnostics()[0];
        assert_eq!(first.code().to_string(), "L0131");
        let Some(DiagnosticDetail::Label(label)) = first.details().first() else {
            panic!("缺少移出来源：{first:?}");
        };
        assert_eq!(label.message(), "value was moved here");
        assert_eq!(prior, Ok(Some(host::bytes(label.span()))));
        Ok(())
    })
}

#[test]
fn copying_a_field_cannot_remove_an_earlier_exclusive_or_whole_handoff() {
    for call in [
        "edit(&h.n, h.n, read(h.left))",
        "take(h, h.n, read(h.left))",
    ] {
        let source = format!(
            "{PRE}fun edit(inout x: Int, own y: Int, n: Int) {{}}\n\
             fun take(own x: Holder, own y: Int, n: Int) {{}}\n\
             fun read(x: Res): Int = x.id\nfun f(own h: Holder) {{ {call} }}"
        );
        assert_eq!(
            project(&source, "f").err().as_deref(),
            Some("general: operand touches a root reserved by the same call"),
            "{call}",
        );
    }
}

#[test]
fn a_field_copy_does_not_end_the_method_receiver_reservation() -> Result<(), String> {
    for (body, outcome) in [
        ("c.step(c.n, read(c))", None),
        ("c.step(c.n, consume(c))", Some(("L0135", "LOAN_CONFLICT"))),
        (
            "c.step((c).n, edit(&c.n))",
            Some(("L0135", "LOAN_CONFLICT")),
        ),
    ] {
        let source = format!(
            "class Counter(var n: Int) {{ inout fun step(own x: Int, y: Int) {{}} }}\n\
             fun consume(own c: Counter): Int = c.n\n\
             fun edit(inout n: Int): Int = n\n\
             fun read(c: Counter): Int = c.n\n\
             fun f(own c: Counter) {{ {body} }}"
        );
        check_first(&source, body, outcome)?;
    }
    Ok(())
}

fn check_first(source: &str, call: &str, outcome: Option<(&str, &str)>) -> Result<(), String> {
    call_graph::with_source(source, |unit| {
        let body = unit.function("f")?;
        let facts = body.facts();
        let projection = project_function(
            source,
            facts.ast,
            facts.names,
            facts.typed,
            body.declaration(),
        )
        .map_err(|reason| format!("{call}: {reason}"))?;
        let verdict = projection.check();
        let owned = unit.observe()?;
        let Some((expected, kernel)) = outcome else {
            assert!(owned.diagnostics().is_empty(), "{call}");
            assert_eq!(verdict, Ok(()), "{call}");
            return Ok(());
        };
        let first = &owned.diagnostics()[0];
        assert_eq!(first.code().to_string(), expected, "{call}");
        let conflict = if expected == "L0135" {
            let Some(DiagnosticDetail::Label(label)) = first.details().first() else {
                panic!("缺少冲突来源：{first:?}");
            };
            assert_eq!(label.message(), "conflicting loan starts here");
            Some(host::bytes(label.span()))
        } else {
            None
        };
        let Err(Failure::Reject {
            code,
            span,
            conflict: prior,
            ..
        }) = verdict
        else {
            panic!("{call}: {verdict:?}");
        };
        assert_eq!(
            (code, span, prior),
            (kernel, host::bytes(first.primary_span()), conflict),
            "{call}"
        );
        Ok(())
    })
}

//! 容器元素字段的借用与写入（SPEC-1380、SPEC-1574）。前端与内核都以整个元素为访问范围；
//! 内核不能逐一对应的形状须明确报范围外，不能静默一致。
use super::*;

const PRE: &str = "class C(var name: String, var n: Int)
class P(val id: Int, var name: String, var n: Int, var c: C, val k: C, var ys: List<Int>)
class H(var xs: MutableList<P>, var k: Int)
value class W(var n: Int)
value class V(var n: Int, var v: W)
fun takeH(own h: H): Int = 0
fun poke(inout p: P): Int = 0
fun incr(inout n: Int): Int = 0
fun take(own xs: MutableList<P>): Int = 0
fun takeS(own s: String): Int = 0
fun len(s: String): Int = 0
fun size(xs: MutableList<P>): Int = 0
fun wipe(inout xs: MutableList<P>): Int = 0
fun two(a: String, b: Int) {}
fun hit(a: String, inout b: P) {}
fun tih(inout b: P, a: String) {}
fun tiw(inout b: Int, a: String) {}
";

fn source(function: &str) -> String {
    format!("{PRE}fun f({function}\n")
}

/// 双方都接受。
fn accepted(functions: &[&str]) {
    for function in functions {
        compare(&source(function), "f", false);
    }
}

/// 双方都拒绝，且首条诊断的错误码与主区间文本符合期望。
fn rejected(cases: &[(&str, &str, &str)]) {
    for &(function, code, text) in cases {
        let source = source(function);
        let owned = check(&source, "f", ShadowOutcome::Agree { rejected: true });
        let first = &owned.diagnostics()[0];
        let span = first.primary_span();
        assert_eq!(
            (
                first.code().to_string().as_str(),
                &source[span.start()..span.end()]
            ),
            (code, text),
            "{function}"
        );
    }
}

fn out_of_scope(functions: &[&str], reason: &str) {
    for function in functions {
        let expected = ShadowOutcome::OutOfScope {
            reason: reason.into(),
        };
        check(&source(function), "f", expected);
    }
}

#[test]
fn borrowed_fields_lend_the_whole_element() {
    accepted(&[
        "own xs: MutableList<P>) { len(xs[0].name); two(xs[0].name, xs[1].id); two(xs[0].name, size(xs)) }",
        "own xs: MutableList<P>) { \"${xs[0].name}\"; xs[0].ys.size; xs[0].c.name.clone(); take(xs) }",
        // 不同元素的独占借用可与字段借用并存。
        "own xs: MutableList<P>) { hit(xs[0].name, &xs[1]); tih(&xs[1], xs[0].name) }",
        "inout xs: MutableList<P>) { two(xs[0].name.clone(), wipe(&xs)) }",
    ]);
    rejected(&[
        (
            "own xs: MutableList<P>) { hit(xs[0].name, &xs[0]) }",
            "L0135",
            "&",
        ),
        (
            "own xs: MutableList<P>) { tih(&xs[0], xs[0].name) }",
            "L0135",
            "xs[0].name",
        ),
        (
            "own xs: MutableList<P>) { two(xs[0].name, take(xs)) }",
            "L0135",
            "xs",
        ),
        (
            "inout xs: MutableList<P>) { two(xs[0].name, wipe(&xs)) }",
            "L0135",
            "&",
        ),
        (
            "own xs: MutableList<P>) { take(xs); len(xs[0].name) }",
            "L0131",
            "xs",
        ),
        (
            "own xs: MutableList<P>) { take(xs); xs[0].name.clone() }",
            "L0131",
            "xs",
        ),
        (
            "own xs: MutableList<P>) { take(xs); \"${xs[0].name}\" }",
            "L0131",
            "xs",
        ),
    ]);
}

#[test]
fn the_left_operand_keeps_its_element_borrowed() {
    accepted(&[
        "own xs: MutableList<P>) { val a = xs[0].name == xs[1].name; val b = xs[0].name == \"${size(xs)}\"; take(xs) }",
        "own h: H) { val a = h.xs[0].name == \"${incr(&h.k)}\" }",
    ]);
    rejected(&[
        (
            "own xs: MutableList<P>) { val a = xs[0].name == \"${take(xs)}\" }",
            "L0135",
            "xs",
        ),
        (
            "inout xs: MutableList<P>) { val a = xs[0].name + \"${wipe(&xs)}\" }",
            "L0135",
            "&",
        ),
        (
            "own h: H) { val a = h.xs[0].name == \"${wipe(&h.xs)}\" }",
            "L0135",
            "&",
        ),
        (
            "own h: H) { val a = h.xs[0].name == \"${takeH(h)}\" }",
            "L0135",
            "h",
        ),
        (
            "own xs: MutableList<P>) { \"${xs[0].name}, ${size(xs)}, ${take(xs)}\" }",
            "L0135",
            "xs",
        ),
    ]);
}

#[test]
fn a_field_write_holds_the_element_while_the_value_is_evaluated() {
    accepted(&[
        "own xs: MutableList<P>, own s: String) { xs[0].n = 5; xs[0].n += size(xs); xs[0].name = s; take(xs) }",
        "own xs: MutableList<P>) { xs[0].c.n = 3; xs[0].k.n = 3; xs[size(xs)].c = C(\"q\", 1) }",
        "inout xs: MutableList<P>) { xs[0].name = xs[1].name.clone(); xs[wipe(&xs)].n += 1 }",
        "own xs: MutableList<V>) { xs[0].n = 1; xs[0].v.n = xs[0].n }",
        "own xs: MutableList<P>) { borrow val b = xs; b.size; xs[0].n = 1 }",
        "own xs: MutableList<P>) { var i = 0; while (i < 3) { xs[i].n = i; i = i + 1 } }",
    ]);
    rejected(&[
        // 右值移走或改动同一容器，即使元素本身随后不再读取。
        (
            "own xs: MutableList<P>) { xs[0].n = take(xs) }",
            "L0135",
            "xs",
        ),
        (
            "inout xs: MutableList<P>) { xs[0].n += wipe(&xs) }",
            "L0135",
            "&",
        ),
        (
            "own xs: MutableList<P>, c: Boolean) { xs[0].n = if (c) 1 else take(xs) }",
            "L0135",
            "xs",
        ),
        (
            "own xs: MutableList<P>) { take(xs); xs[0].n = 1 }",
            "L0131",
            "xs",
        ),
        (
            "own xs: MutableList<P>) { xs[take(xs)].n = 1 }",
            "L0131",
            "xs[take(xs)].n",
        ),
        (
            "own xs: MutableList<P>, own s: String) { xs[0].name = s; takeS(s) }",
            "L0131",
            "s",
        ),
        ("xs: MutableList<P>) { xs[0].n = 1 }", "L0134", "xs[0].n"),
        (
            "own xs: MutableList<P>) { for (x in xs) { xs[0].n = 1 } }",
            "L0135",
            "xs[0].n",
        ),
        (
            "own xs: MutableList<P>) { borrow val b = xs; xs[0].n = 1; b.size }",
            "L0135",
            "xs[0].n",
        ),
        (
            "own xs: MutableList<P>) { borrow val b = xs; b[0].n = 1 }",
            "L0135",
            "b[0].n",
        ),
    ]);
}

/// `&xs[0].n` 独占整个元素（SPEC-1574）：同一元素重叠，另一个常量下标的元素不重叠。
#[test]
fn an_exclusive_field_argument_lends_the_whole_element() {
    accepted(&[
        "inout xs: MutableList<P>) { incr(&xs[0].n) }",
        "own xs: MutableList<P>) { incr(&xs[0].c.n) }",
        "inout xs: MutableList<P>) { tiw(&xs[0].n, xs[1].name) }",
        "inout xs: MutableList<P>, i: Int) { incr(&xs[i].n) }",
    ]);
    rejected(&[
        (
            "inout xs: MutableList<P>) { tiw(&xs[0].n, xs[0].name) }",
            "L0135",
            "xs[0].name",
        ),
        (
            "inout xs: MutableList<P>, i: Int) { tiw(&xs[0].n, xs[i].name) }",
            "L0135",
            "xs[i].name",
        ),
        (
            "xs: MutableList<P>) { incr(&xs[0].n) }",
            "L0134",
            "&",
        ),
    ]);
}

#[test]
fn shapes_without_an_exact_projection_stay_out_of_scope() {
    // 前端按元素区分这些独占访问，隐藏借用只到容器。
    out_of_scope(
        &[
            "inout xs: MutableList<P>) { xs[0].n = poke(&xs[1]) }",
            "inout xs: MutableList<P>) { xs[0].n = poke(&xs[0]) }",
            "inout xs: MutableList<P>) { val a = xs[0].name == \"${poke(&xs[1])}\" }",
        ],
        "general: exclusive element access under an element field borrow",
    );
    // 诊断位置随借用字段的消费者而变。
    out_of_scope(
        &[
            "own xs: MutableList<P>) { \"${xs[take(xs)].name}\" }",
            "own xs: MutableList<P>) { xs[take(xs)].ys.size }",
        ],
        "general: move-only element field behind an index effect or closure",
    );
    out_of_scope(
        &[
            "own h: H) { h.xs[0].n = 1 }",
            "own xs: MutableList<MutableList<P>>) { xs[0][1].n = 1 }",
        ],
        "general: element field write without a direct container name",
    );
    out_of_scope(
        &["own xs: List<P>) { xs[0].n = 1 }"],
        "general: field write into a read-only container",
    );
    out_of_scope(
        &["own xs: MutableList<P>, c: Boolean) { xs[0].n = if (c) return else 2 }"],
        "general: element field write with a diverging operand",
    );
    out_of_scope(
        &["own xs: MutableList<P>) { borrow val b = xs; val a = b[0].name == \"${take(xs)}\" }"],
        "general: element field operand without a tracked root",
    );
    // 元素之内再嵌套的元素，以及只读字段的独占借用（SPEC-1574）。
    out_of_scope(
        &["own xs: MutableList<H>) { xs[0].xs[0].n = 1 }"],
        "general: element field write without a direct container name",
    );
    out_of_scope(
        &["own xs: MutableList<H>, own p: P) { xs[0].xs[0] = p }"],
        "general: element assignment without a tracked root name",
    );
    out_of_scope(
        &["own xs: MutableList<P>) { incr(&xs[0].id) }"],
        "general: exclusive borrow of a read-only element field",
    );
    // 移出元素字段（前端 L0136）。
    out_of_scope(
        &["own xs: MutableList<P>) { takeS(xs[0].name) }"],
        "general: moves a component of a value",
    );
}

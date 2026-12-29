//! Guide 12：下标读取先求值接收者，再求值下标；下标不能改写已求值的投影接收者。
#[allow(dead_code)] // 只用其中的两入口检查
#[path = "ownership_map/unit_contract.rs"]
mod unit_contract;
use unit_contract::check_each;

const PRELUDE: &str = r#"class H(var xs: MutableList<Int>, var ys: MutableList<Int>, var g: MutableList<MutableList<Int>>, var n: Int) {
    inout fun wipe(): Int { this.g.clear(); return 0 }
    borrow fun first(): Int { return 0 }
    METHOD
}
class S(var names: MutableList<String>)
enum class E { A(xs: MutableList<Int>), Z }
fun wipeAll(inout g: MutableList<MutableList<Int>>): Int { g.clear(); return 0 }
fun empty(inout xs: MutableList<Int>): Int { xs.clear(); return 0 }
fun wipeH(inout hs: MutableList<H>): Int { hs.clear(); return 0 }
fun reset(inout n: Int): Int { n = 0; return 0 }
fun take(own h: H): Int { return 0 }
fun make(): H { return H(mutableListOf(1, 2), mutableListOf(0), mutableListOf(mutableListOf(1), mutableListOf(0)), 0) }
"#;

fn codes(method: &str, body: &str) -> Vec<String> {
    let text = format!(
        "{}fun run(b: Boolean): Int {{\n    var h = make()\n    var hs = mutableListOf(make())\n    var g = mutableListOf(mutableListOf(1), mutableListOf(0))\n    var xs = mutableListOf(1, 2)\n    var s = S(mutableListOf(\"a\"))\n    {body}\n    return 0\n}}",
        PRELUDE.replace("METHOD", method)
    );
    let mut found = Vec::new();
    check_each(&text, |_, _, _, unit| {
        found = unit
            .diagnostics()
            .iter()
            .map(|error| error.code().to_string())
            .collect();
        if !found.is_empty() {
            assert!(unit.drops().is_empty(), "{body}{method}");
        }
    });
    found
}

#[test]
fn an_index_cannot_write_the_projected_receiver_it_is_applied_to() {
    for body in [
        "val v = g[0][wipeAll(&g)]",
        "val v = g[0][if (b) { g.clear(); 0 } else { 0 }]",
        "val v = g[0][if (b) { g = mutableListOf(mutableListOf(3)); 0 } else { 0 }]",
        "val v = g[0][if (b) { g.add(mutableListOf(3)); 0 } else { 0 }]",
        "val v = g[0][if (b) { g[0].clear(); 0 } else { 0 }]",
        "val v = (g[0])[wipeAll(&g)]",
        "val v = h.g[0][h.wipe()]",
        "val v = h.xs[empty(&h.xs)]",
        "val v = h.xs[if (b) { h.xs.clear(); 0 } else { 0 }]",
        "val v = h.xs[if (b) { h = make(); 0 } else { 0 }]",
        "val v = hs[0].xs[wipeH(&hs)]",
        "val v = hs[0].xs[if (b) { hs = mutableListOf(make()); 0 } else { 0 }]",
        "for (n in h.g[if (b) { h.g.clear(); 0 } else { 0 }]) { println(\"x\") }",
        "println(\"x\" + s.names[if (b) { s.names.clear(); 0 } else { 0 }])",
        "val v = h.xs[xs[empty(&h.xs)]]",
        "while (b) { val v = h.xs[if (b) { h.xs.clear(); 0 } else { break }] }",
        "var e = E.A(mutableListOf(1))\n    when (e) { is E.A -> println(\"${e.xs[if (b) { e = E.Z; 0 } else { 0 }]}\"); else -> println(\"z\") }",
    ] {
        assert_eq!(codes("", body), ["L0135"], "{body}");
    }
    for index in [
        "this.wipe()",
        "wipeAll(&this.g)",
        "if (this.n == 0) { this.g.clear(); 0 } else { 0 }",
    ] {
        let method = format!("inout fun read(): Int {{ return this.g[0][{index}] }}");
        assert_eq!(codes(&method, ""), ["L0135"], "{index}");
    }
}

#[test]
fn an_index_may_read_the_receiver_or_write_something_else() {
    for body in [
        "val v = xs[xs.size - 1]",
        "val v = g[0][g[0].size - 1] + g[0][g.size - 2] + g[0][g[1][0]]",
        "val v = h.xs[h.n] + h.xs[h.xs.size - 1] + h.xs[h.first()] + h.xs[h.xs[0]]",
        "val v = hs[0].xs[hs[0].xs[0]] + hs[0].xs[hs.size - 1]",
        "val v = g[0][empty(&xs)] + hs[0].xs[empty(&xs)]",
        "val v = h.xs[empty(&h.ys)] + h.g[0][empty(&h.xs)] + h.g[0][reset(&h.n)]",
        "val v = h.xs[if (b) { h.ys.clear(); h.n = 0; 0 } else { 0 }]",
        "val v = g[0][empty(&g[1])]",
        // 局部容器在下标完成后才取得元素地址，越界检查看到的是改写后的长度。
        "val v = xs[empty(&xs)]",
        "val v = xs[if (b) { xs = mutableListOf(9); 0 } else { 0 }]",
        // 两次读取之间的改写不受影响。
        "val v = h.xs[0]\n    h.xs.clear()\n    val w = h.xs[h.n]",
    ] {
        assert_eq!(codes("", body), [] as [&str; 0], "{body}");
    }
    let method = "inout fun read(): Int { return this.g[0][this.g[0].size - 1] + this.xs[empty(&this.ys)] + this.xs[this.first()] }";
    assert_eq!(codes(method, ""), [] as [&str; 0]);
}

/// 改写之后离开的路径不再使用元素地址。
#[test]
fn a_write_on_a_path_that_leaves_the_read_is_allowed() {
    for body in [
        "val v = h.xs[if (b) { h.xs.clear(); return h.xs.size } else { 0 }]",
        "val v = h.xs[if (b) { return take(h) } else { 0 }]",
        "val v = g[0][if (b) { g = mutableListOf(); return 1 } else { 0 }]",
        "while (b) { val v = h.xs[if (b) { h.xs.clear(); break } else { 0 }] }\n    val w = h.xs[0]",
    ] {
        assert_eq!(codes("", body), [] as [&str; 0], "{body}");
    }
}

/// Guide 12 的替换顺序在右值之后才形成元素 place，下标可以改写同一容器。
#[test]
fn element_replacement_keeps_its_own_order() {
    for body in [
        "xs[empty(&xs)] = 3",
        "h.xs[empty(&h.xs)] = 3",
        "h.xs[if (b) { h.xs.add(1); 0 } else { 0 }] = 4",
    ] {
        assert_eq!(codes("", body), [] as [&str; 0], "{body}");
    }
}

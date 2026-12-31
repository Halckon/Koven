//! SPEC-1574：容器元素之内的容器与对象按整个最外层元素登记借用；place 模型不表示下标之后的字段。
#[allow(dead_code)] // 只用其中的两入口检查
#[path = "ownership_map/unit_contract.rs"]
mod unit_contract;
use unit_contract::check_each;

const PRELUDE: &str = r#"class R(var n: Int) {
    inout fun hit(x: Int): Unit { n += x }
    fun show(): Int { return n }
}
class P(var xs: MutableList<Int>, var r: R, var rs: MutableList<R>, var n: Int, var xss: MutableList<MutableList<Int>>, var m: MutableMap<String, Int>, var ro: List<R>, val fixed: MutableList<Int>)
class H(var ps: MutableList<P>, var k: Int)
fun p(): P { return P(mutableListOf(1, 2), R(1), mutableListOf(R(2)), 1, mutableListOf(mutableListOf(1)), mutableMapOf<String, Int>(), listOf(R(3)), mutableListOf(4)) }
fun inc(inout x: Int): Unit { x += 1 }
fun incR(inout x: R): Unit { x.n += 1 }
fun push(inout x: MutableList<Int>, v: Int): Unit { x.add(v) }
fun two(inout a: MutableList<Int>, inout b: MutableList<Int>): Unit { a.add(b.size) }
fun peek(r: R): Int { return r.n }
fun wipe(inout ps: MutableList<P>): Int { ps.clear(); return 0 }
fun eat(own r: R): Unit { }
"#;

/// 在 `ps` 为局部、字段、`inout` 形参与当前接收者的字段时各检查一次，返回四处共同的诊断码。
fn codes(body: &str) -> Vec<String> {
    let local = "var i = 1; ";
    let programs = [
        format!("fun run(b: Boolean): Unit {{ var ps = mutableListOf(p(), p()); {local}{body} }}"),
        format!(
            "fun run(b: Boolean): Unit {{ var h = H(mutableListOf(p(), p()), 1); {local}{} }}",
            body.replace("ps", "h.ps")
        ),
        format!("fun run(b: Boolean, inout ps: MutableList<P>): Unit {{ {local}{body} }}"),
        format!(
            "class T(var ps: MutableList<P>) {{ inout fun run(b: Boolean): Unit {{ {local}{} }} }}",
            body.replace("ps", "this.ps")
        ),
    ];
    let mut shared: Option<Vec<String>> = None;
    for program in programs {
        check_each(&format!("{PRELUDE}{program}"), |_, _, _, unit| {
            assert!(unit.deferred().is_empty(), "{program}");
            let found: Vec<_> = unit
                .diagnostics()
                .iter()
                .map(|error| error.code().to_string())
                .collect();
            if let Some(shared) = &shared {
                assert_eq!(&found, shared, "{program}");
            }
            shared = Some(found);
        });
    }
    shared.expect("checked programs")
}

#[test]
fn places_inside_an_element_can_be_written_lent_and_iterated() {
    for body in [
        "ps[1].xs.add(3)",
        "ps[1].xs.add(ps[0].n)",
        // 按值形参先得到独立的副本，不与接收者重叠。
        "ps[1].xs.add(ps[1].n)",
        "ps[i].xs.removeAt(0)",
        "ps[1].xs.swap(0, 1)",
        "ps[1].r.hit(3)",
        "ps[1].r.hit(ps[0].n)",
        "ps[1].rs[0].hit(3)",
        "ps[1].xs[0] = ps[1].xs[1]",
        "ps[1].xs[0] += ps[1].n",
        "ps[1].rs[0].n = 5",
        "ps[1].rs[0] = R(5)",
        "ps[1].xss[0][0] = 5",
        "ps[1].m[\"b\"] = 3",
        "ps[1].fixed[0] = 3",
        "inc(&ps[1].n)",
        "incR(&ps[1].r)",
        "inc(&ps[1].r.n)",
        "push(&ps[1].xs, 3)",
        "inc(&ps[1].xs[0])",
        "incR(&ps[1].rs[0])",
        "two(&ps[0].xs, &ps[1].xs)",
        "for (x in ps[0].xss[0]) { ps[1].xs.add(x); ps[1].r.hit(x); inc(&ps[1].n) }",
        "println(\"${peek(ps[1].rs[0])} ${ps[1].rs[0].show()} ${ps[1].rs[0].n} ${ps[1].xss[0].size}\")",
        // `container[i] = value` 的下标与右值可以改写 `container`（Guide 12）。
        "ps[1].xs[0] = if (b) { ps[1].xs.add(3); 1 } else { 2 }",
        "ps[1].xs[0] = if (b) { ps.clear(); return } else { 2 }",
    ] {
        assert_eq!(codes(body), Vec::<String>::new(), "{body}");
    }
}

/// 求值下标、实参与右值期间改写外层容器，会使已求值的元素失效。
#[test]
fn the_outer_container_cannot_change_while_an_inner_place_is_formed() {
    for body in [
        "ps[1].xs.add(if (b) { ps.add(p()); 1 } else { 2 })",
        "ps[1].xs.add(wipe(&ps))",
        "ps[1].r.hit(if (b) { ps.clear(); 1 } else { 2 })",
        "ps[1].xs.insertAt(wipe(&ps), 1)",
        "ps[1].xs[0] = if (b) { ps.add(p()); 1 } else { 2 }",
        "ps[1].xs[0] = wipe(&ps)",
        "ps[1].xs[wipe(&ps)] = 1",
        "ps[1].xs[0] += wipe(&ps)",
        "ps[1].xs[wipe(&ps)] += 1",
        "ps[1].xss[0][0] = wipe(&ps)",
        "ps[1].rs[0].n = wipe(&ps)",
        "ps[1].rs[wipe(&ps)].n = 1",
        "ps[1].m[\"a\"] = wipe(&ps)",
        "val v = ps[1].rs[wipe(&ps)].n",
        "for (x in ps[0].xss[wipe(&ps)]) { }",
        "for (x in ps[0].xss[0]) { ps.clear() }",
    ] {
        assert_eq!(codes(body), ["L0135"], "{body}");
    }
}

/// 借用按整个元素登记：同一元素的其他字段、下标未知的元素都算重叠。
#[test]
fn accesses_to_the_same_element_overlap() {
    for body in [
        "ps[1].r.hit(ps[1].n)",
        "two(&ps[0].xs, &ps[0].xss[0])",
        "push(&ps[1].xs, ps[1].n)",
        "push(&ps[1].xs, ps[i].n)",
        "for (x in ps[0].xss[0]) { ps[0].xs.add(x) }",
        "for (x in ps[0].xss[0]) { ps[i].r.hit(x) }",
    ] {
        assert_eq!(codes(body), ["L0135"], "{body}");
    }
}

/// `List` 的元素、`val` 字段与共享根都不能独占；元素之内的 MoveOnly 值不能移出。
#[test]
fn read_only_layers_and_moves_are_rejected() {
    for body in [
        "ps[1].ro[0].n = 1",
        "ps[1].ro[0].hit(1)",
        "inc(&ps[1].ro[0].n)",
        "ps[1].fixed.add(1)",
        "push(&ps[1].fixed, 1)",
    ] {
        assert_eq!(codes(body), ["L0134"], "{body}");
    }
    for body in ["eat(ps[1].r)", "eat(ps[1].rs[0])", "val q = ps[1].rs[0]"] {
        assert_eq!(codes(body), ["L0136"], "{body}");
    }
    for write in [
        "ps[1].xs.add(1)",
        "ps[1].xs[0] = 1",
        "ps[1].xs[0] += 1",
        "ps[1].r.hit(1)",
        "ps[1].rs[0].n = 1",
        "ps[1].xss[0][0] = 1",
        "ps[1].m[\"a\"] = 1",
        "inc(&ps[1].n)",
    ] {
        for program in [
            format!("fun run(ps: MutableList<P>): Unit {{ {write} }}"),
            format!("fun run(own ps: List<P>): Unit {{ {write} }}"),
            format!("class T(var ps: MutableList<P>) {{ fun run(): Unit {{ {write} }} }}"),
        ] {
            check_each(&format!("{PRELUDE}{program}"), |_, _, _, unit| {
                let found: Vec<_> = unit
                    .diagnostics()
                    .iter()
                    .map(|error| error.code().to_string())
                    .collect();
                assert_eq!(found, ["L0134"], "{program}");
            });
        }
    }
}

/// 三层嵌套写入必须保护每一层外层与中间层容器，同时仍允许改写末层容器（Guide 12、SPEC-1574）。
#[test]
fn three_level_nested_element_writes_protect_every_enclosing_container() {
    let helpers = r#"
fun pushAndZero(inout xs: MutableList<Int>): Int { xs.add(9); return 0 }
fun wipeXss(inout xss: MutableList<MutableList<Int>>): Int { xss.clear(); return 0 }
"#;
    let run = |body: &str| {
        let program = format!(
            "{PRELUDE}{helpers}fun run(b: Boolean): Unit {{\n    var hs = mutableListOf(H(mutableListOf(p(), p()), 1))\n    var ps = mutableListOf(p(), p())\n    {body}\n}}"
        );
        let mut found = Vec::new();
        check_each(&program, |_, _, _, unit| {
            assert!(unit.deferred().is_empty(), "{body}");
            found = unit
                .diagnostics()
                .iter()
                .map(|error| error.code().to_string())
                .collect();
        });
        found
    };
    for rejected in [
        "hs[0].ps[1].xs[0] = wipe(&hs[0].ps)",
        "hs[0].ps[1].xs[wipe(&hs[0].ps)] = 1",
        "hs[0].ps[1].xs[0] = if (b) { hs[0].ps.clear(); 1 } else { 2 }",
        "hs[0].ps[1].xs[0] = if (b) { hs[0].ps[1] = p(); 1 } else { 2 }",
        "hs[0].ps[1].xs[0] = if (b) { hs.clear(); 1 } else { 2 }",
        "hs[0].ps[1].m[\"a\"] = wipe(&hs[0].ps)",
        "ps[1].xss[0][0] = wipeXss(&ps[1].xss)",
    ] {
        assert_eq!(run(rejected), ["L0135"], "{rejected}");
    }
    for accepted in [
        "hs[0].ps[1].xs[0] = pushAndZero(&hs[0].ps[1].xs)",
        "hs[0].ps[1].xs[0] = if (b) { hs[0].ps[1].xs.add(3); 1 } else { 2 }",
        "hs[0].ps[1].m[\"a\"] = if (b) { hs[0].ps[1].m[\"b\"] = 2; 1 } else { 2 }",
        "ps[1].xss[0][0] = pushAndZero(&ps[1].xss[0])",
        "hs[0].ps[1].xs[0] = if (b) { hs[0].ps.clear(); return } else { 2 }",
    ] {
        assert_eq!(run(accepted), Vec::<String>::new(), "{accepted}");
    }
}

//! Guide v0.94 循环体内的借用局部（R-loop，SPEC-1021）：每轮建立，按受限 last-use 或作用域退出
//! 结束，不跨过所属循环的下一轮入口；`for` 来源首批只接受顺序容器的单名称 element。
use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::check_compilation_unit_ownership,
    parser::parse_file,
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

const PRE: &str = "class Res(val n: Int)\n\
value class Pair2(val a: Res, val b: Res)\n\
fun look(r: Res): Unit {}\n\
fun eat(own r: Res): Unit {}\n\
fun bump(inout r: Res): Unit {}\n\
fun view(r: Res): borrow Res from r = r\n\
fun pick(c: Boolean): Boolean = c\n\
fun two(a: Res, b: Res): Unit {}\n\
fun run(f: () -> Unit): Unit { f() }\n";

/// 两种入口下 `f` 的诊断：`(诊断码, 主区间源码, 消息)`，两种入口必须一致。
fn diagnostics(function: &str) -> Vec<(String, String, String)> {
    let text = format!("{PRE}{function}\n");
    let mut results = Vec::new();
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let source = sources.add_source("loops.ko", text.clone()).unwrap();
        let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
        assert!(
            parsed.diagnostics().is_empty(),
            "{function}: {:?}",
            parsed.diagnostics()
        );
        let (environment, types) = standard_environments();
        let inputs = [if rooted {
            SourceUnitInput::new("root", "loops.ko", source, &parsed)
        } else {
            SourceUnitInput::memory_document(source, &parsed)
        }];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        assert!(
            typed.diagnostics().is_empty(),
            "{function}: {:?}",
            typed.diagnostics()
        );
        let typed = typed.validate().unwrap();
        let unit =
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
        let found: Vec<_> = unit
            .diagnostics()
            .iter()
            .map(|d| {
                (
                    d.code().to_string(),
                    sources.slice(d.primary_span()).unwrap().to_owned(),
                    d.message().to_owned(),
                )
            })
            .collect();
        if found.is_empty() {
            assert!(unit.clone().validate().is_ok(), "{function}");
        }
        results.push(found);
    }
    assert_eq!(results[0], results[1], "{function}: entries disagree");
    results.remove(0)
}

fn first(function: &str) -> Option<(String, String)> {
    diagnostics(function)
        .into_iter()
        .next()
        .map(|(code, slice, _)| (code, slice))
}

#[test]
fn loop_borrow_locals_are_established_per_iteration() {
    for function in [
        // 每轮重新借用。
        "fun f(c: Boolean, x: Res) { while (pick(c)) { borrow val l = view(x); look(l) } }",
        "fun f(c: Boolean, x: Res) { for (i in 0..3) { borrow val l = view(x); look(l) } }",
        // 直线块的最后使用之后修改来源。
        "fun f(c: Boolean) { var x = Res(1); while (pick(c)) { borrow val l = view(x); look(l); bump(&x) } }",
        "fun f(c: Boolean) { var x = Res(1); while (pick(c)) { borrow val l = view(x); look(l); x = Res(2) } }",
        // 各真实退出边结束本轮借用。
        "fun f(c: Boolean) { var x = Res(1); while (pick(c)) { borrow val l = view(x); if (pick(c)) { break }; look(l) }; bump(&x) }",
        "fun f(c: Boolean) { var x = Res(1); while (pick(c)) { borrow val l = view(x); if (pick(c)) { continue }; look(l) }; bump(&x) }",
        "fun f(c: Boolean) { var x = Res(1); loop { borrow val l = view(x); look(l); if (pick(c)) { return } } }",
        // 派生借用。
        "fun f(c: Boolean) { var x = Res(1); while (pick(c)) { borrow val l = view(x); borrow val m = l; look(m); bump(&x) } }",
        // 外层本轮的借用跨过内层循环的回边；内层每轮重建。
        "fun f(c: Boolean) { var x = Res(1); while (pick(c)) { borrow val l = view(x); while (pick(c)) { look(l) }; look(l) }; bump(&x) }",
        "fun f(c: Boolean) { var x = Res(1); var y = Res(2); while (pick(c)) { borrow val l = view(x); while (pick(c)) { borrow val m = view(y); two(l, m) }; look(l) }; bump(&x); bump(&y) }",
        // 循环体内的局部 owner 作来源。
        "fun f(c: Boolean) { while (pick(c)) { val local = Res(1); borrow val l = view(local); look(l) } }",
        // `for` 单名称 element 的子借用与孙借用；循环后容器可写。
        "fun f(xs: List<Res>) { for (item in xs) { borrow val l = view(item); look(l) } }",
        "fun f(xs: Array<Res>) { for (item in xs) { borrow val l = item; look(l) } }",
        "fun f() { var xs = mutableListOf(Res(1)); for (item in xs) { borrow val l = view(item); borrow val m = view(l); look(m); look(item) } }",
        "fun f(c: Boolean) { var xs = mutableListOf(Res(1)); for (item in xs) { borrow val l = view(item); look(l); if (pick(c)) { continue }; look(item) }; xs.add(Res(2)) }",
    ] {
        assert_eq!(diagnostics(function), [], "{function}");
    }
}

#[test]
fn loop_borrow_locals_keep_ordinary_conflicts() {
    for (function, code, slice) in [
        // 本轮内的冲突、替换与移出。
        (
            "fun f(c: Boolean) { var x = Res(1); while (pick(c)) { borrow val l = view(x); bump(&x); look(l) } }",
            "L0135",
            "&",
        ),
        (
            "fun f(c: Boolean) { var x = Res(1); while (pick(c)) { borrow val l = view(x); x = Res(2); look(l) } }",
            "L0135",
            "x",
        ),
        // 块含控制流时保守持有到作用域退出。
        (
            "fun f(c: Boolean) { var x = Res(1); while (pick(c)) { borrow val l = view(x); if (pick(c)) { bump(&x) }; look(l) } }",
            "L0135",
            "&",
        ),
        (
            "fun f(c: Boolean) { var x = Res(1); while (pick(c)) { borrow val l = view(x); while (pick(c)) { look(l) }; bump(&x) } }",
            "L0135",
            "&",
        ),
        // 本轮移出来源，下一轮仍使用。
        (
            "fun f(c: Boolean, own x: Res) { while (pick(c)) { borrow val l = view(x); look(l); eat(x) } }",
            "L0131",
            "x",
        ),
        // element 子借用已结束，循环内仍不得改写容器；子借用不能交付 own。
        (
            "fun f() { var xs = mutableListOf(Res(1)); for (item in xs) { borrow val l = view(item); look(l); xs.add(Res(2)) } }",
            "L0135",
            "xs",
        ),
        (
            "fun f() { var xs = mutableListOf(Res(1)); for (item in xs) { borrow val l = view(item); eat(l) } }",
            "L0133",
            "l",
        ),
    ] {
        assert_eq!(
            first(function),
            Some((code.to_owned(), slice.to_owned())),
            "{function}"
        );
    }
}

#[test]
fn loop_borrow_locals_outside_the_first_batch_stay_l0164() {
    for (function, message) in [
        (
            "fun f(m: Map<Int, Res>) { for ((k, v) in m) { borrow val l = view(v); look(l) } }",
            "borrow result loop source is not yet proven",
        ),
        (
            "fun f(xs: List<Pair2>) { for ((a, b) in xs) { borrow val l = view(a); look(l) } }",
            "borrow result loop source is not yet proven",
        ),
        (
            "fun f(xs: List<Pair2>) { for (p in xs) { borrow val l = view(p.a); look(l) } }",
            "borrow result loop source is not yet proven",
        ),
        (
            "fun f(c: Boolean, x: Res) { while (pick(c)) { borrow val l = if (pick(c)) view(x) else view(x); look(l) } }",
            "borrow binding control-flow origin is not yet proven",
        ),
        (
            "fun f(c: Boolean) { var x = Res(1); while (pick(c)) { borrow val l = view(x); run({ look(l) }) } }",
            "borrow result capture continuation is not yet proven",
        ),
    ] {
        let found = diagnostics(function);
        assert!(
            found
                .iter()
                .any(|(code, _, text)| code == "L0164" && text == message),
            "{function}: {found:?}"
        );
    }
}

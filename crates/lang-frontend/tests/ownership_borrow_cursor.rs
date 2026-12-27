//! Guide 10「只读游标」的正反例（SPEC-1381）：同根换绑、整根冻结、结束点与拒绝形状的诊断码和主区间。
use lang_frontend::{
    diagnostic::{Diagnostic, DiagnosticDetail},
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::check_compilation_unit_ownership,
    parser::parse_file,
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

const PRE: &str = "class Node(val value: Int, var next: Node?)\n\
class List1(var head: Node?, var other: Node?, var count: Int)\n\
class Tree(val key: Int, var left: Tree?, var right: Tree?)\n\
fun next(node: Node): borrow Node? from node = node.next\n\
fun after(node: Node?, extra: Int): borrow Node? from node = node\n\
fun touch(inout list: List1): Int { list.count = 1; return 0 }\n\
fun eat(own list: List1): Unit {}\n\
fun eatNode(own node: Node?): Unit {}\n\
fun swapSlot(inout node: Node?): Unit {}\n\
fun peek(node: Node?): Unit {}\n\
fun pick(flag: Boolean): Boolean = flag\n\
fun make(): List1 = List1(null, null, 0)\n";

type Found = Vec<(String, String, Vec<String>)>;

/// 两种入口的诊断：`(诊断码, 主区间源码, 各 label 源码)`；两种入口必须一致。
fn diagnostics(program: &str, types_only: bool) -> Found {
    let text = format!("{PRE}{program}\n");
    let mut results = Vec::new();
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let source = sources.add_source("cursor.ko", text.clone()).unwrap();
        let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
        assert!(
            parsed.diagnostics().is_empty(),
            "{program}: {:?}",
            parsed.diagnostics()
        );
        let (environment, types) = standard_environments();
        let inputs = [if rooted {
            SourceUnitInput::new("root", "cursor.ko", source, &parsed)
        } else {
            SourceUnitInput::memory_document(source, &parsed)
        }];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        let collect = |diagnostics: &[Diagnostic]| -> Found {
            diagnostics
                .iter()
                .map(|d| {
                    (
                        d.code().to_string(),
                        sources.slice(d.primary_span()).unwrap().to_owned(),
                        d.details()
                            .iter()
                            .filter_map(|detail| match detail {
                                DiagnosticDetail::Label(label) => {
                                    Some(sources.slice(label.span()).unwrap().to_owned())
                                }
                                _ => None,
                            })
                            .collect(),
                    )
                })
                .collect()
        };
        if types_only {
            results.push(collect(typed.diagnostics()));
            continue;
        }
        assert!(
            typed.diagnostics().is_empty(),
            "{program}: {:?}",
            typed.diagnostics()
        );
        let typed = typed.validate().unwrap();
        let unit =
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
        let found = collect(unit.diagnostics());
        if found.is_empty() {
            assert!(unit.clone().validate().is_ok(), "{program}");
        }
        results.push(found);
    }
    assert_eq!(results[0], results[1], "{program}: entries disagree");
    results.remove(0)
}

#[track_caller]
fn accepts(program: &str) {
    assert_eq!(diagnostics(program, false), [], "{program}");
}

#[track_caller]
fn rejects(program: &str, code: &str, primary: &str) -> Vec<String> {
    let found = diagnostics(program, false);
    let first = found
        .first()
        .unwrap_or_else(|| panic!("{program}: accepted"));
    assert_eq!(
        (first.0.as_str(), first.1.as_str()),
        (code, primary),
        "{program}: {found:?}"
    );
    first.2.clone()
}

const WALK: &str = "while (cur != null) { cur = cur.next }";

#[test]
fn cursors_walk_chains_and_trees_from_every_supported_root() {
    for program in [
        // 试金石二：遍历中的别名在换绑后不再使用。
        "fun sum(list: List1): Int { var total = 0; borrow var cur: Node? = list.head; while (true) { if (cur == null) { break }; borrow val node = cur; total = total + node.value; cur = node.next }; return total }",
        &format!("fun f(list: List1): Unit {{ borrow var cur = list.head; {WALK} }}"),
        &format!("fun f(own list: List1): Unit {{ borrow var cur = list.head; {WALK} }}"),
        &format!(
            "fun f(inout list: List1): Unit {{ borrow var cur = list.head; {WALK}; list.count = 2 }}"
        ),
        "class Holder(var head: Node?, var tail: Node?, var count: Int) { fun walk(): Int { var n = 0; borrow var cur = this.head; while (cur != null) { n = n + cur.value; cur = cur.next }; return n } }",
        "class Holder(var head: Node?, var tail: Node?, var count: Int) { inout fun walk(): Unit { borrow var cur = head; while (cur != null) { cur = cur.next }; count = 3; head = null } }",
        // 同一 receiver 的另一个字段仍是同根。
        "class Holder(var head: Node?, var tail: Node?) { fun walk(): Unit { borrow var cur = head; cur = tail; peek(cur) } }",
        "fun find(tree: Tree?, key: Int): Boolean { borrow var cur = tree; while (cur != null) { if (cur.key == key) { return true }; if (key < cur.key) { cur = cur.left } else { cur = cur.right } }; return false }",
        // 经借用调用换绑。
        "fun f(list: List1): Unit { borrow var cur = list.head; while (cur != null) { cur = next(cur) } }",
        "fun f(node: Node?): Unit { borrow var cur = node; cur = after(cur, 1); peek(cur) }",
        // 循环体内声明、嵌套循环、零次执行、continue。
        "fun f(list: List1, n: Int): Unit { var i = 0; while (i < n) { borrow var cur = list.head; while (cur != null) { cur = cur.next }; i = i + 1 } }",
        "fun f(list: List1): Unit { borrow var cur = list.head; while (false) { cur = list.other }; peek(cur) }",
        "fun f(list: List1): Int { var n = 0; borrow var cur = list.head; while (cur != null) { borrow val node = cur; cur = node.next; if (node.value < 0) { continue }; n = n + node.value }; return n }",
        // 换绑回根、换绑到自身、Copyable 存储换绑不写存储。
        "fun f(list: List1): Unit { borrow var cur = list.head; cur = cur; cur = list.head; cur = list.other; peek(cur) }",
        "fun f(list: List1, node: Node): Int { borrow var n: Int = node.value; n = node.value; return n }",
        // 判空后读取类型是 Node，但换绑仍指向已有的 Node? 槽。
        "fun f(node: Node?): Unit { borrow var cur = node; if (node != null) { cur = (node) }; peek(cur) }",
        // 两个游标、普通共享读取与旧别名并存。
        "fun f(list: List1): Unit { borrow var a = list.head; borrow var b = list.other; a = b; b = list.head; peek(a); peek(b); println(\"${list.count}\") }",
        "fun f(list: List1): Unit { borrow var cur = list.head; borrow val old = cur; cur = list.other; peek(old); peek(cur) }",
    ] {
        accepts(program);
    }
}

#[test]
fn the_root_thaws_after_the_statement_that_holds_the_last_use() {
    for program in [
        format!("fun f(inout list: List1): Unit {{ borrow var cur = list.head; {WALK}; list.head = null; eatNode(null) }}"),
        format!("fun f(): Unit {{ var list = make(); borrow var cur = list.head; {WALK}; list.head = null; eat(list) }}"),
        "fun f(inout list: List1): Unit { borrow var cur = list.head; if (pick(true)) { cur = list.other }; list.head = null }".into(),
        "fun f(inout list: List1): Unit { while (pick(true)) { borrow var cur = list.head; cur = list.other; list.head = null } }".into(),
        // 别名声明在两个 `break` 之间：两条跳出边先合流，再离开循环体作用域。
        "fun f(inout list: List1): Unit { borrow var cur = list.head; while (true) { if (cur == null) { break }; borrow val node = cur; if (node.value > 3) { break }; cur = node.next }; list.head = null }".into(),
        "fun f(inout list: List1): Unit { while (true) { if (pick(true)) { break }; borrow val node = list.head; break }; list.head = null }".into(),
        // 别名先结束，游标后结束；别名在内层作用域时同样如此。
        "fun f(inout list: List1): Unit { borrow var cur = list.head; borrow val old = cur; peek(old); peek(cur); list.head = null }".into(),
        format!("fun f(inout list: List1): Unit {{ block {{ borrow var cur = list.head; {WALK} }}; list.head = null }}"),
    ] {
        accepts(&program);
    }
}

#[test]
fn the_whole_root_stays_frozen_while_a_cursor_or_its_alias_is_live() {
    let cases = [
        // 游标存活：写入同根任一部分、独占借用、移动。
        (
            "borrow var cur = list.head; list.head = null; peek(cur)",
            "list.head",
        ),
        (
            "borrow var cur = list.head; list.count = 1; peek(cur)",
            "list.count",
        ),
        ("borrow var cur = list.head; touch(&list); peek(cur)", "&"),
        ("borrow var cur = list.head; eat(list); peek(cur)", "list"),
        // 循环体内的写入可能先于下一轮使用。
        (
            "borrow var cur = list.head; while (cur != null) { cur = cur.next; list.count = 1 }",
            "list.count",
        ),
        (
            "borrow var cur = list.head; while (pick(true)) { peek(cur); list.head = null }",
            "list.head",
        ),
        // 旧别名持有自己的同根 loan。
        (
            "borrow var cur = list.head; borrow val old = cur; cur = list.other; list.head = null; peek(old)",
            "list.head",
        ),
        (
            "borrow var cur = list.head; while (cur != null) { borrow val old = cur; cur = cur.next; list.head = null; peek(old) }",
            "list.head",
        ),
        // null payload 仍冻结根。
        (
            "borrow var cur = list.head; if (cur == null) { list.head = null }; peek(cur)",
            "list.head",
        ),
        // 右侧求值期间旧 loan 有效。
        (
            "borrow var cur = list.head; cur = after(cur, touch(&list)); peek(cur)",
            "&",
        ),
    ];
    for (body, primary) in cases {
        let labels = rejects(
            &format!("fun f(): Unit {{ var list = make(); {body} }}"),
            "L0135",
            primary,
        );
        assert!(!labels.is_empty(), "{body}");
    }
    // 由游标的字段派生的别名保护整根，不会误记成与 `list.head` 不相交的路径。
    rejects(
        "class Leaf(var value: Int)\nclass Mid(var leaf: Leaf)\nclass Top(var mid: Mid, var other: Mid)\nfun f(inout top: Top): Unit { borrow var cur = top.mid; borrow val leaf = cur.leaf; top.mid = Mid(Leaf(2)); println(\"${leaf.value}\") }",
        "L0135",
        "top.mid",
    );
    // 经游标写字段与 `borrow val` 相同。
    rejects(
        "fun f(inout list: List1): Unit { borrow var cur = list.head; if (cur != null) { cur.next = null } }",
        "L0135",
        "cur.next",
    );
}

#[test]
fn a_receiver_cursor_freezes_the_whole_receiver_even_after_it_moves_to_another_field() {
    let class = |body: &str| {
        format!(
            "class Holder(var head: Node?, var tail: Node?, var count: Int) {{ inout fun touch(): Unit {{ count = 1 }}\n inout fun walk(): Unit {{ {body} }} }}"
        )
    };
    for (body, primary) in [
        ("borrow var cur = head; count = 1; peek(cur)", "count"),
        (
            "borrow var cur = this.head; this.tail = null; peek(cur)",
            "this.tail",
        ),
        ("borrow var cur = head; touch(); peek(cur)", "touch"),
        // 别名在换绑到另一字段后形成；游标结束后它仍须保护该字段。
        (
            "borrow var cur = head; cur = tail; borrow val node = cur; tail = null; peek(node)",
            "tail",
        ),
    ] {
        rejects(&class(body), "L0135", primary);
    }
    accepts(&class(
        "borrow var cur = head; cur = tail; borrow val node = cur; peek(node); tail = null",
    ));
}

#[test]
fn rebinding_to_another_root_is_rejected_at_the_source() {
    for (body, primary) in [
        ("borrow var cur = a.head; cur = b.head; peek(cur)", "b.head"),
        (
            "borrow var cur = a.head; while (cur != null) { cur = b.other }",
            "b.other",
        ),
        (
            "borrow var cur = a.head; borrow val n = b.head; cur = n; peek(cur)",
            "n",
        ),
        (
            "borrow var cur = a.head; borrow var d = b.head; cur = d; peek(cur)",
            "d",
        ),
        (
            "borrow var cur = a.head; cur = after(b.head, 1); peek(cur)",
            "after(b.head, 1)",
        ),
    ] {
        let labels = rejects(
            &format!("fun f(a: List1, b: List1): Unit {{ {body} }}"),
            "L0162",
            primary,
        );
        assert_eq!(labels, ["a.head", "borrow"], "{body}");
    }
    rejects(
        "class Holder(var head: Node?) { fun f(list: List1): Unit { borrow var cur = head; cur = list.head; peek(cur) } }",
        "L0162",
        "list.head",
    );
}

#[test]
fn sources_without_a_stable_place_are_rejected() {
    for (rebind, code, primary) in [
        ("null", "L0162", "null"),
        ("(null)", "L0162", "(null)"),
        ("make().head", "L0162", "make().head"),
        (
            "if (pick(true)) list.head else list.other",
            "L0164",
            "if (pick(true)) list.head else list.other",
        ),
        (
            "(when { pick(true) -> list.head; else -> list.other })",
            "L0164",
            "(when { pick(true) -> list.head; else -> list.other })",
        ),
    ] {
        rejects(
            &format!(
                "fun f(list: List1, node: Node): Unit {{ borrow var cur: Node? = list.head; cur = {rebind}; peek(cur) }}"
            ),
            code,
            primary,
        );
    }
    for (initializer, code) in [
        ("null", "L0162"),
        ("make().head", "L0162"),
        ("node", "L0162"),
        ("if (pick(true)) list.head else list.other", "L0164"),
    ] {
        rejects(
            &format!(
                "fun f(list: List1, node: Node): Unit {{ borrow var cur: Node? = {initializer}; peek(cur) }}"
            ),
            code,
            "borrow",
        );
    }
}

#[test]
fn iteration_view_and_function_sources_stay_unsupported() {
    for program in [
        "fun f(xs: MutableList<List1>): Unit { for (item in xs) { borrow var cur = item.head; peek(cur) } }",
        "fun f(xs: MutableList<Node>): Unit { for (item in xs) { borrow val one = item; borrow var cur = one; println(\"${cur.value}\") } }",
        "fun f(view: View<Int>): Unit { borrow var part = view; println(\"${part.size}\") }",
        "fun f(g: (Int) -> Int): Unit { borrow var h = g; println(\"${h(1)}\") }",
        "class Holder(var head: Node?) { fun f(): Unit { borrow var me = this; peek(me.head) } }",
    ] {
        rejects(program, "L0164", "borrow");
    }
}

#[test]
fn nested_borrow_calls_stay_unsupported_like_borrow_val() {
    for (body, primary) in [
        (
            "borrow var cur = after(after(node, 1), 2); peek(cur)",
            "after(node, 1)",
        ),
        (
            "borrow var cur = node; cur = after(after(cur, 1), 2); peek(cur)",
            "after(cur, 1)",
        ),
    ] {
        rejects(
            &format!("fun f(node: Node?): Unit {{ {body} }}"),
            "L0164",
            primary,
        );
    }
}

#[test]
fn the_binding_slot_is_not_a_writable_place() {
    for (body, primary) in [("swapSlot(&cur)", "&"), ("replace(&cur, null)", "&")] {
        rejects(
            &format!("fun f(list: List1): Unit {{ borrow var cur: Node? = list.head; {body} }}"),
            "L0134",
            primary,
        );
    }
}

#[test]
fn compound_cursor_assignment_fails_during_type_checking() {
    let program =
        "fun f(node: Node): Unit { borrow var n = node.value; n += 1; println(\"${n}\") }";
    assert_eq!(
        diagnostics(program, true),
        [("L0134".into(), "n".into(), vec!["n".into()])]
    );
}

#[test]
fn cursor_rebinding_cannot_wrap_a_non_nullable_source_during_type_checking() {
    for rhs in ["node", "(node)", "Node(1, null)"] {
        let program = format!(
            "fun f(list: List1, node: Node): Unit {{ borrow var cur: Node? = list.head; cur = {rhs}; peek(cur) }}"
        );
        assert_eq!(
            diagnostics(&program, true),
            [("L0162".into(), rhs.into(), vec![])]
        );
    }
}

#[test]
fn diverging_rebind_sources_never_produce_a_value_to_wrap() {
    for rhs in [r#"error("stop")"#, "return"] {
        let program = format!("fun f(node: Node?): Unit {{ borrow var cur = node; cur = {rhs} }}");
        accepts(&program);
    }
}

#[test]
fn moved_sources_moves_out_returns_and_captures_match_borrow_val() {
    rejects(
        "fun f(own list: List1): Unit { eat(list); borrow var cur = list.head; peek(cur) }",
        "L0131",
        "head",
    );
    rejects(
        "fun f(list: List1): Unit { borrow var cur = list.head; eatNode(cur) }",
        "L0133",
        "cur",
    );
    rejects(
        "fun f(list: List1): Unit { borrow var cur = list.head; val node = cur; peek(node) }",
        "L0133",
        "cur",
    );
    rejects(
        "fun f(list: List1): borrow Node? from list { borrow var cur = list.head; cur = list.other; return cur }",
        "L0162",
        "cur",
    );
    rejects(
        "fun f(list: List1): Unit { borrow var cur = list.head; val g = { peek(cur) }; g() }",
        "L0164",
        "cur",
    );
    rejects(
        "fun f(list: List1): Unit { borrow var cur = list.head; val g = { cur = list.other }; g() }",
        "L0164",
        "cur",
    );
}

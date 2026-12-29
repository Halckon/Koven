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

// SPEC-1491: the existing front-end facts, not a declaration-only inferred
// origin, are the source of the narrow cursor RHS call receipt.
#[test]
fn cursor_rebind_call_retains_actual_source_and_all_return_field_origins() {
    use lang_frontend::{
        name_resolution::UnitReferenceTarget,
        ownership_checking::{LoanKind, UnitDropPoint, UnitLoanTarget},
        parser::Expression,
        type_checking::{
            BorrowReturnOrigin, CallableResultSource, ParameterMode,
            UnitAggregateProjectionReceiver, UnitCallTarget, UnitCallableTarget,
        },
    };
    for (body, expected_returns) in [
        ("= node.next", &["node.next"][..]),
        (
            "{ if (node.value > 0) { return node.next }; return node.other }",
            &["node.next", "node.other"][..],
        ),
    ] {
        let text = format!(
            "class Node(val value: Int, var next: Node?, var other: Node?)\n             class Chain(var head: Node?)\n             fun next(node: Node): borrow Node? from node {body}\n             fun peek(node: Node?): Unit {{}}\n             fun walk(list: Chain): Unit {{ borrow var cur = list.head; while (cur != null) {{ cur = next(cur) }}; peek(cur) }}\n"
        );
        let mut sources = SourceMap::new();
        let source = sources.add_source("cursor-call.ko", text).unwrap();
        let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
        assert!(parsed.diagnostics().is_empty());
        let (environment, types) = standard_environments();
        for rooted in [false, true] {
            let inputs = [if rooted {
                SourceUnitInput::new("root", "cursor-call.ko", source, &parsed)
            } else {
                SourceUnitInput::memory_document(source, &parsed)
            }];
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
                .unwrap()
                .validate()
                .unwrap();
            let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
                .unwrap()
                .validate()
                .unwrap();
            let owned = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
                .unwrap();
            assert!(
                owned.diagnostics().is_empty(),
                "{body}: {:?}",
                owned.diagnostics()
            );
            assert!(
                owned.deferred().is_empty(),
                "{body}: {:?}",
                owned.deferred()
            );
            assert!(owned.clone().validate().is_ok());
            let [cursor] = owned.borrow_results().bindings() else {
                panic!("one cursor")
            };
            assert!(cursor.is_cursor());
            let [rebind] = owned.borrow_results().rebinds() else {
                panic!("one real rebind")
            };
            assert_eq!(rebind.binding(), cursor.binding());
            let source_loan = rebind.source_loan().expect("actual RHS borrowing call");
            assert_eq!(rebind.value(), source_loan.call());
            let unit = cursor.binding().source_unit();
            let ast = parsed.ast();
            let span = |id: lang_frontend::type_checking::UnitExpressionId| {
                assert_eq!(id.source_unit(), unit);
                ast.expressions().get(id.expression()).unwrap().span()
            };
            assert_eq!(sources.slice(span(cursor.initializer())), Ok("list.head"));
            assert_eq!(
                sources.slice(span(rebind.assignment())),
                Ok("cur = next(cur)")
            );
            assert_eq!(sources.slice(span(source_loan.call())), Ok("next(cur)"));
            let argument_span = span(source_loan.argument());
            assert_eq!(sources.slice(argument_span), Ok("cur"));
            let [caller_reference] = names.names().references_at(unit, argument_span) else {
                panic!("one authored cursor operand reference")
            };
            assert_eq!(
                caller_reference.target(),
                &UnitReferenceTarget::Symbol(cursor.binding())
            );
            let call = typed
                .types()
                .call(source_loan.call())
                .expect("actual call descriptor");
            let UnitCallTarget::Declaration(declaration) = call.target() else {
                panic!("static call only")
            };
            let CallableResultSource::Borrow(contract) = call.result_source() else {
                panic!("actual borrow result, never owned delivery")
            };
            assert_eq!(contract.origin(), BorrowReturnOrigin::Parameter(0));
            assert!(call.receiver().is_none());
            let [mapping] = call.arguments() else {
                panic!("sole actual argument")
            };
            assert_eq!(
                (
                    mapping.argument_index(),
                    mapping.parameter_index(),
                    mapping.mode()
                ),
                (0, 0, ParameterMode::Borrow)
            );
            assert!(!mapping.crosses_thread());
            assert!(owned.call_site_was_entered(source_loan.call()));
            assert!(owned.call_argument_completed(source_loan.argument()));
            assert_eq!(owned.call_may_dispatch(source_loan.call()), Some(true));
            let [loan] = owned
                .loans()
                .iter()
                .filter(|row| row.call() == source_loan.call())
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual source loan")
            };
            assert_eq!(loan.argument(), source_loan.argument());
            assert_eq!(loan.kind(), LoanKind::Shared);
            assert_eq!(loan.target(), cursor.origin());
            let UnitLoanTarget::Place(root) = cursor.origin() else {
                panic!("actual cursor root place");
            };
            assert!(root.is_root());
            // Authenticate the canonical root independently of the two facts:
            // it is the actual declared walk(list) formal reached by list.head.
            let projection = typed
                .types()
                .aggregate_projection(cursor.initializer())
                .unwrap();
            assert_eq!(projection.expression(), cursor.initializer());
            let UnitAggregateProjectionReceiver::Expression(list) = projection.receiver() else {
                panic!("explicit initial root receiver");
            };
            assert_eq!(sources.slice(span(list)), Ok("list"));
            let [list_reference] = names.names().references_at(unit, span(list)) else {
                panic!("one actual initial list reference");
            };
            let UnitReferenceTarget::Symbol(list_symbol) = list_reference.target() else {
                panic!("actual initial root symbol");
            };
            assert_eq!(root.root(), *list_symbol);
            let [walk] = names
                .names()
                .index()
                .declarations()
                .iter()
                .filter(|row| {
                    row.source_unit() == unit && sources.slice(row.name_span()) == Ok("walk")
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual walk declaration")
            };
            let walk_symbol = names.names().declaration_symbol(walk.id()).unwrap();
            assert_eq!(walk_symbol.source_unit(), unit);
            let declaration_symbol = names.names().source_units()[unit.index()]
                .resolution()
                .symbols()
                .get(walk_symbol.symbol().index())
                .unwrap();
            assert_eq!(declaration_symbol.span(), walk.name_span());
            let walk_signature = typed
                .types()
                .signatures()
                .declaration(walk.id())
                .unwrap()
                .callable()
                .unwrap();
            assert_eq!(
                walk_signature.target(),
                UnitCallableTarget::Declaration(walk.id())
            );
            let [list_formal] = walk_signature.parameters() else {
                panic!("sole walk formal")
            };
            assert_eq!(list_formal.symbol(), Some(*list_symbol));
            assert_eq!(list_formal.mode(), ParameterMode::Borrow);
            let walk_span = ast.items().get(walk.root()).unwrap().span();
            for expression in [
                cursor.initializer(),
                rebind.assignment(),
                source_loan.call(),
            ] {
                let expression = span(expression);
                assert_eq!(expression.source_id(), walk_span.source_id());
                assert!(
                    walk_span.start() <= expression.start() && expression.end() <= walk_span.end()
                );
            }

            let signature = typed
                .types()
                .signatures()
                .declaration(declaration)
                .unwrap()
                .callable()
                .unwrap();
            let [formal] = signature.parameters() else {
                panic!("sole declared formal")
            };
            assert_eq!(formal.mode(), ParameterMode::Borrow);
            assert_eq!(mapping.parameter_type(), formal.ty());
            assert!(signature.receiver().is_none() && signature.type_parameters().is_empty());
            let formal_symbol = formal.symbol().unwrap();
            assert_eq!(formal_symbol.source_unit(), unit);
            let declared = signature.borrow_return().unwrap();
            assert_eq!(declared.origin(), BorrowReturnOrigin::Parameter(0));
            assert_eq!(declared.marker_span(), contract.marker_span());
            let returns = owned.borrow_return_origins();
            assert_eq!(returns.len(), expected_returns.len());
            let mut actual = Vec::new();
            for row in returns {
                assert_eq!(row.declaration_span(), declared.marker_span());
                let expression_span = span(row.expression());
                let projection = typed
                    .types()
                    .aggregate_projection(row.expression())
                    .expect("actual field projection");
                let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver()
                else {
                    panic!("explicit formal receiver")
                };
                assert_eq!(projection.expression(), row.expression());
                assert!(matches!(
                    ast.expressions()
                        .get(receiver.expression())
                        .unwrap()
                        .payload(),
                    Expression::Name
                ));
                let [reference] = names.names().references_at(unit, span(receiver)) else {
                    panic!("one actual formal receiver reference")
                };
                assert_eq!(
                    reference.target(),
                    &UnitReferenceTarget::Symbol(formal_symbol)
                );
                let UnitLoanTarget::Place(place) = row.origin() else {
                    panic!("stable returned field")
                };
                assert_eq!(place.root(), formal_symbol);
                assert_eq!(place.as_field_path(), Some(&[projection.field()][..]));
                actual.push(sources.slice(expression_span).unwrap());
            }
            actual.sort_unstable();
            let mut expected = expected_returns.to_vec();
            expected.sort_unstable();
            assert_eq!(actual, expected);
            // The post-loop use must still borrow the same actual cursor/root.
            // Its last-use statement is the sole cursor-binding end; neither
            // the RHS call nor a loop edge may retire that binding early.
            let [(peek_id, peek)] = ast
                .expressions()
                .iter()
                .filter(|(_, node)| {
                    matches!(node.payload(), Expression::Call { .. })
                        && sources.slice(node.span()) == Ok("peek(cur)")
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual post-loop call")
            };
            let Expression::Call { arguments, .. } = peek.payload() else {
                unreachable!()
            };
            let [arg] = arguments.as_slice() else {
                panic!("sole post-loop operand")
            };
            let peek_call = lang_frontend::type_checking::UnitExpressionId::new(unit, peek_id);
            let peek_arg = lang_frontend::type_checking::UnitExpressionId::new(unit, arg.value);
            assert_eq!(sources.slice(span(peek_arg)), Ok("cur"));
            let [peek_ref] = names.names().references_at(unit, span(peek_arg)) else {
                panic!("actual post-loop cursor reference")
            };
            assert_eq!(
                peek_ref.target(),
                &UnitReferenceTarget::Symbol(cursor.binding())
            );
            assert!(span(source_loan.call()).end() < peek.span().start());
            assert!(peek.span().end() <= walk_span.end());
            assert!(
                owned.call_site_was_entered(peek_call) && owned.call_argument_completed(peek_arg)
            );
            assert_eq!(owned.call_may_dispatch(peek_call), Some(true));
            let [peek_loan] = owned
                .loans()
                .iter()
                .filter(|row| row.call() == peek_call)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual post-loop loan")
            };
            assert_eq!(peek_loan.argument(), peek_arg);
            assert_eq!(peek_loan.kind(), LoanKind::Shared);
            assert_eq!(peek_loan.target(), cursor.origin());
            let [end] = owned
                .borrow_results()
                .ends()
                .iter()
                .filter(|end| end.binding() == cursor.binding())
                .collect::<Vec<_>>()[..]
            else {
                panic!("sole cursor-binding end")
            };
            let UnitDropPoint::AfterStatement(statement) = end.point() else {
                panic!("actual post-loop last-use statement endpoint")
            };
            assert_eq!(statement.source_unit(), unit);
            let statement = ast.statements().get(statement.statement()).unwrap();
            assert_eq!(sources.slice(statement.span()), Ok("peek(cur)"));
            assert!(
                matches!(statement.payload(), lang_frontend::parser::Statement::Expression { expression } if *expression == peek_id)
            );
            // Physical old/child retirement remains independently verified downstream.
        }
    }
}

#[test]
fn cursor_rebind_call_keeps_existing_root_and_noncontinuation_diagnostics() {
    // The exact approved one-parameter call still cannot import another root.
    assert_eq!(
        rejects(
            "fun f(list: List1, other: Node): Unit { borrow var cur = list.head; cur = next(other); peek(cur) }",
            "L0162",
            "next(other)"
        ),
        ["list.head", "borrow"]
    );
    // The whole original root remains frozen after the RHS and before last use.
    rejects(
        "fun f(inout list: List1): Unit { borrow var cur = list.head; while (cur != null) { cur = next(cur); list.count = 1; peek(cur) } }",
        "L0135",
        "list.count",
    );
    // An unrelated ordinary call is not a cursor continuation and must fail closed.
    rejects(
        "fun f(node: Node): Unit { next(node) }",
        "L0164",
        "next(node)",
    );
}

#[test]
fn cursor_call_initializer_publishes_actual_fresh_root_and_field_origin() {
    use lang_frontend::{
        name_resolution::UnitReferenceTarget,
        ownership_checking::{
            BorrowBindingStorage, LoanKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget,
        },
        type_checking::{BorrowReturnOrigin, ParameterMode, UnitCallTarget},
    };
    let text = include_str!("../../lang-cli/tests/borrow_cursor_cli/call_initializer.ko.in");
    let mut sources = SourceMap::new();
    let source = sources.add_source("cursor-initial.ko", text).unwrap();
    let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
    let (environment, types) = standard_environments();
    for rooted in [false, true] {
        let inputs = [if rooted {
            SourceUnitInput::new("root", "cursor-initial.ko", source, &parsed)
        } else {
            SourceUnitInput::memory_document(source, &parsed)
        }];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
            .unwrap()
            .validate()
            .unwrap();
        let owned =
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
        assert!(
            owned.diagnostics().is_empty() && owned.deferred().is_empty(),
            "{owned:?}"
        );
        assert!(owned.clone().validate().is_ok());
        let [binding] = owned.borrow_results().bindings() else {
            panic!("one actual cursor binding");
        };
        let unit = binding.binding().source_unit();
        assert!(binding.is_cursor());
        assert_eq!(binding.storage(), BorrowBindingStorage::BorrowedStorage);
        assert_eq!(binding.parent(), None);
        assert!(owned.borrow_results().rebinds().is_empty());
        let UnitLoanTarget::Place(root) = binding.origin() else {
            panic!("whole-root cursor");
        };
        assert!(root.is_root());
        let ast = parsed.ast();
        let span = |id: lang_frontend::type_checking::UnitExpressionId| {
            assert_eq!(id.source_unit(), unit);
            ast.expressions().get(id.expression()).unwrap().span()
        };
        let source_loan = binding
            .source_loan()
            .expect("actual initializer source loan");
        assert_eq!(binding.initializer(), source_loan.call());
        assert_eq!(sources.slice(span(source_loan.call())), Ok("next(node)"));
        assert_eq!(sources.slice(span(source_loan.argument())), Ok("node"));
        let [reference] = names
            .names()
            .references_at(unit, span(source_loan.argument()))
        else {
            panic!("one actual local operand");
        };
        assert_eq!(
            reference.target(),
            &UnitReferenceTarget::Symbol(root.root())
        );
        assert!(
            owned
                .formed_owned_locals()
                .binary_search(&root.root())
                .is_ok()
        );
        let declared_root = &names.names().source_units()[unit.index()]
            .resolution()
            .symbols()[root.root().symbol().index()];
        assert_eq!(sources.slice(declared_root.span()), Ok("node"));
        let call = typed.types().call(source_loan.call()).unwrap();
        let UnitCallTarget::Declaration(target) = call.target() else {
            panic!("static borrow return");
        };
        let [mapping] = call.arguments() else {
            panic!("one actual formal");
        };
        assert_eq!(
            (
                mapping.argument_index(),
                mapping.parameter_index(),
                mapping.mode()
            ),
            (0, 0, ParameterMode::Borrow)
        );
        let signature = typed
            .types()
            .signatures()
            .declaration(target)
            .unwrap()
            .callable()
            .unwrap();
        let [formal] = signature.parameters() else {
            panic!("one declared formal");
        };
        let contract = signature.borrow_return().unwrap();
        assert_eq!(contract.origin(), BorrowReturnOrigin::Parameter(0));
        assert_eq!(
            call.borrow_return().unwrap().marker_span(),
            contract.marker_span()
        );
        let [return_origin] = owned.borrow_return_origins() else {
            panic!("one actual returned field");
        };
        assert_eq!(return_origin.declaration_span(), contract.marker_span());
        assert_eq!(
            sources.slice(span(return_origin.expression())),
            Ok("node.next")
        );
        let UnitLoanTarget::Place(field) = return_origin.origin() else {
            panic!("actual field source");
        };
        assert_eq!(field.root(), formal.symbol().unwrap());
        let projected = typed
            .types()
            .aggregate_projection(return_origin.expression())
            .unwrap();
        assert_eq!(field.as_field_path(), Some(&[projected.field()][..]));
        let [loan] = owned
            .loans()
            .iter()
            .filter(|loan| loan.call() == source_loan.call())
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual initializer loan");
        };
        assert_eq!(loan.kind(), LoanKind::Shared);
        assert_eq!(loan.target(), binding.origin());
        assert_eq!(loan.argument(), source_loan.argument());
        assert!(owned.call_site_was_entered(source_loan.call()));
        assert!(owned.call_argument_completed(source_loan.argument()));
        assert_eq!(owned.call_may_dispatch(source_loan.call()), Some(true));
        let [end] = owned
            .borrow_results()
            .ends()
            .iter()
            .filter(|row| row.binding() == binding.binding())
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual cursor retirement");
        };
        let UnitDropPoint::AfterStatement(stmt) = end.point() else {
            panic!("lexical statement retirement, not call return: {end:?}");
        };
        assert_eq!(stmt.source_unit(), unit);
        let end_span = ast.statements().get(stmt.statement()).unwrap().span();
        assert_eq!(
            sources.slice(end_span),
            Ok(r#"if (cur != null) { println("read") }"#)
        );
        assert!(end_span.start() > span(source_loan.call()).end());
        let [drop] = owned
            .drops()
            .iter()
            .filter(|row| row.target() == UnitDropTarget::Named(root.root()))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one real owner retirement");
        };
        // The root cannot retire before the cursor. Accept only the same
        // final authored If statement or its enclosing ordinary body exit.
        let UnitDropPoint::AfterStatement(drop_stmt) = drop.point() else {
            panic!("actual lexical root retirement: {drop:?}");
        };
        assert_eq!(drop_stmt.source_unit(), unit);
        assert_eq!(drop.value_origin(), declared_root.span());
        if drop_stmt != stmt {
            let body = ast.statements().get(drop_stmt.statement()).unwrap();
            assert!(
                matches!(body.payload(), lang_frontend::parser::Statement::Block { elements } if elements.last() == Some(&stmt.statement()))
            );
            assert!(body.span().start() < end_span.start() && body.span().end() >= end_span.end());
        }
        println!(
            "BR-X03a rooted={rooted} binding={binding:?} loan={loan:?} end={end:?} owner_drop={drop:?}"
        );
    }
}

#[test]
fn cursor_call_initializer_keeps_root_write_and_foreign_rebind_diagnostics() {
    rejects(
        "fun f(): Unit { var node = Node(1, Node(2, null)); borrow var cur = next(node); node.next = null; peek(cur) }",
        "L0135",
        "node.next",
    );
    rejects(
        "fun f(): Unit { val node = Node(1, Node(2, null)); val other = Node(3, null); borrow var cur = next(node); cur = next(other); peek(cur) }",
        "L0162",
        "next(other)",
    );
}

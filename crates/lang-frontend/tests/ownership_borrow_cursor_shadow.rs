//! `borrow var` 游标的内核影子对照（SPEC-1381）：每个函数内核与前端判定一致，静默丢失与内核更严均为 0。
use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{
        check_compilation_unit_ownership,
        kernel_projection::shadow::{
            ShadowOutcome,
            k02::{K02Outcome, k02_shadow_compare},
            kernel_verdicts,
        },
    },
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
fun peek(node: Node?): Unit {}\n\
fun pick(flag: Boolean): Boolean = flag\n\
fun make(): List1 = List1(null, null, 0)\n";

fn compare(function: &str) -> (ShadowOutcome, K02Outcome) {
    let text = format!("{PRE}{function}\n");
    let mut sources = SourceMap::new();
    let source = sources.add_source("cursor.ko", text).unwrap();
    let file = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
    assert!(file.diagnostics().is_empty(), "{function}");
    let (environment, types) = standard_environments();
    let inputs = [SourceUnitInput::memory_document(source, &file)];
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
    let verdicts = kernel_verdicts(&sources, &inputs, names.names(), typed.types(), &[source]);
    let owned =
        check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
    let k02 = k02_shadow_compare(
        &sources,
        &inputs,
        names.names(),
        typed.types(),
        &[source],
        &owned,
    );
    let shadow = verdicts
        .compare(owned.diagnostics())
        .into_iter()
        .find(|row| row.name == "f")
        .expect("function f is compared");
    let k02 = k02
        .into_iter()
        .find(|row| row.name == "f")
        .expect("function f is compared");
    (shadow.outcome, k02.outcome)
}

#[test]
fn accepted_cursor_walks_agree_with_the_kernel() {
    for function in [
        "fun f(list: List1): Int { var total = 0; borrow var cur: Node? = list.head; while (true) { if (cur == null) { break }; borrow val node = cur; total = total + node.value; cur = node.next }; return total }",
        "fun f(own list: List1): Unit { borrow var cur = list.head; while (cur != null) { cur = cur.next } }",
        "fun f(inout list: List1): Unit { borrow var cur = list.head; while (cur != null) { cur = cur.next }; list.head = null }",
        "fun f(): Unit { var list = make(); borrow var cur = list.head; while (cur != null) { cur = cur.next }; eat(list) }",
        "fun f(inout list: List1): Unit { borrow var cur = list.head; while (true) { if (cur == null) { break }; borrow val node = cur; if (node.value > 3) { break }; cur = node.next }; list.head = null }",
        "fun f(tree: Tree?, key: Int): Boolean { borrow var cur = tree; while (cur != null) { if (cur.key == key) { return true }; if (key < cur.key) { cur = cur.left } else { cur = cur.right } }; return false }",
        "fun f(list: List1): Unit { borrow var cur = list.head; while (cur != null) { cur = next(cur) } }",
        "fun f(node: Node?): Unit { borrow var cur = node; cur = after(cur, 1); peek(cur) }",
        "fun f(list: List1, n: Int): Unit { var i = 0; while (i < n) { borrow var cur = list.head; while (cur != null) { cur = cur.next }; i = i + 1 } }",
        "fun f(list: List1): Unit { borrow var a = list.head; borrow var b = list.other; a = b; b = list.head; peek(a); peek(b) }",
        "fun f(list: List1): Unit { borrow val same = list; borrow var cur = list.head; cur = same.other; peek(cur) }",
        "fun f(list: List1, node: Node): Int { borrow var n: Int = node.value; n = node.value; return n }",
        "fun f(inout list: List1): Unit { while (pick(true)) { borrow var cur = list.head; cur = list.other; list.head = null } }",
        "fun f(inout list: List1): Unit { borrow var cur = list.head; if (pick(true)) { cur = list.other }; list.head = null }",
    ] {
        let (shadow, k02) = compare(function);
        assert_eq!(
            shadow,
            ShadowOutcome::Agree { rejected: false },
            "{function}"
        );
        assert!(
            matches!(k02, K02Outcome::AgreeAcceptedAndCleanup { .. }),
            "{function}: {k02:?}"
        );
    }
}

#[test]
fn rejected_cursor_programs_agree_with_the_kernel() {
    for function in [
        "fun f(a: List1, b: List1): Unit { borrow var cur = a.head; cur = b.head; peek(cur) }",
        "fun f(own a: List1, b: List1): Unit { borrow var cur = a.head; while (cur != null) { cur = b.other } }",
        "fun f(own a: List1, own b: List1): Unit { borrow var cur = a.head; borrow val n = b.head; cur = n; peek(cur) }",
        "fun f(a: List1, b: List1): Unit { borrow var cur = a.head; cur = after(b.head, 1); peek(cur) }",
        "fun f(): Unit { var list = make(); borrow var cur = list.head; list.count = 1; peek(cur) }",
        "fun f(): Unit { var list = make(); borrow var cur = list.head; touch(&list); peek(cur) }",
        "fun f(): Unit { var list = make(); borrow var cur = list.head; eat(list); peek(cur) }",
        "fun f(): Unit { var list = make(); borrow var cur = list.head; while (cur != null) { cur = cur.next; list.count = 1 } }",
        "fun f(): Unit { var list = make(); borrow var cur = list.head; borrow val old = cur; cur = list.other; list.head = null; peek(old) }",
        "fun f(): Unit { var list = make(); borrow var cur = list.head; cur = after(cur, touch(&list)); peek(cur) }",
        "fun f(own list: List1): Unit { eat(list); borrow var cur = list.head; peek(cur) }",
        "fun f(list: List1): Unit { borrow var cur = list.head; eatNode(cur) }",
    ] {
        let (shadow, k02) = compare(function);
        assert_eq!(
            shadow,
            ShadowOutcome::Agree { rejected: true },
            "{function}"
        );
        assert!(
            !format!("{k02:?}").contains("Differs"),
            "{function}: {k02:?}"
        );
    }
}

#[test]
fn unprojected_cursor_sources_are_reported_out_of_scope() {
    for function in [
        "fun f(list: List1): Unit { borrow var cur: Node? = list.head; cur = null; peek(cur) }",
        "fun f(list: List1): Unit { borrow var cur = list.head; cur = make().head; peek(cur) }",
    ] {
        let (shadow, _) = compare(function);
        assert!(
            matches!(shadow, ShadowOutcome::OutOfScope { .. }),
            "{function}: {shadow:?}"
        );
    }
}

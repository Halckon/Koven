use super::assert_both_native_entries;

#[test]
fn recursive_class_handle_keeps_stack_pushes_and_drops_the_chain_in_order() {
    assert_both_native_entries(
        r#"class Node(val item: Int, var next: Node?) {
    deinit() { println("drop ${this.item}") }
}

class Stack(var top: Node?, var count: Int) {
    inout fun push(item: Int): Unit {
        val rest = replace(&this.top, null)
        this.top = Node(item, rest)
        this.count = this.count + 1
    }
}

fun main(): Unit {
    val stack = Stack(null, 0)
    for (i in 1..3) { stack.push(i * 10) }
    println("stack ${stack.count}")
}
"#,
        b"stack 3\ndrop 30\ndrop 20\ndrop 10\n",
    );
}

#[test]
fn named_recursive_class_owner_borrows_through_the_nullable_call_abi() {
    assert_both_native_entries(
        r#"class Node(val v: Int, val next: Node?) {
    deinit() { println("drop ${this.v}") }
}

fun sum(n: Node?): Int { if (n == null) { return 0 }; return 1 }

fun main(): Unit {
    val l = Node(1, Node(2, null))
    if (sum(l) == 1) { println("present") }
    if (sum(l) == 1) { println("again") }
    val empty: Node? = null
    if (sum(empty) == 0) { println("empty") }
    if (l.v == 1) { println("live") }
}
"#,
        b"present\nagain\nempty\nlive\ndrop 1\ndrop 2\n",
    );
}

#[test]
fn shared_recursive_field_if_keeps_the_lexical_owner() {
    assert_both_native_entries(
        r#"class Node(val v: Int, val next: Node?) {
    deinit() { println("drop ${this.v}") }
}
fun read(n: Node): Int {
    borrow val nx = n.next
    if (nx != null) { return nx.v }
    return 0
}

fun main(): Unit {
    val full = Node(1, Node(2, null))
    val empty = Node(3, null)
    println("${read(full)}")
    println("${read(empty)}")
}
"#,
        b"2\n0\ndrop 3\ndrop 1\ndrop 2\n",
    );
}

#[test]
fn recursive_field_if_does_not_narrow_another_roots_loan() {
    use std::{ffi::OsStr, fs};

    let directory = super::TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(
        &source,
        r#"class Node(val v: Int, val next: Node?) {}
fun read(n: Node, peer: Node): Int {
    borrow val nx = n.next
    borrow val other = peer.next
    if (nx != null) { return other.v }
    return 0
}
fun main(): Unit {
    println("${read(Node(1, null), Node(2, null))}")
}
"#,
    )
    .expect("source write");
    let checked = super::run([OsStr::new("check"), source.as_os_str()]);
    assert!(!checked.status.success(), "{checked:?}");
    assert!(
        String::from_utf8_lossy(&checked.stderr)
            .contains("member access requires a non-null receiver"),
        "{checked:?}"
    );
}

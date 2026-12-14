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
fn shared_recursive_field_when_reborrows_only_on_the_present_edge() {
    assert_both_native_entries(
        r#"class Node(val v: Int, val next: Node?) {
    deinit() { println("drop ${this.v}") }
}

fun child(borrow n: Node): Unit { println("child ${n.v}") }

fun read(borrow n: Node): Unit {
    borrow val next = n.next
    when (next) {
        null -> println("empty")
        else -> child(next)
    }
    println("root ${n.v}")
}

fun main(): Unit {
    val l = Node(1, Node(2, null))
    val r = Node(3, null)
    read(l)
    read(r)
}
"#,
        b"child 2\nroot 1\nempty\nroot 3\ndrop 3\ndrop 1\ndrop 2\n",
    );
}

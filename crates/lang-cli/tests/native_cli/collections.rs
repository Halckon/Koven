//! `koven.collections` 纯 Koven 试点集合的端到端原生 CLI 回归测试。
use super::assert_both_native_entries;

#[test]
fn union_find_merges_compresses_and_counts_components() {
    assert_both_native_entries(
        r#"import koven.collections.unionFind
fun main(): Unit {
    var uf = unionFind(6)
    val u1 = uf.union(0, 1)
    val u2 = uf.union(1, 2)
    val u3 = uf.union(0, 2)
    val u4 = uf.union(3, 4)
    val u5 = uf.union(4, 5)
    println("${u1} ${u2} ${u3} ${u4} ${u5} ${uf.size()} ${uf.componentCount()} ${uf.connected(0, 2)} ${uf.connected(0, 3)} ${uf.connected(3, 5)}")
}
"#,
        b"true true false true true 6 2 true false true\n",
    );
}

#[test]
fn deque_handles_wraparound_growth_and_move_only_deinit() {
    assert_both_native_entries(
        r#"import koven.collections.Deque
import koven.collections.deque
class Token(val id: Int) {
    deinit() { println("D${this.id}") }
}
fun main(): Unit {
    var dq: Deque<Token> = deque<Token>()
    val e0 = dq.popFront()
    val e1 = dq.popBack()
    val e0Id = if (e0 != null) e0.id else -1
    val e1Id = if (e1 != null) e1.id else -1
    var i = 0
    while (i < 10) {
        dq.pushBack(Token(i))
        i = i + 1
    }
    dq.pushFront(Token(99))
    val f = dq.popFront()
    val b = dq.popBack()
    val fId = if (f != null) f.id else -1
    val bId = if (b != null) b.id else -1
    println("${e0Id} ${e1Id} ${fId} ${bId} ${dq.size()} ${dq.isEmpty()}")
}
"#,
        b"-1 -1 99 9 9 false\nD9\nD99\nD8\nD7\nD6\nD5\nD4\nD3\nD2\nD1\nD0\n",
    );
}

#[test]
fn int_min_heap_pops_in_ascending_order_and_handles_empty() {
    assert_both_native_entries(
        r#"import koven.collections.intMinHeap
fun main(): Unit {
    var h = intMinHeap()
    val emptyPeek = h.peek() ?: -1
    val emptyPop = h.pop() ?: -1
    h.push(5)
    h.push(2)
    h.push(8)
    h.push(1)
    h.push(2)
    h.push(3)
    val top = h.peek() ?: -1
    val p0 = h.pop() ?: -1
    val p1 = h.pop() ?: -1
    val p2 = h.pop() ?: -1
    val p3 = h.pop() ?: -1
    val p4 = h.pop() ?: -1
    val p5 = h.pop() ?: -1
    val p6 = h.pop() ?: -1
    println("${emptyPeek} ${emptyPop} ${top} ${p0} ${p1} ${p2} ${p3} ${p4} ${p5} ${p6} ${h.isEmpty()}")
}
"#,
        b"-1 -1 1 1 2 2 3 5 8 -1 true\n",
    );
}

//! `koven.collections` 纯 Koven 集合的端到端原生 CLI 回归测试。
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
fn min_and_max_heaps_support_int_and_string_comparable_types() {
    assert_both_native_entries(
        r#"import koven.collections.MinHeap
import koven.collections.minHeap
import koven.collections.MaxHeap
import koven.collections.maxHeap
fun main(): Unit {
    var minH: MinHeap<Int> = minHeap<Int>()
    val emptyPop = minH.pop() ?: -1
    minH.push(5)
    minH.push(2)
    minH.push(8)
    minH.push(1)
    minH.push(2)
    minH.push(3)
    println("${emptyPop} ${minH.pop() ?: -1} ${minH.pop() ?: -1} ${minH.pop() ?: -1} ${minH.pop() ?: -1} ${minH.pop() ?: -1} ${minH.pop() ?: -1} ${minH.pop() ?: -1} ${minH.isEmpty()}")

    var minS: MinHeap<String> = minHeap<String>()
    minS.push("pear")
    minS.push("apple")
    minS.push("banana")
    println("${minS.pop() ?: "-"} ${minS.pop() ?: "-"} ${minS.pop() ?: "-"}")

    var maxH: MaxHeap<Int> = maxHeap<Int>()
    maxH.push(5)
    maxH.push(2)
    maxH.push(8)
    maxH.push(1)
    maxH.push(8)
    maxH.push(3)
    println("${maxH.pop() ?: -1} ${maxH.pop() ?: -1} ${maxH.pop() ?: -1} ${maxH.pop() ?: -1} ${maxH.pop() ?: -1} ${maxH.pop() ?: -1} ${maxH.pop() ?: -1} ${maxH.isEmpty()}")

    var maxS: MaxHeap<String> = maxHeap<String>()
    maxS.push("pear")
    maxS.push("apple")
    maxS.push("banana")
    println("${maxS.pop() ?: "-"} ${maxS.pop() ?: "-"} ${maxS.pop() ?: "-"}")
}
"#,
        b"-1 1 2 2 3 5 8 -1 true\napple banana pear\n8 8 5 3 2 1 -1 true\npear banana apple\n",
    );
}

#[test]
fn bit_set_handles_multi_word_set_clear_flip_and_pop_count() {
    assert_both_native_entries(
        r#"import koven.collections.bitSet
fun main(): Unit {
    var bs = bitSet(130)
    bs.set(0)
    bs.set(63)
    bs.set(64)
    bs.set(129)
    bs.set(130)
    val c1 = bs.popCount()
    bs.clear(63)
    bs.clear(63)
    bs.flip(64)
    bs.flip(10)
    val c2 = bs.popCount()
    println("${bs.bitCount()} ${c1} ${c2} ${bs.test(0)} ${bs.test(10)} ${bs.test(63)} ${bs.test(64)} ${bs.test(129)} ${bs.test(130)}")
    bs.clearAll()
    println("${bs.popCount()} ${bs.test(0)}")
}
"#,
        b"130 4 3 true true false false true false\n0 false\n",
    );
}

#[test]
fn ring_buffer_wraps_rejects_full_clears_and_drops_move_only() {
    assert_both_native_entries(
        r#"import koven.collections.RingBuffer
import koven.collections.ringBuffer
class Token(val id: Int) {
    deinit() { println("D${this.id}") }
}
fun main(): Unit {
    var rb: RingBuffer<Int> = ringBuffer<Int>(3)
    val p1 = rb.push(10)
    val p2 = rb.push(20)
    val p3 = rb.push(30)
    val p4 = rb.push(40)
    val a = rb.pop() ?: -1
    val p5 = rb.push(50)
    println("${p1} ${p2} ${p3} ${p4} ${p5} ${a} ${rb.isFull()} ${rb.pop() ?: -1} ${rb.pop() ?: -1} ${rb.pop() ?: -1} ${rb.pop() ?: -1} ${rb.isEmpty()}")

    var rbt: RingBuffer<Token> = ringBuffer<Token>(2)
    val ok1 = rbt.push(Token(1))
    val ok2 = rbt.push(Token(2))
    val ok3 = rbt.push(Token(3))
    rbt.clear()
    println("${ok1} ${ok2} ${ok3} ${rbt.size()} ${rbt.isEmpty()} ${rbt.capacity()}")
}
"#,
        b"true true true false true 10 true 20 30 50 -1 true\nD3\nD1\nD2\ntrue true false 0 true 2\n",
    );
}

#[test]
fn stack_and_queue_preserve_order_and_move_only_deinit() {
    assert_both_native_entries(
        r#"import koven.collections.Stack
import koven.collections.stack
import koven.collections.Queue
import koven.collections.queue
class Token(val id: Int) {
    deinit() { println("D${this.id}") }
}
fun main(): Unit {
    var st: Stack<Token> = stack<Token>()
    st.push(Token(1))
    st.push(Token(2))
    val s1 = st.pop()
    val s1Id = if (s1 != null) s1.id else -1

    var q: Queue<Token> = queue<Token>()
    q.enqueue(Token(10))
    q.enqueue(Token(20))
    val q1 = q.dequeue()
    val q1Id = if (q1 != null) q1.id else -1
    println("${s1Id} ${st.size()} ${q1Id} ${q.size()}")
}
"#,
        b"2 1 10 1\nD10\nD20\nD2\nD1\n",
    );
}

#[test]
fn int_fenwick_tree_computes_prefix_and_range_sums() {
    assert_both_native_entries(
        r#"import koven.collections.intFenwickTree
fun main(): Unit {
    var ft = intFenwickTree(6)
    ft.add(0, 3)
    ft.add(1, 2)
    ft.add(2, -1)
    ft.add(3, 6)
    ft.add(4, 5)
    ft.add(5, 4)
    println("${ft.size()} ${ft.prefixSum(0)} ${ft.prefixSum(3)} ${ft.prefixSum(6)} ${ft.rangeSum(1, 4)} ${ft.rangeSum(4, 2)}")
    ft.add(2, 10)
    println("${ft.rangeSum(1, 4)} ${ft.prefixSum(100)}")
}
"#,
        b"6 0 4 19 7 0\n17 29\n",
    );
}

#[test]
fn int_lru_cache_evicts_updates_and_removes() {
    assert_both_native_entries(
        r#"import koven.collections.intLruCache
fun main(): Unit {
    var lru = intLruCache(2)
    lru.put(1, 10)
    lru.put(2, 20)
    val g1 = lru.get(1) ?: -1
    lru.put(3, 30)
    val g2 = lru.get(2) ?: -1
    lru.put(1, 100)
    val r3 = lru.remove(3) ?: -1
    lru.put(4, 40)
    println("${g1} ${g2} ${r3} ${lru.get(1) ?: -1} ${lru.get(4) ?: -1} ${lru.containsKey(2)} ${lru.size()} ${lru.cap()}")
}
"#,
        b"10 -1 30 100 40 false 2 2\n",
    );
}

#[test]
fn int_segment_tree_supports_point_updates_and_range_sums() {
    assert_both_native_entries(
        r#"import koven.collections.intSegmentTree
fun main(): Unit {
    var st = intSegmentTree(6)
    st.set(0, 3)
    st.set(1, 2)
    st.set(2, -1)
    st.set(3, 6)
    st.set(4, 5)
    st.set(5, 4)
    println("${st.size()} ${st.get(2)} ${st.rangeSum(0, 6)} ${st.rangeSum(1, 4)} ${st.rangeSum(4, 2)}")
    st.add(2, 10)
    st.set(5, 1)
    println("${st.get(2)} ${st.rangeSum(1, 4)} ${st.rangeSum(0, 10)}")
}
"#,
        b"6 -1 19 7 0\n9 17 26\n",
    );
}

#[test]
fn hash_set_and_counter_support_int_and_string_keys() {
    assert_both_native_entries(
        r#"import koven.collections.HashSet
import koven.collections.hashSet
import koven.collections.Counter
import koven.collections.counter
fun main(): Unit {
    var hs: HashSet<Int> = hashSet<Int>()
    val a1 = hs.add(10)
    val a2 = hs.add(10)
    val a3 = hs.add(20)
    println("${a1} ${a2} ${a3} ${hs.size()} ${hs.contains(10)} ${hs.remove(10)} ${hs.size()}")

    var hss: HashSet<String> = hashSet<String>()
    val sa1 = hss.add("alpha")
    val sa2 = hss.add("alpha")
    println("${sa1} ${sa2} ${hss.contains("alpha")} ${hss.remove("alpha")} ${hss.isEmpty()}")

    var c: Counter<String> = counter<String>()
    val c1 = c.add("x", 2)
    val c2 = c.add("x", 3)
    val c3 = c.add("y", 1)
    val c4 = c.add("x", -10)
    println("${c1} ${c2} ${c3} ${c4} ${c.get("x")} ${c.get("y")} ${c.size()} ${c.total()}")
    val ry = c.remove("y")
    println("${ry} ${c.size()} ${c.total()} ${c.isEmpty()}")
}
"#,
        b"true false true 2 true true 1\ntrue false true true true\n2 5 1 0 0 1 1 1\n1 0 0 true\n",
    );
}

#[test]
fn int_sparse_table_answers_o1_range_min_queries() {
    assert_both_native_entries(
        r#"import koven.collections.intSparseTable
fun main(): Unit {
    var vals: MutableList<Int> = mutableListOf(7, 2, 3, 0, 5, 10, 3, 12, 18)
    val st = intSparseTable(vals)
    println("${st.size()} ${st.rangeMin(0, 4)} ${st.rangeMin(4, 7)} ${st.rangeMin(7, 9)} ${st.rangeMin(1, 3)} ${st.rangeMin(0, 9)} ${st.rangeMin(5, 5)}")
}
"#,
        b"9 0 3 12 2 0 0\n",
    );
}

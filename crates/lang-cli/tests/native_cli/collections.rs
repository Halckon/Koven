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
fn tree_set_maintains_red_black_invariants_for_int_and_string() {
    assert_both_native_entries(
        r#"import koven.collections.TreeSet
import koven.collections.treeSet
fun main(): Unit {
    var ts: TreeSet<Int> = treeSet<Int>()
    var i = 0
    var valid = true
    while (i < 20) {
        val inserted = ts.insert(i)
        if (!inserted || !ts.isValidRedBlack()) {
            valid = false
        }
        i = i + 1
    }
    val dup = ts.insert(7)
    val rmMissing = ts.remove(99)
    var j = 0
    while (j < 20) {
        if (j % 2 == 0) {
            val removed = ts.remove(j)
            if (!removed || !ts.isValidRedBlack()) {
                valid = false
            }
        }
        j = j + 1
    }
    println("${valid} ${dup} ${rmMissing} ${ts.size()} ${ts.contains(6)} ${ts.contains(7)} ${ts.contains(19)} ${ts.isValidRedBlack()}")

    var s: TreeSet<String> = treeSet<String>()
    val s1 = s.insert("mango")
    val s2 = s.insert("apple")
    val s3 = s.insert("pear")
    val s4 = s.insert("banana")
    val s5 = s.insert("kiwi")
    val sr = s.remove("apple")
    val sOk = s1 && s2 && s3 && s4 && s5 && sr && s.isValidRedBlack()
    println("${sOk} ${s.size()} ${s.contains("apple")} ${s.contains("banana")} ${s.contains("pear")}")
}
"#,
        b"true false false 10 false true true true\ntrue 4 false true true\n",
    );
}

#[test]
fn tree_map_supports_move_only_values_and_red_black_invariants() {
    assert_both_native_entries(
        r#"import koven.collections.TreeMap
import koven.collections.treeMap
class Token(val id: Int) {
    deinit() { println("D${this.id}") }
}
fun main(): Unit {
    var tm: TreeMap<String, Token> = treeMap<String, Token>()
    val p1 = tm.put("b", Token(2))
    val p2 = tm.put("a", Token(1))
    val p3 = tm.put("c", Token(3))
    val oldB = tm.put("b", Token(20))
    val oldBId = if (oldB != null) oldB.id else -1
    val p1Null = p1 == null
    val p2Null = p2 == null
    val p3Null = p3 == null
    val rmA = tm.remove("a")
    val rmAId = if (rmA != null) rmA.id else -1
    val rmMissing = tm.remove("z") == null
    println("${p1Null} ${p2Null} ${p3Null} ${oldBId} ${rmAId} ${rmMissing} ${tm.size()} ${tm.containsKey("a")} ${tm.containsKey("b")} ${tm.containsKey("c")} ${tm.isValidRedBlack()}")
}
"#,
        b"true true true 2 1 true 2 false true true true\nD1\nD2\nD3\nD20\n",
    );
}

#[test]
fn trie_supports_unicode_insert_search_and_prefix_counts() {
    assert_both_native_entries(
        r#"import koven.collections.trie
fun main(): Unit {
    var tr = trie()
    val a1 = tr.insert("app")
    val a2 = tr.insert("apple")
    val a3 = tr.insert("app")
    val a4 = tr.insert("中文")
    val a5 = tr.insert("中文测试")
    val emptyBefore = tr.countWithPrefix("")
    val a6 = tr.insert("")
    val a7 = tr.insert("")
    println("${a1} ${a2} ${a3} ${a4} ${a5} ${emptyBefore} ${a6} ${a7} ${tr.size()} ${tr.countWithPrefix("")} ${tr.contains("")} ${tr.contains("app")} ${tr.contains("ap")} ${tr.startsWith("ap")} ${tr.countWithPrefix("app")} ${tr.countWithPrefix("中文")} ${tr.countWithPrefix("无")}")
}
"#,
        b"true true false true true 4 true false 5 5 true true false true 2 2 0\n",
    );
}

#[test]
fn priority_queue_supports_static_cmp_policy_and_move_only_tasks() {
    assert_both_native_entries(
        r#"import koven.collections.Cmp
import koven.collections.priorityQueue
class Task(val name: String, val pri: Int) {
    deinit() { println("D${this.name}") }
}
object TaskCmp : Cmp<Task> {
    override borrow fun compare(a: Task, b: Task): Int = a.pri - b.pri
}
fun main(): Unit {
    var pq = priorityQueue<Task, TaskCmp>(TaskCmp)
    pq.push(Task("low", 30))
    pq.push(Task("high", 10))
    pq.push(Task("mid", 20))
    val t1 = pq.pop()
    val t2 = pq.pop()
    val t3 = pq.pop()
    val empty = pq.pop() == null
    if (t1 != null && t2 != null && t3 != null) {
        println("${t1.name}:${t2.name}:${t3.name}:${empty}:${pq.isEmpty()}")
    }
}
"#,
        b"high:mid:low:true:true\nDlow\nDmid\nDhigh\n",
    );
}

#[test]
fn fenwick_tree_and_segment_tree_support_static_group_and_monoid_policies() {
    assert_both_native_entries(
        r#"import koven.collections.AbelianGroup
import koven.collections.Monoid
import koven.collections.fenwickTree
import koven.collections.segmentTree
object IntSumGroup : AbelianGroup<Int> {
    override borrow fun identity(): Int = 0
    override borrow fun combine(a: Int, b: Int): Int = a + b
    override borrow fun invert(a: Int): Int = 0 - a
}
object IntSumMonoid : Monoid<Int> {
    override borrow fun identity(): Int = 0
    override borrow fun combine(a: Int, b: Int): Int = a + b
}
object StringConcatMonoid : Monoid<String> {
    override borrow fun identity(): String = ""
    override borrow fun combine(a: String, b: String): String = a + b
}
fun main(): Unit {
    var ft = fenwickTree<Int, IntSumGroup>(5, IntSumGroup)
    ft.add(0, 1)
    ft.add(1, 2)
    ft.add(2, 3)
    ft.add(3, 4)
    ft.add(4, 5)
    println("${ft.size()}:${ft.prefixSum(2)}:${ft.rangeSum(1, 3)}")

    var st = segmentTree<Int, IntSumMonoid>(5, IntSumMonoid)
    st.set(0, 1)
    st.set(1, 2)
    st.set(2, 3)
    st.set(3, 4)
    st.set(4, 5)
    println("${st.size()}:${st.query(1, 3)}")

    var sst = segmentTree<String, StringConcatMonoid>(3, StringConcatMonoid)
    sst.set(0, "a")
    sst.set(1, "b")
    sst.set(2, "c")
    println(sst.query(0, 2))
}
"#,
        b"5:6:9\n5:9\nabc\n",
    );
}

#[test]
fn sparse_table_and_heap_with_top_work_with_static_policies() {
    assert_both_native_entries(
        r#"import koven.collections.Cmp
import koven.collections.IdempotentMonoid
import koven.collections.maxHeap
import koven.collections.minHeap
import koven.collections.priorityQueue
import koven.collections.sparseTable
object IntMinMonoid : IdempotentMonoid<Int> {
    override borrow fun identity(): Int = 2147483647
    override borrow fun combine(a: Int, b: Int): Int = if (a <= b) a else b
}
object StrMinMonoid : IdempotentMonoid<String> {
    override borrow fun identity(): String = "~"
    override borrow fun combine(a: String, b: String): String = if (a < b) a + "" else b + ""
}
object IntDescCmp : Cmp<Int> {
    override borrow fun compare(a: Int, b: Int): Int = b - a
}
fun main(): Unit {
    var nums: MutableList<Int> = mutableListOf()
    nums.add(5)
    nums.add(2)
    nums.add(8)
    nums.add(1)
    nums.add(9)
    nums.add(3)
    val st = sparseTable<Int, IntMinMonoid>(nums, IntMinMonoid)
    println("${st.size()}:${st.query(0, 2)}:${st.query(1, 4)}:${st.query(4, 5)}:${st.query(0, 5)}")

    var words: MutableList<String> = mutableListOf()
    words.add("pear")
    words.add("apple")
    words.add("mango")
    val wst = sparseTable<String, StrMinMonoid>(words, StrMinMonoid)
    println("${wst.query(0, 1)}:${wst.query(1, 2)}:${wst.query(0, 2)}")

    var minH = minHeap<String>()
    val minEmpty = minH.withTop({ v -> println(v) })
    minH.push("beta")
    minH.push("alpha")
    val minOk = minH.withTop({ v -> println("min:${v}") })

    var maxH = maxHeap<String>()
    maxH.push("alpha")
    maxH.push("zeta")
    val maxOk = maxH.withTop({ v -> println("max:${v}") })

    var pq = priorityQueue<Int, IntDescCmp>(IntDescCmp)
    pq.push(10)
    pq.push(30)
    pq.push(20)
    val pqOk = pq.withTop({ v -> println("pq:${v}") })

    println("${minEmpty}:${minOk}:${maxOk}:${pqOk}")
}
"#,
        b"6:2:1:3:1\napple:apple:apple\nmin:alpha\nmax:zeta\npq:30\nfalse:true:true:true\n",
    );
}

#[test]
fn union_find_clamps_negative_capacity() {
    assert_both_native_entries(
        r#"import koven.collections.unionFind
fun main(): Unit {
    val uf = unionFind(-1)
    println("${uf.size()}:${uf.componentCount()}")
}
"#,
        b"0:0\n",
    );
}

#[test]
fn tree_set_and_map_match_reference_model_across_mixed_mutations() {
    assert_both_native_entries(
        r#"import koven.collections.TreeMap
import koven.collections.TreeSet
import koven.collections.treeMap
import koven.collections.treeSet
fun main(): Unit {
    var ts: TreeSet<Int> = treeSet<Int>()
    var tm: TreeMap<Int, Int> = treeMap<Int, Int>()
    var refPresent: MutableList<Boolean> = mutableListOf()
    var refVal: MutableList<Int> = mutableListOf()
    var k = 0
    while (k < 20) {
        refPresent.add(false)
        refVal.add(0)
        k = k + 1
    }

    var seq: MutableList<Int> = mutableListOf()
    seq.add(10)
    seq.add(5)
    seq.add(15)
    seq.add(2)
    seq.add(7)
    seq.add(12)
    seq.add(18)
    seq.add(1)
    seq.add(6)
    seq.add(8)
    seq.add(11)
    seq.add(14)
    seq.add(19)
    seq.add(0)
    seq.add(13)

    var ok = true
    var i = 0
    while (i < seq.size) {
        val key = seq[i]
        val v = i * 3 + 1
        val insOk = ts.insert(key) == !refPresent[key]
        val old = tm.put(key, v)
        val mapOk = if (refPresent[key]) (old != null && old == refVal[key]) else (old == null)
        refPresent[key] = true
        refVal[key] = v
        ok = ok && insOk && mapOk && ts.isValidRedBlack() && tm.isValidRedBlack()
        i = i + 1
    }

    var del: MutableList<Int> = mutableListOf()
    del.add(10)
    del.add(5)
    del.add(15)
    del.add(9)
    del.add(0)
    del.add(18)
    del.add(7)
    del.add(14)
    del.add(1)

    i = 0
    while (i < del.size) {
        val key = del[i]
        val rmS = ts.remove(key) == refPresent[key]
        val rmM = tm.remove(key)
        val mapOk = if (refPresent[key]) (rmM != null && rmM == refVal[key]) else (rmM == null)
        refPresent[key] = false
        ok = ok && rmS && mapOk && ts.isValidRedBlack() && tm.isValidRedBlack()
        i = i + 1
    }

    var refCount = 0
    k = 0
    while (k < 20) {
        if (refPresent[k]) {
            refCount = refCount + 1
        }
        ok = ok && (ts.contains(k) == refPresent[k]) && (tm.containsKey(k) == refPresent[k])
        k = k + 1
    }
    println("${ok}:${ts.size()}:${tm.size()}:${refCount}")
}
"#,
        b"true:7:7:7\n",
    );
}

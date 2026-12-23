use super::assert_both_native_entries;

#[test]
fn nullable_container_and_map_safe_size() {
    let source = r#"
fun nonNullListSize(xs: List<Int>): Int = xs?.size ?: -1

fun main() {
    val xs = listOf(1, 2, 3)
    val ms = mutableListOf(4, 5)
    val arr = arrayOf(6, 7, 8, 9)
    val m = mapOf(Pair("k", 1))
    var mm = mutableMapOf<String, Int>()
    mm["x"] = 10
    mm["y"] = 20

    val l1: List<Int>? = xs
    val l2: List<Int>? = null
    val ml1: MutableList<Int>? = ms
    val ml2: MutableList<Int>? = null
    val a1: Array<Int>? = arr
    val a2: Array<Int>? = null
    val m1: Map<String, Int>? = m
    val m2: Map<String, Int>? = null
    val mm1: MutableMap<String, Int>? = mm
    val mm2: MutableMap<String, Int>? = null

    println("${l1?.size ?: -1}")
    println("${l2?.size ?: -1}")
    println("${ml1?.size ?: -1}")
    println("${ml2?.size ?: -1}")
    println("${a1?.size ?: -1}")
    println("${a2?.size ?: -1}")
    println("${m1?.size ?: -1}")
    println("${m2?.size ?: -1}")
    println("${mm1?.size ?: -1}")
    println("${mm2?.size ?: -1}")
    println("${nonNullListSize(listOf(10, 20, 30))}")
}
"#;
    assert_both_native_entries(source, b"3\n-1\n2\n-1\n4\n-1\n1\n-1\n2\n-1\n3\n");
}

#[test]
fn nullable_container_and_map_local_safe_size() {
    let source = r#"
fun localSafeSizes(flag: Boolean): Int {
    val xs: List<Int>? = if (flag) listOf(10, 20, 30) else null
    val m: Map<String, Int>? = if (flag) mapOf(Pair("a", 1), Pair("b", 2)) else null
    return (xs?.size ?: 0) + (m?.size ?: 0)
}

fun main() {
    println("${localSafeSizes(true)}")
    println("${localSafeSizes(false)}")
}
"#;
    assert_both_native_entries(source, b"5\n0\n");
}

#[test]
fn nullable_container_and_map_borrowed_param_safe_size() {
    let source = r#"
fun listSize(xs: List<Int>?): Int = xs?.size ?: -1
fun mutListSize(xs: MutableList<Int>?): Int = xs?.size ?: -1
fun arraySize(xs: Array<Int>?): Int = xs?.size ?: -1
fun mapSize(m: Map<String, Int>?): Int = m?.size ?: -1
fun mutMapSize(m: MutableMap<String, Int>?): Int = m?.size ?: -1

fun main() {
    val xs: List<Int>? = listOf(1, 2, 3)
    val xsNull: List<Int>? = null
    val ms: MutableList<Int>? = mutableListOf(4, 5)
    val msNull: MutableList<Int>? = null
    val arr: Array<Int>? = arrayOf(6, 7, 8, 9)
    val arrNull: Array<Int>? = null
    val m: Map<String, Int>? = mapOf(Pair("k", 1))
    val mNull: Map<String, Int>? = null
    val mm: MutableMap<String, Int>? = mutableMapOf(Pair("a", 1), Pair("b", 2))
    val mmNull: MutableMap<String, Int>? = null

    println("${listSize(xs)}")
    println("${listSize(xsNull)}")
    println("${listSize(null)}")
    println("${mutListSize(ms)}")
    println("${mutListSize(msNull)}")
    println("${arraySize(arr)}")
    println("${arraySize(arrNull)}")
    println("${mapSize(m)}")
    println("${mapSize(mNull)}")
    println("${mapSize(null)}")
    println("${mutMapSize(mm)}")
    println("${mutMapSize(mmNull)}")
}
"#;
    assert_both_native_entries(
        source,
        b"3\n-1\n-1\n2\n-1\n4\n-1\n1\n-1\n-1\n2\n-1\n",
    );
}

#[test]
fn nullable_string_safe_length_and_is_empty() {
    let source = r#"
fun strLen(s: String?): Int = s?.length ?: -1
fun strEmpty(s: String?): Boolean = s?.isEmpty() ?: true
fun nonNullLen(s: String): Int = s?.length ?: -1
fun nonNullEmpty(s: String): Boolean = s?.isEmpty() ?: true

fun main() {
    val a: String? = "hi"
    val b: String? = ""
    val c: String? = "中"
    val d: String? = null

    println("${a?.length ?: -1}")
    println("${b?.length ?: -1}")
    println("${c?.length ?: -1}")
    println("${d?.length ?: -1}")
    println("${a?.isEmpty() ?: true}")
    println("${b?.isEmpty() ?: true}")
    println("${d?.isEmpty() ?: true}")

    println("${strLen(a)}")
    println("${strLen(b)}")
    println("${strLen(c)}")
    println("${strLen(d)}")
    println("${strLen(null)}")
    println("${strEmpty(a)}")
    println("${strEmpty(b)}")
    println("${strEmpty(d)}")
    println("${strEmpty(null)}")

    println("${nonNullLen("abc")}")
    println("${nonNullEmpty("")}")
    println("${nonNullEmpty("x")}")
}
"#;
    assert_both_native_entries(
        source,
        b"2\n0\n3\n-1\nfalse\ntrue\ntrue\n2\n0\n3\n-1\n-1\nfalse\ntrue\ntrue\ntrue\n3\ntrue\nfalse\n",
    );
}

#[test]
fn nullable_integer_range_safe_size() {
    let source = r#"
fun intRangeSize(r: IntRange?): Int = r?.size ?: -1
fun longRangeSize(r: LongRange?): Long = r?.size ?: -1L
fun nonNullIntRangeSize(r: IntRange): Int = r?.size ?: -1

fun main() {
    val r1: IntRange? = 1..5
    val r2: IntRange? = 1..<5
    val r3: IntRange? = 5..1
    val r4: IntRange? = null
    val l1: LongRange? = 10L..13L
    val l2: LongRange? = 10L..<13L
    val l3: LongRange? = 10L..<10L
    val l4: LongRange? = null

    println("${r1?.size ?: -1}")
    println("${r2?.size ?: -1}")
    println("${r3?.size ?: -1}")
    println("${r4?.size ?: -1}")
    println("${l1?.size ?: -1L}")
    println("${l2?.size ?: -1L}")
    println("${l3?.size ?: -1L}")
    println("${l4?.size ?: -1L}")

    println("${intRangeSize(r1)}")
    println("${intRangeSize(r3)}")
    println("${intRangeSize(null)}")
    println("${longRangeSize(l1)}")
    println("${longRangeSize(l3)}")
    println("${longRangeSize(null)}")
    println("${nonNullIntRangeSize(2..4)}")
}
"#;
    assert_both_native_entries(
        source,
        b"5\n4\n0\n-1\n4\n3\n0\n-1\n5\n0\n-1\n4\n0\n-1\n3\n",
    );
}

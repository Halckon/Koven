//! SPEC-0968 非空 `mapOf(p1, ..., pn)` / `mutableMapOf(...)` 的原生运行期语义（E3 Refine 层）。
//! 每例都经单文件与项目两个入口构建运行，逐字节断言实际的求值、插入与析构顺序，而不只比较最终 Map 内容。
use super::assert_both_native_entries;

#[test]
fn copyable_pair_keeps_its_key_and_value_when_a_later_argument_rebinds_it() {
    assert_both_native_entries(
        r#"fun write(inout p: Pair<Int, Int>): Pair<Int, Int> { p = 1 to 7; return 2 to 8 }
fun main() {
    var p = 0 to 5
    val xs = mapOf((p), write(&p))
    for ((k, v) in xs) { println("${k}=${v}") }
    p = 3 to 9
    val ys = mutableMapOf(p, write(&p))
    for ((k, v) in ys) { println("${k}=${v}") }
}
"#,
        b"0=5\n2=8\n3=9\n2=8\n",
    );
}

#[test]
fn copyable_key_is_fixed_before_the_value_for_both_put_and_index_assignment() {
    assert_both_native_entries(
        r#"fun write(inout i: Int): Int { i = 1; return 7 }
fun main() {
    var i = 0
    var xs = mutableMapOf<Int, Int>()
    xs[i] = write(&i)
    println("${xs.contains(0)} ${xs.contains(1)} ${i}")
    i = 0
    var ys = mutableMapOf<Int, Int>()
    ys.put((i), write(&i))
    println("${ys.contains(0)} ${ys.contains(1)} ${i}")
}
"#,
        b"true false 1\ntrue false 1\n",
    );
}

/// 实参全部从左到右求值后才插入：第三个实参的 `make 3` 先于重复键替换造成的 `drop 1`；
/// 重复键替换值、保留首次插入位置（`a` 仍排第一），旧值析构恰一次，Map 结束时其余值各析构一次。
#[test]
fn evaluates_every_pair_before_inserting_and_replaces_duplicates_in_place() {
    assert_both_native_entries(
        r#"class Res(val id: Int) { deinit() { println("drop ${id}") } }
fun key(own s: String): String { println("key ${s}"); return s }
fun res(id: Int): Res { println("make ${id}"); return Res(id) }
fun main(): Unit {
    val m = mapOf(key("a".clone()) to res(1), key("b".clone()) to res(2), key("a".clone()) to res(3))
    println("built ${m.size}")
    for ((k, r) in m) { println("${k}->${r.id}") }
    println("end")
}
"#,
        b"key a\nmake 1\nkey b\nmake 2\nkey a\nmake 3\ndrop 1\nbuilt 2\na->3\nb->2\nend\ndrop 2\ndrop 3\n",
    );
}

/// 后一个实参 `?` 提前返回：已形成的两个 `Pair` 各析构一次，后续实参不求值，Map 不构造、不输出 `built`；
/// 成功路径同样先求值全部实参（`later`、`make 4`）再插入，重复键的旧值随后析构。
#[test]
fn question_mark_cleans_only_formed_pairs_and_builds_no_map() {
    assert_both_native_entries(
        r#"class Res(val id: Int) { deinit() { println("drop ${id}") } }
fun res(id: Int): Res { println("make ${id}"); return Res(id) }
fun later(own r: Result<Res, String>): Result<Res, String> { println("later"); return r }
fun build(own r: Result<Res, String>): Result<Int, String> {
    val m = mapOf("a".clone() to res(1), "a".clone() to res(2), "b".clone() to later(r)?, "c".clone() to res(4))
    println("built ${m.size}")
    for ((k, v) in m) { println("${k}->${v.id}") }
    return Ok(m.size)
}
fun main(): Unit {
    val good = build(Ok(Res(3)))
    println("after ok")
    val bad = build(Err("bad".clone()))
    println("after err")
}
"#,
        b"make 1\nmake 2\nlater\nmake 4\ndrop 1\nbuilt 3\na->2\nb->3\nc->4\ndrop 4\ndrop 3\ndrop 2\nafter ok\nmake 1\nmake 2\nlater\ndrop 2\ndrop 1\nafter err\n",
    );
}

/// 已绑定的 `Pair` 按值移入 Map：构造时不析构，Map 结束时各值析构一次。
#[test]
fn move_only_pair_bindings_move_into_the_map() {
    assert_both_native_entries(
        r#"class Res(val id: Int) { deinit() { println("drop ${id}") } }
fun main(): Unit {
    val first = "a" to Res(1)
    val second = "b" to Res(2)
    println("formed")
    val m = mapOf(first, second)
    println("built ${m.size}")
}
"#,
        b"formed\nbuilt 2\ndrop 2\ndrop 1\n",
    );
}

/// `mapOf` 重复键后者胜出、按首次插入序遍历；非空 `mutableMapOf` 之后可继续 `put`／`remove`。
#[test]
fn mutable_non_empty_map_supports_put_and_remove() {
    assert_both_native_entries(
        r#"fun main() {
    val m = mapOf("a" to 1, "b" to 2, "a" to 3)
    println("${m.size}")
    for ((k, v) in m) {
        println("${k}=${v}")
    }
    var mm = mutableMapOf("x" to 10)
    mm.put("y", 20)
    mm.remove("x")
    for ((k, v) in mm) {
        println("${k}=${v}")
    }
}
"#,
        b"2\na=3\nb=2\ny=20\n",
    );
}

/// expected `Map<String, Long>` 使 `"a" to 1` 的 1 定型为 Long 并原生运行。
#[test]
fn expected_types_flow_into_entries() {
    assert_both_native_entries(
        r#"fun main(): Unit {
    val big: Map<String, Long> = mapOf("a" to 1, "b" to 2)
    for ((k, v) in big) { println("${k}=${v}") }
}
"#,
        b"a=1\nb=2\n",
    );
}

/// 显式类型实参 `mapOf<Int, Long>(...)`，查找命中与未命中。
#[test]
fn explicit_type_arguments_build_a_lookup_map() {
    assert_both_native_entries(
        r#"fun main(): Unit {
    val explicit = mapOf<Int, Long>(3 to 30, 1 to 10)
    val hit = explicit[3] ?: -1
    val miss = explicit[2] ?: -1
    println("${explicit.size} ${hit} ${miss}")
}
"#,
        b"2 30 -1\n",
    );
}

/// 可空值类型 `MutableMap<String, Int?>` 以 `null` 作值构造后继续 `put`。
#[test]
fn nullable_values_are_stored() {
    assert_both_native_entries(
        r#"fun main(): Unit {
    var maybe: MutableMap<String, Int?> = mutableMapOf("x" to null, "y" to 3)
    maybe.put("z", 4)
    println("${maybe.size}")
}
"#,
        b"3\n",
    );
}

/// 泛型被调方里的非空构造：`K`、`V` 在实例规划中替换为具体类型后按同一路径插入。
#[test]
fn generic_callee_builds_a_non_empty_map() {
    assert_both_native_entries(
        r#"fun <K : Hashable, V> single(own k: K, own v: V): Map<K, V> {
    return mapOf(k to v)
}
fun main(): Unit {
    val s = single("a", 1)
    println("single ${s.size}")
}
"#,
        b"single 1\n",
    );
}

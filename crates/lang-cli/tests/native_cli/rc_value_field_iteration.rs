use super::assert_both_native_entries;

#[test]
fn rc_value_field_container_iteration() {
    let source = r#"
class Holder(val xs: List<Int>)

fun main() {
    val p = Rc(Pair("a", listOf(1, 2, 3)))
    var listSum = 0
    for (x in p.value.second) {
        listSum = listSum + x
    }
    val h = Rc(Holder(listOf(1, 2, 3)))
    var classSum = 0
    for (x in h.value.xs) {
        classSum = classSum + x
    }
    val m = Rc(Pair("a", mapOf(Pair("k", 7), Pair("mm", 3))))
    var mapSum = 0
    for ((k, v) in m.value.second) {
        mapSum = mapSum + k.length + v
    }
    println((p.value.first.length + p.value.second.size + listSum + classSum + mapSum).toString())
}
"#;
    assert_both_native_entries(source, b"29\n");
}

#[test]
fn move_only_value_class_in_list_for_and_map_with_value() {
    let source = r#"
value class VItem(val name: String, val n: Int)

fun main() {
    val xs = Rc(listOf(Pair("a", 1), Pair("bb", 2)))
    var pairSum = 0
    for (p in xs.value) {
        pairSum = pairSum + p.first.length + p.second
    }
    val items = listOf(VItem("a", 1), VItem("bb", 2))
    var itemSum = 0
    for (p in items) {
        itemSum = itemSum + p.name.length + p.n
    }
    val mp = Rc(mapOf(Pair("k", Pair(3, "ok"))))
    var pairOut = 0
    val pairHit = mp.value.withValue("k") { p ->
        pairOut = p.first + p.second.length
    }
    val mv = mapOf(Pair("k", VItem("ok", 3)))
    var itemOut = 0
    val itemHit = mv.withValue("k") { p ->
        itemOut = p.n + p.name.length
    }
    println(pairHit.toString() + ":" + itemHit.toString() + ":" + (pairSum + itemSum + pairOut + itemOut).toString())
}
"#;
    assert_both_native_entries(source, b"true:true:22\n");
}

#[test]
fn generic_class_repeated_concrete_type_args() {
    let source = r#"
value class Trip<A, B, C>(val a: A, val b: B, val c: C)
class WrapTrip<T>(val t: Trip<T, Int, Int>)

fun main() {
    val w = WrapTrip(Trip("ok", 10, 20))
    println((w.t.a.length + w.t.b + w.t.c).toString())
}
"#;
    assert_both_native_entries(source, b"32\n");
}

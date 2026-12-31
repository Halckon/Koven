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

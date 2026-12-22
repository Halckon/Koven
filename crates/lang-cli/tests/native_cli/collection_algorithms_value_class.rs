use super::assert_both_native_entries;

#[test]
fn mutating_sequence_map_supports_scalar_value_class_callbacks() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
value class Pair(val a: Int, val b: Int)
value class Wrap(val pair: Pair, val tag: Boolean)
fun main() {
    val xs = listOf(1, 2, 3)
    var seen = 0
    val ys = xs.map { x ->
        seen = seen + 1
        Pair(x, x + 10)
    }
    var ySum = 0
    for (p in ys) {
        ySum = ySum + p.a + p.b
    }
    var nestedSeen = 0
    val ws = xs.drop(1).map { x ->
        nestedSeen = nestedSeen + 1
        Wrap(Pair(x, x * 2), x == 2)
    }
    var wSum = 0
    for (w in ws) {
        wSum = wSum + w.pair.b
    }
    val arr = arrayOf(4, 5)
    var arrSeen = 0
    val ays = arr.map { x ->
        arrSeen = arrSeen + 1
        Pair(x, x - 1)
    }
    val ml = mutableListOf(6, 7)
    var mlSeen = 0
    val mys = ml.map { x ->
        mlSeen = mlSeen + 1
        Pair(x, x + 1)
    }
    println("${seen},${ys.size},${ySum},${nestedSeen},${ws.size},${wSum},${arrSeen},${ays.size},${mlSeen},${mys.size}")
}
"#,
        b"3,3,42,2,2,10,2,2,2,2\n",
    );
}

//! 泛型 `inout` 形参特化为标量/Copyable 类型时的赋值与转发（SPEC-1335 G4）。
use super::assert_both_native_entries;

#[test]
fn generic_inout_parameter_assignment_works_for_copyable_and_move_only() {
    assert_both_native_entries(
        r#"
class Res(val id: Int) {
    deinit() { println("drop:" + this.id.toString()) }
}

fun <T> replace_val(inout slot: T, own v: T): Unit {
    slot = v
}

fun <T> forward_replace(inout slot: T, own v: T): Unit {
    replace_val(&slot, v)
}

fun main(): Unit {
    var x: Int = 1
    replace_val(&x, 9)
    forward_replace(&x, 42)
    println("int:" + x.toString())

    var b: Boolean = false
    replace_val(&b, true)
    if (b) { println("bool:true") }

    var opt: Int? = null
    replace_val<Int?>(&opt, 7)
    println("opt:" + (opt ?: 0).toString())

    var r = Res(1)
    replace_val(&r, Res(2))
    println("res:" + r.id.toString())
}
"#,
        b"int:42\nbool:true\nopt:7\ndrop:1\nres:2\ndrop:2\n",
    );
}

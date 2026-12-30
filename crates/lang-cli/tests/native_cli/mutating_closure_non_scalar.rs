//! SPEC-1335 §4 B11a / B11b：非标量（String、MoveOnly class）可变捕获与可变闭包返回堆对象。

#[test]
fn mutating_closure_updates_captured_string() {
    super::assert_both_native_entries(
        r#"fun run_twice(f: () -> Unit): Unit {
    f()
    f()
}

fun main(): Unit {
    var s: String = "a"
    run_twice({ -> s = s + "b" })
    println(s)
}
"#,
        b"abb\n",
    );
}

#[test]
fn mutating_closure_replaces_captured_move_only_resource_and_runs_deinit() {
    super::assert_both_native_entries(
        r#"class Res(val id: Int) {
    deinit() {
        println("drop:" + this.id.toString())
    }
}

fun run_twice(f: () -> Unit): Unit {
    f()
    f()
}

fun main(): Unit {
    var r: Res = Res(1)
    var n: Int = 1
    run_twice({ ->
        n = n + 1
        r = Res(n)
    })
    println("final:" + r.id.toString())
}
"#,
        b"drop:1\ndrop:2\nfinal:3\ndrop:3\n",
    );
}

#[test]
fn mutating_closure_returns_owned_string_and_move_only_class() {
    super::assert_both_native_entries(
        r#"class Box(val tag: String) {
    deinit() {
        println("drop:" + this.tag)
    }
}

fun call_str(f: () -> String): String = f()
fun call_box(f: () -> Box): Box = f()

fun main(): Unit {
    var n: Int = 0
    val s: String = call_str({ ->
        n = n + 1
        "v" + n.toString()
    })
    println(s)
    val b: Box = call_box({ ->
        n = n + 1
        Box("b" + n.toString())
    })
    println("got:" + b.tag)
}
"#,
        b"v1\ngot:b2\ndrop:b2\n",
    );
}

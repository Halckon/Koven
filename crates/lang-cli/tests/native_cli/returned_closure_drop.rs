//! SPEC-1391：`() -> T` 类型的值可能装着资源，须活到词法作用域末尾（Guide 10 双轨析构）。
use super::assert_both_native_entries;

const RESOURCE: &str = r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
fun make(own r: Res): () -> Int = move { r.id }
fun load(own r: Res): Result<() -> Int, Int> = Ok(move { r.id })
"#;

fn check(main: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{RESOURCE}{main}"), expected);
}

/// 最后一次调用不是析构点：否则锁守卫一类的资源会提前释放。
#[test]
fn a_returned_closure_keeps_its_resource_until_the_scope_ends() {
    check(
        r#"fun main(): Unit {
    val f = make(Res(1))
    val unused = make(Res(2))
    println("f ${f()}")
    println("end")
}
"#,
        b"f 1\nend\ndrop 2\ndrop 1\n",
    );
}

/// CL05: the returned callable retains its capture while each invocation delivers a fresh owner.
#[test]
#[ignore = "CL05 returned callback fresh Resource result: exact dual-entry probe pending actual verification"]
fn a_returned_closure_delivers_independent_fresh_resources() {
    check(
        r#"fun makeFresh(own r: Res): () -> Res = move { Res(r.id + 10) }
fun consumeFresh(own result: Res): Unit { println("consume ${result.id}") }
fun main(): Unit {
    val f = makeFresh(Res(1))
    val first = f()
    val second = f()
    println("first ${first.id}")
    println("second ${second.id}")
    consumeFresh(first)
    println("between ${second.id}")
    consumeFresh(second)
    println("end")
}
"#,
        b"first 11\nsecond 11\nconsume 11\ndrop 11\nbetween 11\nconsume 11\ndrop 11\nend\ndrop 1\n",
    );
}

#[test]
fn a_result_holding_a_closure_keeps_its_resource_until_the_scope_ends() {
    check(
        r#"fun main(): Unit {
    val m = load(Res(3))
    when (m) { is Ok -> println("ok ${m.success()}")
        is Err -> println("err") }
    println("end")
}
"#,
        b"ok 3\nend\ndrop 3\n",
    );
}

#[test]
fn a_lambda_owning_a_result_keeps_the_inner_closure_resource() {
    check(
        r#"fun read(m: Result<() -> Int, Int>): Int =
    when (m) { is Ok -> m.success(); is Err -> 0 }
fun main(): Unit {
    val m = load(Res(1))
    val outer = move { read(m) }
    println("${outer()}")
    println("end")
}
"#,
        b"1\nend\ndrop 1\n",
    );
}

/// 即使同一单元内有持有资源的闭包，未用作存储的类型参数也不能延长接收端寿命。
#[test]
fn a_phantom_callback_parameter_does_not_keep_a_receiver_open() {
    assert_both_native_entries(
        &format!(
            "import koven.concurrent.*\n{RESOURCE}{}",
            r#"class Inbox<T>(val endpoint: Receiver<Int>)
fun main(): Unit {
    val (sender, receiver) = channel<Int>()
    val unused = Inbox<() -> Int>(receiver)
    println("${sender.send(1)}")
}
"#
        ),
        b"false\n",
    );
}

/// 提前返回、每轮循环与替换旧值各自只析构一次。
#[test]
fn exits_loops_and_replacement_release_the_resource_once() {
    check(
        r#"fun early(stop: Boolean): Int {
    val f = make(Res(1))
    if (stop) { return f() }
    println("mid ${f()}")
    return 0
}
fun main(): Unit {
    println("${early(true)}")
    println("${early(false)}")
    for (i in 0..1) {
        val g = make(Res(10 + i))
        println("g ${g()}")
        println("tail")
    }
    var v = make(Res(20))
    println("v ${v()}")
    v = make(Res(21))
    println("v ${v()}")
    println("end")
}
"#,
        b"drop 1\n1\nmid 1\ndrop 1\n0\ng 10\ntail\ndrop 10\ng 11\ntail\ndrop 11\nv 20\ndrop 20\nv 21\nend\ndrop 21\n",
    );
}

/// 选中的闭包来历不明时，同样活到作用域末尾。
#[test]
fn a_selected_unknown_closure_keeps_its_resource() {
    check(
        r#"fun pick(flag: Boolean): Unit {
    val f = if (flag) make(Res(1)) else make(Res(2))
    println("f ${f()}")
    println("tail")
}
fun main(): Unit {
    pick(true)
    pick(false)
}
"#,
        b"f 1\ntail\ndrop 1\nf 2\ntail\ndrop 2\n",
    );
}

/// 单元里别处有闭包持有资源，不影响从已知局部闭包中选出的回调。
#[test]
fn a_selection_of_known_local_closures_still_compiles_beside_a_resource_closure() {
    check(
        r#"fun emit(xs: List<Int>): Unit { println("emit ${xs[0]}") }
fun invoke(action: () -> Unit): Unit {
    val once = action()
}
fun probe(own xs: List<Int>, own ys: List<Int>, flag: Boolean): Unit {
    val one: () -> Unit = { emit(xs) }
    val two: () -> Unit = { emit(ys) }
    val selected = if (flag) one else two
    val used = invoke(selected)
}
fun main(): Unit {
    probe(listOf(7), listOf(9), true)
    probe(listOf(7), listOf(9), false)
    val f = make(Res(1))
    println("f ${f()}")
    println("end")
}
"#,
        b"emit 7\nemit 9\nf 1\nend\ndrop 1\n",
    );
}

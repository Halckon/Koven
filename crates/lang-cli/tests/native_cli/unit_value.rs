//! SPEC-1396：裸名 `Unit` 是内建 `Unit` 的唯一值；同名声明照常遮蔽，其他类型名仍不能作值。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

/// `Ok(Unit)` 与 `?` 传播，局部、实参、`==`、分支值和可空位置。
#[test]
fn unit_value_is_accepted_where_unit_is_expected() {
    assert_both_native_entries(
        r#"fun save(ok: Boolean): Result<Unit, String> {
    if (!ok) { return Err("no") }
    return Ok(Unit)
}
fun chain(): Result<Unit, String> {
    save(true)?
    save(false)?
    return Ok(Unit)
}
fun show(r: Result<Unit, String>): Unit {
    when (r) {
        is Ok -> println("ok ${r.success == Unit}")
        is Err -> println(r.error)
    }
}
fun log(): Unit { println("log") }
fun take(u: Unit): Int { return 1 }
fun maybe(n: Int): Unit? { return if (n > 0) Unit else null }
fun main(): Unit {
    show(save(true))
    show(chain())
    val u = Unit
    println("${take(u)} ${take(Unit)}")
    println("${u == Unit} ${Unit == log()} ${Unit != u}")
    val n = 1
    val v = when (n) {
        1 -> Unit
        else -> log()
    }
    val w = if (n == 2) log() else Unit
    println("${v == w} ${maybe(1) == null} ${maybe(0) == null}")
    val xs = listOf(Unit, Unit)
    println("${xs.size}")
}
"#,
        b"ok true\nno\n1 1\nlog\ntrue true false\ntrue false true\n2\n",
    );
}

/// `return Unit` 与裸 `return` 等价：提前退出照常析构局部资源，恰好一次。
#[test]
fn return_unit_matches_bare_return() {
    assert_both_native_entries(
        r#"class Res(val n: Int) { deinit() { println("~${this.n}") } }
fun work(n: Int): Unit {
    val r = Res(n)
    if (n > 1) { return Unit }
    println("tail ${r.n}")
    return (Unit)
}
fun body(): Unit = Unit
fun store(own r: Res): Result<Unit, Res> {
    if (r.n > 3) { return Err(r) }
    return Ok(Unit)
}
fun main(): Unit {
    work(1)
    work(2)
    body()
    val a = store(Res(3))
    val b = store(Res(4))
    println("end")
}
"#,
        b"tail 1\n~1\n~2\n~3\nend\n~4\n",
    );
}

/// 用户的同名值遮蔽内建含义。
#[test]
fn user_declarations_shadow_the_unit_value() {
    assert_both_native_entries(
        r#"fun plus(Unit: Int): Int = Unit + 1
fun early(): Boolean { val before = Unit; return before == Unit }
fun main(): Unit {
    println("${early()}")
    val Unit = 3
    println("${Unit + 1} ${plus(6)}")
    for (Unit in 0..<2) { println("${Unit}") }
}
"#,
        b"true\n4 7\n0\n1\n",
    );
}

/// 其他类型名、`Unit()`、对 `Unit` 赋值或取可写借用都没有新含义；后两者与其他非 place 值报同样的诊断。
#[test]
fn other_type_names_and_unit_places_stay_rejected() {
    let directory = TestDirectory::create();
    let source = directory.join("boundary.ko");
    for (text, expected) in [
        ("fun main(): Unit { val x = Int }\n", "L0080"),
        ("fun main(): Unit { val x = String }\n", "L0080"),
        ("fun main(): Unit { Unit = 3 }\n", "L0165"),
        ("fun main(): Unit { Unit() }\n", "L0143"),
        (
            "fun f(inout x: Int): Unit {}\nfun main(): Unit { f(&Unit) }\n",
            "L0122",
        ),
        (
            "fun g(): Unit {}\nfun f(): Unit { return g() }\nfun main(): Unit { f() }\n",
            "L0087",
        ),
        (
            "fun f(): Int { return Unit }\nfun main(): Unit { println(\"${f()}\") }\n",
            "L0084",
        ),
        (
            "fun <Unit> f(own x: Unit): Unit { val y = Unit; return x }\nfun main() {}\n",
            "L0080",
        ),
    ] {
        fs::write(&source, text).unwrap();
        let output = run([OsStr::new("check"), source.as_os_str()]);
        assert_eq!(output.status.code(), Some(1), "{text}\n{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{text}\n{output:?}"
        );
    }
}

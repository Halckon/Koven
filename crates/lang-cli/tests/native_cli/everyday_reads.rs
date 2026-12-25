//! SPEC-1375：调用结果、收窄载荷与容器元素上的日常字段读取。
use super::assert_both_native_entries;

const HELPERS: &str = r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
class Named(val id: Int, val name: String) { deinit() { println("free ${this.id}") } }
class Holder(val named: Named, val xs: List<Int>)
class Slot(val res: Res, val weight: Int?)
value class Point(val x: Int, val y: Int)
enum class Item { Full(named: Named, n: Int), Bare(res: Res), Deep(holder: Holder) }
fun named(i: Int): Named { return Named(i, "a" + "b") }
fun holder(i: Int): Holder { return Holder(named(i), listOf(i, i + 1)) }
fun item(i: Int): Item { if (i == 0) { return Item.Bare(Res(i)) }
    if (i > 9) { return Item.Deep(holder(i)) }
    return Item.Full(named(i), i + 5) }
fun join(id: Int, name: String): String { return "${id}-${name}" }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// 比较与拼接只借用临时父对象的 String，父对象在运算之后析构一次。
#[test]
fn string_operators_borrow_fields_of_call_results() {
    check(
        r#"fun main(): Unit {
    val same = named(1).name == "ab"
    println("${same}")
    val other = "ab" != (holder(2).named.name)
    println("${other}")
    println("${named(3).name == named(4).name}")
    val joined = named(5).name + "c" + holder(6).named.name
    println(joined)
    if (named(7).name < "b") { println("less") }
}
"#,
        b"free 1\ntrue\nfree 2\nfalse\nfree 4\nfree 3\ntrue\nfree 5\nfree 6\nabcab\nfree 7\nless\n",
    );
}

/// 右操作数提前返回或 `?` 传播时，已求值的临时父对象随该出口析构一次。
#[test]
fn early_exits_release_the_pending_parent_once() {
    check(
        r#"fun load(i: Int): Result<Named, String> { if (i > 5) { return Err("big") }
    return Ok(named(i)) }
fun probe(i: Int): Int {
    val same = named(1).name == (if (i > 5) { return 5 } else { "ab" })
    return if (same) { 1 } else { 2 }
}
fun chained(i: Int): Result<Boolean, String> {
    val same = named(2).name == (load(i)?).name
    return Ok(same)
}
fun main(): Unit {
    println("${probe(1)}")
    println("${probe(9)}")
    val near = chained(3)
    when (near) { is Result.Ok -> println("${near.success}")
        is Result.Err -> println(near.error) }
    val far = chained(8)
    when (far) { is Result.Ok -> println("${far.success}")
        is Result.Err -> println(far.error) }
}
"#,
        b"free 1\n1\nfree 1\n5\nfree 3\nfree 2\ntrue\nfree 2\nbig\n",
    );
}

/// 收窄后的载荷就地借用：反复读取它的字段不会移出载荷，枚举最后析构一次。
#[test]
fn narrowed_payload_fields_are_read_in_place() {
    check(
        r#"fun show(value: Item): Unit {
    when (value) { is Item.Full -> println("${value.named.id} ${value.named.name} ${value.n}")
        is Item.Bare -> println("${value.res.id}")
        is Item.Deep -> println("${value.holder.named.name} ${value.holder.xs[1]}") }
}
fun consume(own value: Item): Int {
    return when (value) { is Item.Full -> value.named.id + value.n
        is Item.Bare -> value.res.id
        is Item.Deep -> value.holder.xs[0] + value.holder.named.id }
}
fun main(): Unit {
    val full = item(1)
    when (full) { is Item.Full -> { println("${full.named.id} ${full.named.name} ${full.n}")
            println(join(full.named.id, full.named.name))
            println("${full.named.name == "ab"} ${full.named.name + "!"}") }
        is Item.Bare -> println("${full.res.id}")
        is Item.Deep -> println("deep") }
    show(full)
    show(item(0))
    show(item(12))
    println("${consume(item(2))}")
    println("${consume(item(20))}")
    val last = item(0)
    if (last is Item.Bare) { println("bare ${last.res.id}") }
    println("end")
}
"#,
        b"1 ab 6\n1-ab\ntrue ab!\n1 ab 6\n0\ndrop 0\nab 13\nfree 12\nfree 2\n9\nfree 20\n40\nbare 0\nend\ndrop 0\nfree 1\n",
    );
}

/// 元素字段就地复制：替换只析构旧元素，容器在最后一次读取之后才析构其余元素。
#[test]
fn element_fields_are_copied_out_of_the_container() {
    check(
        r#"fun total(xs: MutableList<Res>): Int {
    var sum = 0
    for (i in 0..<xs.size) { sum += xs[i].id }
    return sum
}
fun pick(own xs: List<Res>, i: Int): Int { return xs[i - 1].id }
class Shelf(val items: MutableList<Res>) {
    fun at(i: Int): Int { return this.items[i].id }
}
fun main(): Unit {
    var xs = mutableListOf(Res(1), Res(2))
    xs[0] = Res(7)
    println("${xs[0].id} ${xs[1].id}")
    println("${total(xs)}")
    println("${pick(listOf(Res(3), Res(4)), 2)}")
    val shelf = Shelf(mutableListOf(Res(5)))
    println("${shelf.at(0)} ${shelf.items[0].id}")
    val slots = listOf(Slot(Res(8), 80), Slot(Res(9), null))
    println("${slots[1].res.id} ${slots[0].weight ?: 0} ${slots[1].weight == null}")
    val points = listOf(Point(1, 2), Point(3, 4))
    println("${points[points[0].x].y}")
}
"#,
        b"drop 1\n7 2\n9\ndrop 4\ndrop 3\n4\n5 5\n9 80 true\n4\ndrop 9\ndrop 8\ndrop 5\ndrop 2\ndrop 7\n",
    );
}

/// 越界仍在取字段之前中止；元素字段的写入与 MoveOnly 字段读取不因此放行。
#[test]
fn element_field_reads_keep_their_boundaries() {
    use super::{OsStr, TestDirectory, fs, run};

    let directory = TestDirectory::create();
    let source = directory.join("boundary.ko");
    for (command, body, expected) in [
        (
            "run",
            r#"val xs = listOf(Res(1)); println("${xs[1].id}")"#,
            "index 1 out of bounds for size 1",
        ),
        (
            "check",
            "val xs = listOf(Cell(1)); xs[0].n = 2",
            "deferred codegen facts",
        ),
        (
            "check",
            r#"val xs = listOf(named(1)); println("${xs[0].name}")"#,
            "deferred codegen facts",
        ),
        (
            "check",
            r#"val xs = listOf(Res(1)); println("${xs[take(xs)].id}")"#,
            "L0131",
        ),
    ] {
        let text = format!(
            "{HELPERS}class Cell(var n: Int)\nfun take(own xs: List<Res>): Int {{ return 0 }}\nfun main(): Unit {{ {body} }}\n"
        );
        fs::write(&source, text).unwrap();
        let result = run([OsStr::new(command), source.as_os_str()]);
        assert!(!result.status.success(), "{body}: {result:?}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains(expected), "{body}: {stderr}");
    }
}

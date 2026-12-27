//! SPEC-1380：容器元素字段的日常读写——实参、只读运算、方法 receiver 与就地写入。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

const HELPERS: &str = r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
class Cell(var n: Int, var name: String, val tag: String)
class Slot(var res: Res, val cell: Cell)
class Bag(val items: List<Int>, val names: List<String>)
value class Point(var x: Int, val y: Int)
fun cell(i: Int): Cell { return Cell(i, "a" + "${i}", "t" + "${i}") }
fun slot(i: Int): Slot { return Slot(Res(i), cell(i)) }
fun twice(x: Int): Int { return x * 2 }
fun next(own x: Int): Int { return x + 1 }
fun both(a: String, b: String): String { return "${a}/${b}" }
fun say(i: Int): Int { println("i${i}"); return i }
"#;

/// 只用于 check 的帮手：改写整个容器，以及把整个容器继续借出去。
const CHECK_HELPERS: &str = r#"fun grow(inout xs: MutableList<Cell>): String { xs.add(cell(9)); return "z" }
fun bump(inout n: Int): Unit { n += 1 }
fun whole(borrow xs: MutableList<Cell>): borrow MutableList<Cell> from xs { return xs }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// 可复制字段按借用或按值传参；下标只求值一次，元素留在容器里。
#[test]
fn copyable_element_fields_are_call_arguments() {
    check(
        r#"fun main(): Unit {
    val xs = mutableListOf(slot(1), slot(2))
    println("${twice(xs[say(1)].res.id)} ${next(xs[0].cell.n)}")
    val points = arrayOf(Point(1, 2), Point(3, 4))
    println("${twice(points[0].y)} ${next(points[1].x)}")
    println("end")
}
"#,
        b"i1\n4 2\n4 4\nend\ndrop 2\ndrop 1\n",
    );
}

/// MoveOnly 字段只在运算、调用期间借用：反复读取后元素仍完整，析构恰好一次。
#[test]
fn move_only_element_fields_are_borrowed_in_place() {
    check(
        r#"fun main(): Unit {
    val xs = listOf(slot(1), slot(2))
    println(xs[0].cell.name)
    println("${xs[0].cell.name} ${xs[1].cell.name}")
    println("${xs[0].cell.name == "a1"} ${xs[1].cell.name == xs[0].cell.name}")
    println(xs[0].cell.name + "!")
    println(both(xs[0].cell.name, xs[say(1)].cell.tag))
    println("${xs[0].cell.name.length}")
    println(xs[1].cell.name.clone())
    val bags = listOf(Bag(listOf(4, 5), listOf("p", "q")))
    println("${bags[0].items.size} ${bags[0].items.getOrNull(1) ?: 0} ${bags[0].names.size}")
    val nested = listOf(listOf(cell(5)), listOf(cell(6)))
    println("${nested[1][0].name} ${nested[0][0].n}")
    println("end")
}
"#,
        b"a1\na1 a2\ntrue false\na1!\ni1\na1/t2\n2\na2\n2 5 2\na6 5\nend\ndrop 2\ndrop 1\n",
    );
}

/// 写入元素字段：旧值析构一次，下标先于右值求值，复合赋值只求一次下标。
#[test]
fn element_fields_are_written_in_place() {
    check(
        r#"class Shelf(var cells: MutableList<Cell>) {
    inout fun set(v: Int): Unit { this.cells[0].n = v }
}
fun rename(inout xs: MutableList<Cell>): Unit { xs[0].name = "r"; xs[0].n += 1 }
fun main(): Unit {
    val xs = mutableListOf(slot(1), slot(2))
    xs[0].res = Res(7)
    println("${xs[0].res.id}")
    xs[say(1)].res = Res(say(8))
    xs[0].cell.name = xs[0].cell.name + "!"
    xs[say(0)].cell.n += say(4)
    println("${xs[0].cell.name} ${xs[0].cell.n}")
    var cells = mutableListOf(cell(3))
    rename(&cells)
    for (i in 0..<cells.size) { cells[i].n *= 2 }
    println("${cells[0].name} ${cells[0].n}")
    val points = arrayOf(Point(1, 2))
    points[0].x = 9
    println("${points[0].x} ${points[0].y}")
    var shelf = Shelf(mutableListOf(cell(5)))
    shelf.set(6)
    println("${shelf.cells[0].n}")
    println("end")
}
"#,
        b"drop 1\n7\ni1\ni8\ndrop 2\ni0\ni4\na1! 5\nr 8\n9 2\n6\nend\ndrop 8\ndrop 7\n",
    );
}

/// 移出、只读容器写入、借用期间写入仍在 check 阶段拒绝；越界在取字段或写入之前中止。
#[test]
fn element_field_boundaries_stay_rejected() {
    let directory = TestDirectory::create();
    let source = directory.join("boundary.ko");
    for (command, body, expected) in [
        ("check", "val xs = listOf(cell(1)); xs[0].n = 5", "L0134"),
        (
            "check",
            "val xs = mutableListOf(cell(1)); xs[0].tag = \"b\"",
            "L0134",
        ),
        (
            "check",
            "val xs = listOf(cell(1)); val s = xs[0].name",
            "L0136",
        ),
        (
            "check",
            "val xs = mutableListOf(cell(1)); for (x in xs) { xs[0].n = 5 }",
            "L0135",
        ),
        (
            "check",
            "val xs = mutableListOf(cell(1)); borrow val ys: MutableList<Cell> = whole(xs); xs[0].n = 5; println(\"${ys.size}\")",
            "L0135",
        ),
        (
            "check",
            "var xs = mutableListOf(cell(1)); println(both(xs[0].name, grow(&xs)))",
            "L0135",
        ),
        (
            "check",
            "var xs = mutableListOf(cell(1)); println(\"${xs[0].name == grow(&xs)}\")",
            "L0135",
        ),
        (
            "check",
            "var xs = mutableListOf(cell(1)); xs[0].name = grow(&xs)",
            "L0135",
        ),
        (
            "check",
            "val xs = mutableListOf(cell(1)); bump(&xs[0].n)",
            "L0164",
        ),
        (
            "run",
            "val xs = listOf(cell(1)); println(xs[1].name)",
            "index 1 out of bounds for size 1",
        ),
        (
            "run",
            "val xs = mutableListOf(cell(1)); xs[1].n = 5",
            "index 1 out of bounds for size 1",
        ),
    ] {
        let extra = if command == "check" {
            CHECK_HELPERS
        } else {
            ""
        };
        fs::write(
            &source,
            format!("{HELPERS}{extra}fun main(): Unit {{ {body} }}\n"),
        )
        .unwrap();
        let result = run([OsStr::new(command), source.as_os_str()]);
        assert!(!result.status.success(), "{body}: {result:?}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains(expected), "{body}: {stderr}");
    }
}

//! SPEC-1397：`Array`、`List`、`MutableList` 与 `Box` 按 Guide 03 判等，含它们的值类、枚举与可空形式随之可比。
use super::{assert_both_native_entries, equality_capability::check};

#[path = "container_equality/random.rs"]
mod random;

/// 元素种类：类型、与它相等的两份写法所用的值，以及一个不等的值。
const ELEMENTS: &[(&str, &str, &str)] = &[
    ("Int", "1", "2"),
    ("Byte", "1", "2"),
    ("ULong", "1u", "2u"),
    ("Boolean", "true", "false"),
    ("Char", "'a'", "'b'"),
    ("Double", "1.5", "2.5"),
    ("Float", "1.5f", "2.5f"),
    ("String", "text(1)", "text(2)"),
    ("IntRange", "1..3", "1..4"),
    ("Int?", "0", "null"),
    ("String?", "\"\"", "null"),
    ("Point", "Point(1, 1.0)", "Point(1, 2.0)"),
    ("Label", "Label(text(1), 1)", "Label(text(2), 1)"),
    ("Code", "Code.Number(1)", "Code.Empty"),
    ("Token", "Token.Word(text(1))", "Token.Number(1)"),
    ("Label?", "Label(text(1), 1)", "null"),
    ("List<Int>", "listOf(1, 2)", "listOf(1)"),
    ("Array<String>", "arrayOf(text(1))", "arrayOf(text(2))"),
    ("List<Int>?", "listOf<Int>()", "null"),
    ("Box<Point>", "Box(Point(1, 1.0))", "Box(Point(1, 2.0))"),
    ("Box<Token>?", "Box<Token>(Token.Word(text(1)))", "null"),
    ("Cell<List<Int>>", "Cell(listOf(1))", "Cell(listOf(2))"),
];

const DECLARATIONS: &str = r#"
import koven.algorithms.*
value class Point(val n: Int, val d: Double)
value class Label(val text: String, val n: Int)
value class Cell<T>(val item: T)
enum class Code { Number(n: Int), Empty }
enum class Token { Word(text: String), Number(n: Int), Empty }
fun text(n: Int): String = "s${n}"
fun <T : Equatable> same(a: T, b: T): Boolean = a == b
fun <T : Equatable> diff(a: T, b: T): Boolean = a != b
fun expect(ok: Boolean, what: String): Unit { if (!ok) { error(what) } }
"#;

/// 一个元素种类的全部使用位置；`{C}` 是容器类型，`{k}` 是它的构造函数。
const POSITIONS: &str = r#"
value class Held{i}(val before: Int, val items: {C}, val after: Int)
enum class Kind{i} { One(items: {C}), Two(n: Int, items: {C}), None }
fun case{i}(): Unit {
    val x: {C} = {k}<{T}>({a}, {b})
    val y: {C} = {k}<{T}>({a}, {b})
    val swapped: {C} = {k}<{T}>({b}, {a})
    val short: {C} = {k}<{T}>({a})
    val empty: {C} = {k}<{T}>()
    val none: {C} = {k}<{T}>()
    expect(x == y && !(x != y) && x == x, "{C} equal")
    expect(x != swapped && !(x == swapped), "{C} element")
    expect(x != short && short != x && x != empty, "{C} length")
    expect(empty == none, "{C} empty")
    expect(x == {k}<{T}>({a}, {b}) && {k}<{T}>({a}) == short, "{C} temporary")
    expect({k}<{T}>({a}) != {k}<{T}>({b}), "{C} temporaries")
    expect(same(x, y) && !same(x, swapped) && diff(x, short), "{C} bound")
    val all: List<{C}> = listOf<{C}>({k}<{T}>({b}, {a}), {k}<{T}>({a}, {b}))
    expect(all.contains(x) && !all.contains(short) && all.indexOf(x) == 1, "{C} contains")
    expect(x in all && short !in all, "{C} in")
    val held = Held{i}(1, {k}<{T}>({a}), 2)
    expect(held == Held{i}(1, {k}<{T}>({a}), 2), "{C} value class")
    expect(held != Held{i}(1, {k}<{T}>({b}), 2) && held != Held{i}(1, {k}<{T}>({a}), 3), "{C} fields")
    val one: Kind{i} = Kind{i}.One({k}<{T}>({a}))
    val two: Kind{i} = Kind{i}.Two(1, {k}<{T}>({a}))
    expect(one == Kind{i}.One({k}<{T}>({a})) && one != Kind{i}.One({k}<{T}>({b})), "{C} payload")
    expect(one != two && two != Kind{i}.None && same(two, two), "{C} case")
    expect(held.items == short && short != Held{i}(0, {k}<{T}>(), 0).items, "{C} field operand")
    expect(x.size == 2 && short.size == 1, "{C} still owned")
}
"#;

/// 可空容器。元素本身可空时，`List<Int?>?` 这类值目前不能建立绑定，与判等无关。
const NULLABLE: &str = r#"
fun maybe{i}(n: Int): {C}? = if (n == 0) null else if (n == 1) {k}<{T}>({a}, {b}) else {k}<{T}>({b}, {a})
fun nullable{i}(): Unit {
    val x: {C} = {k}<{T}>({a}, {b})
    val empty: {C} = {k}<{T}>()
    val first = maybe{i}(1)
    expect(first == maybe{i}(1) && first != maybe{i}(2) && first != maybe{i}(0), "{C} nullable")
    expect(maybe{i}(0) == maybe{i}(0) && same(first, maybe{i}(1)), "{C} nullable bound")
    expect(first == x && x == first && maybe{i}(0) != empty, "{C} mixed")
}
"#;

const BOXED: &str = r#"
value class Boxed{i}(val item: Box<{T}>)
fun boxed{i}(): Unit {
    val x: Box<{T}> = Box<{T}>({a})
    expect(x == Box<{T}>({a}) && x != Box<{T}>({b}) && same(x, x), "Box<{T}>")
    expect(Boxed{i}(Box<{T}>({a})) == Boxed{i}(Box<{T}>({a})), "Box<{T}> field")
}
"#;

fn fill(template: &str, index: usize, container: (&str, &str), element: usize) -> String {
    let (ty, equal, other) = ELEMENTS[element];
    template
        .replace("{C}", &format!("{}<{ty}>", container.0))
        .replace("{k}", container.1)
        .replace("{i}", &index.to_string())
        .replace("{T}", ty)
        .replace("{a}", equal)
        .replace("{b}", other)
}

fn run_matrix(container: (&str, &str)) {
    for chunk in (0..ELEMENTS.len()).collect::<Vec<_>>().chunks(6) {
        let mut source = DECLARATIONS.to_owned();
        let mut calls = String::new();
        for &element in chunk {
            source += &fill(POSITIONS, element, container, element);
            calls += &format!("    case{element}()\n");
            if !ELEMENTS[element].0.ends_with('?') {
                source += &fill(NULLABLE, element, container, element);
                calls += &format!("    nullable{element}()\n");
            }
        }
        source += &format!("fun main(): Unit {{\n{calls}    println(\"done\")\n}}\n");
        assert_both_native_entries(&source, b"done\n");
    }
}

#[test]
fn list_equality_covers_every_element_kind_and_position() {
    run_matrix(("List", "listOf"));
}

#[test]
fn array_equality_covers_every_element_kind_and_position() {
    run_matrix(("Array", "arrayOf"));
}

#[test]
fn mutable_list_equality_covers_every_element_kind_and_position() {
    run_matrix(("MutableList", "mutableListOf"));
}

#[test]
fn box_equality_compares_the_inner_value() {
    let mut source = DECLARATIONS.to_owned();
    let mut calls = String::new();
    // `Box` 只能装具体的 value class 或 enum class（L0117）。
    let boxable = ["Point", "Label", "Code", "Token", "Cell<List<Int>>"];
    for element in (0..ELEMENTS.len()).filter(|&element| boxable.contains(&ELEMENTS[element].0)) {
        source += &fill(BOXED, element, ("", ""), element);
        calls += &format!("    boxed{element}()\n");
    }
    source += &format!("fun main(): Unit {{\n{calls}    println(\"done\")\n}}\n");
    assert_both_native_entries(&source, b"done\n");
}

/// Guide 03：浮点元素按 IEEE 754，`NaN` 不等于自身，因此含 `NaN` 的容器也不等于自身；`-0.0 == 0.0`。
#[test]
fn floating_elements_follow_ieee_without_an_identity_shortcut() {
    assert_both_native_entries(
        r#"
import koven.algorithms.*
value class Row(val cells: List<Double>)
value class Cell(val item: Double)
fun nan(): Double { val zero = 0.0
    return zero / zero }
fun <T : Equatable> same(a: T, b: T): Boolean = a == b
fun main(): Unit {
    val odd = listOf(1.0, nan())
    val row = Row(listOf(nan()))
    val held = Box(Cell(nan()))
    println("${odd == odd} ${odd != odd} ${same(odd, odd)} ${row == row} ${held == held}")
    println("${listOf(0.0) == listOf(-0.0)} ${arrayOf(0.0f) == arrayOf(-0.0f)} ${Box(Cell(0.0)) == Box(Cell(-0.0))}")
    println("${listOf<Double?>(null) == listOf<Double?>(null)} ${listOf<Double?>(nan()) == listOf<Double?>(nan())}")
    println("${listOf(listOf(nan())).contains(odd)} ${listOf(listOf(0.0)).indexOf(listOf(-0.0))}")
}
"#,
        b"false true false false false\ntrue true true\ntrue false\nfalse 0\n",
    );
}

/// 递归类型经 `Box` 判等，不受布局展开上限影响。
#[test]
fn recursive_layouts_compare_through_boxes() {
    assert_both_native_entries(
        r#"
import koven.algorithms.*
enum class Tree { Leaf(text: String), Node(left: Box<Tree>, right: Box<Tree>) }
fun build(depth: Int, leaf: Int): Tree =
    if (depth == 0) Tree.Leaf("leaf${leaf}") else Tree.Node(Box(build(depth - 1, leaf * 2)), Box(build(depth - 1, leaf * 2 + 1)))
fun main(): Unit {
    println("${build(6, 0) == build(6, 0)} ${build(6, 0) == build(6, 1)} ${build(6, 0) == build(5, 0)}")
    println("${listOf(build(2, 0)).contains(build(2, 0))} ${arrayOf(build(2, 0)) == arrayOf(build(2, 1))}")
}
"#,
        b"true false false\ntrue false\n",
    );
}

/// 两侧只借用：右侧求值在左侧之后、比较之前；比较后原值可继续使用、追加或移走。
#[test]
fn operands_are_evaluated_once_in_order_and_stay_owned() {
    assert_both_native_entries(
        r#"
class Bag(val items: List<String>, var extra: MutableList<Int>) {
    fun sameItems(other: Bag): Boolean = this.items == other.items
    fun sameExtra(other: Bag): Boolean = extra == other.extra
}
fun make(tag: String): List<String> { println(tag)
    return listOf(tag.clone(), "x".clone()) }
fun edited(inout a: MutableList<Int>, b: MutableList<Int>): Boolean {
    val before = a == b
    a.add(2)
    return !before && a == b
}
fun take(own items: List<String>): Int = items.size
fun early(items: List<String>, stop: Boolean): Boolean {
    return make("held") == (if (stop) return items == items else make("held"))
}
fun main(): Unit {
    println("${make("L") == make("R")}")
    val kept = make("k")
    println("${kept == make("k")} ${early(kept, true)} ${early(kept, false)}")
    println("${take(kept)}")
    var a = mutableListOf(1)
    val b = mutableListOf(1, 2)
    println("${a == b}")
    println("${edited(&a, b)}")
    println("${a == b}")
    val left = Bag(listOf("p".clone()), mutableListOf(1))
    val right = Bag(listOf("p".clone()), mutableListOf(2))
    println("${left.sameItems(right)} ${left.sameExtra(right)} ${left.items == right.items} ${left.extra != right.extra}")
}
"#,
        b"L\nR\nfalse\nk\nk\nheld\nheld\nheld\ntrue true true\n2\nfalse\ntrue\ntrue\ntrue false true true\n",
    );
}

/// 普查 L1 第 2 行：含 String 的值类与枚举字段可直接比较，字段不被移走。
#[test]
fn move_only_fields_compare_in_place() {
    assert_both_native_entries(
        r#"
value class Name(val text: String)
enum class Mark { Word(text: String), Empty }
value class Deep(val name: Name, val mark: Mark)
class Item(val name: Name, val mark: Mark, val spare: Name?, val deep: Deep) {
    fun same(o: Item): Boolean = this.name == o.name && this.mark == o.mark && spare == o.spare
    fun deepSame(o: Item): Boolean = this.deep.name == o.deep.name && deep.mark != Mark.Word("a".clone())
}
fun item(text: String, spare: Boolean): Item =
    Item(Name(text.clone()), Mark.Word(text.clone()), if (spare) Name(text.clone()) else null, Deep(Name(text.clone()), Mark.Empty))
class Slot<T : Equatable>(val item: T) { fun same(o: Slot<T>): Boolean = this.item == o.item }
fun main(): Unit {
    val a = item("a", true)
    val b = item("a", true)
    val c = item("c", false)
    println("${a.same(b)} ${a.same(c)} ${c.same(c)} ${a.deepSame(b)} ${a.deepSame(c)}")
    println("${a.name == b.name} ${a.name == Name("a".clone())} ${item("z", true).name == a.name} ${a.spare == a.name}")
    println("${Slot(1).same(Slot(1))} ${Slot("s".clone()).same(Slot("t".clone()))} ${Slot(Name("n".clone())).same(Slot(Name("n".clone())))}")
    println(a.name.text)
}
"#,
        b"true false true true false\ntrue true false true\ntrue false true\na\n",
    );
}

/// 元素确定不可判等时仍是原有的结构化诊断。
#[test]
fn containers_of_non_equatable_elements_keep_their_diagnostics() {
    for (declaration, ty) in [
        ("class Plain(val x: Int)", "List<Plain>"),
        ("class Plain(val x: Int)", "Array<List<Plain?>>"),
        (
            "class Plain(val x: Int)\nvalue class Held(val p: Plain)",
            "Box<Held>",
        ),
        ("", "MutableList<Map<Int, Int>>"),
        ("", "List<(Int) -> Int>"),
        ("value class Held(val m: List<Rc<Int>>)", "Held"),
        // 递归中交换形参：`B` 只在第二层才进入被比较的存储。
        (
            "class Plain(val x: Int)\nenum class Swap<A, B> { More(a: A, rest: Box<Swap<B, A>>), End }",
            "Swap<Int, Plain>",
        ),
    ] {
        let direct = format!(
            "{declaration}\nfun f(a: {ty}, b: {ty}): Boolean = a == b\nfun main(): Unit {{}}\n"
        );
        let (code, stderr) = check(&direct);
        assert_eq!(code, Some(1), "{direct}\n{stderr}");
        assert!(stderr.contains("error[L0085]"), "{direct}\n{stderr}");
        let bound = format!(
            "{declaration}\nfun <T : Equatable> same(a: T, b: T): Boolean = a == b\nfun f(a: {ty}, b: {ty}): Boolean = same(a, b)\nfun main(): Unit {{}}\n"
        );
        let (code, stderr) = check(&bound);
        assert_eq!(code, Some(1), "{bound}\n{stderr}");
        assert!(stderr.contains("error[L0161]"), "{bound}\n{stderr}");
    }
}

/// `Box<T>?` 判等：两侧可空、一侧可空，以及作值类字段与递归枚举载荷；具名值、临时值都只借用。
#[test]
fn nullable_boxes_compare_their_payload() {
    assert_both_native_entries(
        r#"
value class Label(val text: String, val n: Int)
value class Held(val item: Box<Label>?)
enum class Tree { Leaf, Node(left: Box<Tree>?, n: Int) }
enum class Code { Empty, Number(n: Int) }
fun make(k: Int): Box<Label>? { println("make ${k}")
    if (k == 0) { return null }
    return Box(Label("s${k}", k)) }
fun both(a: Box<Label>?, b: Box<Label>?): Boolean = a == b
fun left(a: Box<Label>?, b: Box<Label>): Boolean = a == b
fun right(a: Box<Label>, b: Box<Label>?): Boolean = a != b
fun codes(a: Box<Code>?, b: Box<Code>?): Boolean = a == b
fun <T : Equatable> same(a: T, b: T): Boolean = a == b
fun main(): Unit {
    val a = make(1)
    val b = make(1)
    println("${a == b} ${a != b} ${same(a, b)} ${both(a, null)} ${both(null, b)} ${both(null, null)}")
    println("${left(a, Box(Label("s1", 1)))} ${left(null, Box(Label("s1", 1)))} ${right(Box(Label("s1", 2)), b)}")
    println("${make(1) == make(2)} ${make(0) == make(0)} ${make(3) != a}")
    println("${Held(make(4)) == Held(make(4))} ${Held(null) == Held(make(5))}")
    println("${Tree.Node(Box(Tree.Leaf), 1) == Tree.Node(Box(Tree.Leaf), 1)} ${Tree.Node(null, 1) == Tree.Node(Box(Tree.Leaf), 1)}")
    println("${codes(Box<Code>(Code.Number(1)), Box<Code>(Code.Number(1)))} ${codes(Box<Code>(Code.Empty), Box<Code>(Code.Number(1)))}")
}
"#,
        b"make 1\nmake 1\ntrue false true false false true\ntrue false true\nmake 1\nmake 2\nmake 0\nmake 0\nmake 3\nfalse true true\nmake 4\nmake 4\nmake 5\ntrue false\ntrue false\ntrue false\n",
    );
}

/// 能力表里 `Rc<T>` 与普通 class 不可判等，写成可空仍是 L0085。
#[test]
fn nullable_shared_and_class_owners_stay_incomparable() {
    for ty in ["Rc<Label>", "Res"] {
        let (code, stderr) = check(&format!(
            "value class Label(val text: String)\nclass Res(val n: Int)\nfun f(a: {ty}?, b: {ty}?): Boolean = a == b\nfun main(): Unit {{}}\n"
        ));
        assert_eq!(code, Some(1), "{ty}: {stderr}");
        assert!(stderr.contains("L0085"), "{ty}: {stderr}");
    }
}

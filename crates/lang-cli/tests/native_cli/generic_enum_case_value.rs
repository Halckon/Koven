//! SPEC-1338：泛型 enum 的 `when` 值条件 `G.N ->` 从主体类型取得类型实参。
use super::assert_both_native_entries;

/// Copyable 载荷：直接、嵌套、可空、泛型函数内、enum 自身方法内的短名与 `else` 混用。
#[test]
fn generic_enum_case_values_take_arguments_from_the_subject() {
    assert_both_native_entries(
        r#"enum class G<T> { N, M, S(v: T) }
enum class Own<T: Equatable> { N, M, S(v: T);
    fun own(): Int = when (this) { N -> 10
M -> 11
is S -> 12 }
}
fun direct(g: G<Int>): Int = when (g) { G.N -> 0
G.M -> 1
is G.S -> g.v }
fun nested(g: G<G<Int>>): Int = when (g) { G.N, G.M -> 0
is G.S -> when (g.v) { (G.N) -> 1
else -> 2 } }
fun maybe(g: G<Int>?): Int = when (g) { null -> 7
G.N -> 8
is G.M -> 9
is G.S -> g.v }
fun <T: Equatable> generic(g: G<T>): Int = when (g) { G.N -> 1
G.M -> 2
is G.S -> 3 }
fun state(g: G<Int>): Unit { when (g) { G.N -> println("n")
else -> println("other") } }
fun main(): Unit {
    val n: G<Int> = G.N
    val m: G<Int> = G.M
    println("${direct(n)}${direct(m)}${direct(G.S(5))}")
    val inner: G<G<Int>> = G.S(n)
    println("${nested(inner)}${nested(G.S(m))}${nested(G.N)}")
    println("${maybe(null)}${maybe(n)}${maybe(m)}${maybe(G.S(4))}")
    val own: Own<Int> = Own.N
    println("${generic(n)}${generic(m)}${generic(G.S(true))} ${own.own()}")
    state(n)
    state(m)
}
"#,
        b"015\n120\n7894\n123 10\nn\nother\n",
    );
}

/// MoveOnly 但可判等的载荷：借用、own 与临时主体都只比较 tag，不消费也不漏放载荷。
/// 借用载荷上的内层 `when` 与 MoveOnly 可空主体对 `is` 同样尚无原生支持，不在此覆盖。
#[test]
fn generic_enum_case_values_accept_move_only_payloads() {
    assert_both_native_entries(
        r#"enum class G<T> { N, M, S(v: T) }
fun direct(g: G<String>): Int = when (g) { G.N -> 0
G.M -> 1
is G.S -> g.v.length }
fun nested(g: G<G<String>>): Int = when (g) { G.N, G.M -> 0
else -> 3 }
fun make(full: Boolean): G<String> = if (full) G.S("t" + "mp") else G.M
fun temporary(full: Boolean): Int = when (make(full)) { G.N -> 0
G.M -> 1
else -> 2 }
fun eat(own g: G<String>): Int = when (g) { G.N -> 0
G.M -> 1
is G.S -> g.v.length }
fun <T: Equatable> generic(g: G<T>): Int = when (g) { G.N -> 1
G.M -> 2
is G.S -> 3 }
fun main(): Unit {
    val word = "ab" + "cd"
    val n: G<String> = G.N
    val m: G<String> = G.M
    println("${direct(n)}${direct(m)}${direct(G.S(word + "!"))}")
    println("${nested(G.S(G.M))}${nested(G.S(G.S("q" + word)))}")
    println("${temporary(true)}${temporary(false)}")
    println("${eat(G.S("abc" + "def"))}${eat(G.M)}${generic(n)}${generic(G.S(word))}")
}
"#,
        b"015\n33\n21\n6113\n",
    );
}

#[test]
fn generic_recursive_box_enum_and_swapped_params() {
    assert_both_native_entries(
        r#"enum class ListG<A> {
    More(a: A, rest: Box<ListG<A>>),
    End
}
enum class Swap<A, B> {
    More(a: A, rest: Box<Swap<B, A>>),
    End
}
fun <A> countList(s: ListG<A>): Int = when (s) {
    is ListG.End -> 0
    is ListG.More -> 1 + countList(s.rest.value)
}
fun <A, B> countSwap(s: Swap<A, B>): Int = when (s) {
    is Swap.End -> 0
    is Swap.More -> 1 + countSwap(s.rest.value)
}
fun main(): Unit {
    val xs: ListG<Int> = ListG.More(1, Box(ListG.More(2, Box(ListG.End))))
    val sw: Swap<Int, String> = Swap.More(1, Box(Swap.More("hi", Box(Swap.End))))
    println("${countList(xs)}:${countSwap(sw)}")
}
"#,
        b"2:2\n",
    );
}

#[test]
fn generic_enum_unused_recursive_and_mutual_variants() {
    assert_both_native_entries(
        r#"enum class ListG<T> {
    Nil,
    Cons(h: T, t: Box<ListG<T>>)
}
enum class ListR<T> {
    Nil,
    Cons(h: T, t: Rc<ListR<T>>)
}
enum class Swap<A, B> {
    End,
    More(a: A, rest: Box<Swap<B, A>>)
}
enum class Even<T> {
    Zero,
    Next(v: T, rest: Box<Odd<T>>)
}
enum class Odd<T> {
    One(v: T),
    Next(v: T, rest: Box<Even<T>>)
}
fun main(): Unit {
    val g: ListG<Int> = ListG.Nil
    val r: ListR<Int> = ListR.Nil
    val s: Swap<Int, String> = Swap.End
    val e1: Even<Int> = Even.Next(1, Box(Odd.One(2)))
    val e2: Even<Int> = Even.Next(1, Box(Odd.One(2)))
    val e3: Even<Int> = Even.Next(1, Box(Odd.One(3)))
    val z: Even<Int> = Even.Zero
    val isNil = when (r) {
        ListR.Nil -> true
        is ListR.Cons -> false
    }
    println("${e1 == e2}:${e1 == e3}:${g == g}:${isNil}:${s == s}:${z == z}")
}
"#,
        b"true:false:true:true:true:true\n",
    );
}

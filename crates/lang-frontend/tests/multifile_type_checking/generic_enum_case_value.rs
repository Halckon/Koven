//! SPEC-1338：泛型 enum 的 `when` 值条件从主体取得类型实参；其余规则与 `is` 形式相同。
use super::type_diagnostics::report;

const DECLARATIONS: &str = "package app\nenum class G<T> { N, M, S(v: T) }\n\
                            enum class H<T> { N, S(v: T) }\n";

fn codes(function: &str) -> Vec<String> {
    report(&[("app/main.ko", &format!("{DECLARATIONS}{function}"))])
        .into_iter()
        .map(|(code, ..)| code)
        .collect()
}

#[test]
fn case_values_accept_every_subject_the_is_form_accepts() {
    for function in [
        "fun f(g: G<Int>): Int = when (g) { G.N -> 0\nG.M -> 1\nis G.S -> 2 }",
        "fun f(g: G<Int>): Int = when (g) { G.N, G.M -> 0\nis G.S -> 2 }",
        "fun f(g: G<Int>): Int = when (g) { (G.N) -> 0\nelse -> 2 }",
        "fun f(g: G<G<Int>>): Int = when (g) { G.N, G.M -> 0\nis G.S -> 2 }",
        "fun f(g: G<Int>?): Int = when (g) { null -> 9\nG.N, G.M -> 0\nis G.S -> 2 }",
        "fun <T: Equatable> f(g: G<T>): Int = when (g) { G.N, G.M -> 0\nis G.S -> 2 }",
        "fun <T: Equatable> f(g: G<T>?): Int = when (g) { null -> 9\nG.N, G.M -> 0\nis G.S -> 2 }",
        // MoveOnly 但可判等的载荷。
        "fun f(g: G<String>): Int = when (g) { G.N, G.M -> 0\nis G.S -> g.v.length }",
        "fun f(own g: G<List<Int>>): Int = when (g) { G.N, G.M -> 0\nis G.S -> g.v.size }",
        // lambda 重载候选的试检查不采用外层 expected，但主体类型仍须可用。
        "fun use(own f: (Int) -> Int): Int = f(1)\nfun use(own f: (Int, Int) -> Int): Int = f(1, 2)\n\
         fun f(g: G<Int>): Int = use({ x -> when (g) { G.N, G.M -> x\nis G.S -> 2 } })",
    ] {
        assert!(
            codes(function).is_empty(),
            "{function}: {:?}",
            codes(function)
        );
    }
}

/// SPEC-1341：无载荷 unit enum case 条件只需比较 tag，不再要求主体满足 `Equatable`。
/// 与一般枚举值比较仍要求 `Equatable`。
#[test]
fn case_values_still_require_an_equatable_subject() {
    for function in [
        "fun <T: Copyable> f(g: G<T>): Unit { when (g) { G.N -> {}\nelse -> {} } }",
        "class R(val a: Int)\nfun f(g: G<R>): Unit { when (g) { G.N -> {}\nelse -> {} } }",
    ] {
        assert!(
            codes(function).is_empty(),
            "{function}: {:?}",
            codes(function)
        );
    }
    for function in [
        "fun <T: Copyable> f(g: G<T>, other: G<T>): Unit { when (g) { other -> {}\nelse -> {} } }",
        "class R(val a: Int)\nfun f(g: G<R>, other: G<R>): Unit { when (g) { other -> {}\nelse -> {} } }",
    ] {
        assert_eq!(codes(function), ["L0107"], "{function}");
    }
}

/// 只改变类型实参的来源：穷尽性、重复覆盖与不属于主体的 case 仍报原诊断。
#[test]
fn exhaustiveness_and_foreign_cases_keep_their_diagnostics() {
    for (function, expected) in [
        (
            "fun f(g: G<Int>): Int = when (g) { G.N -> 0\nis G.S -> 2 }",
            "L0111",
        ),
        (
            "fun f(g: G<Int>?): Int = when (g) { G.N, G.M -> 0\nis G.S -> 2 }",
            "L0111",
        ),
        (
            "fun f(g: G<Int>): Int = when (g) { G.N -> 0\nis G.N -> 1\nelse -> 2 }",
            "L0110",
        ),
        (
            "fun f(g: G<Int>): Int = when (g) { H.N -> 0\nelse -> 2 }",
            "L0144",
        ),
        (
            "fun f(g: Int): Int = when (g) { G.N -> 0\nelse -> 2 }",
            "L0144",
        ),
    ] {
        assert_eq!(codes(function), [expected], "{function}");
    }
}

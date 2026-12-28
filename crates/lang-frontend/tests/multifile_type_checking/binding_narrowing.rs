use super::*;

/// SPEC-1395：循环绑定与解构绑定是稳定 place；事实只在建立它的分支内、本轮内成立。
#[test]
fn loop_and_destructured_bindings_narrow_within_their_branch() {
    for (body, expected) in [
        ("for (x in xs) { if (x != null) { t = t + x } }", &[][..]),
        (
            "for (x in xs) { if (x == null) { continue }; t = t + x }",
            &[],
        ),
        (
            "for ((a, b) in ps) { if (a != null && b != null) { t = a + b } }",
            &[],
        ),
        ("for ((k, v) in m) { if (v != null) { t = k + v } }", &[]),
        ("val (a, b) = P(1, 2); if (a != null) { t = a + 1 }", &[]),
        ("for (e in es) { if (e is E.B) { t = e.n } }", &[]),
        (
            "for (x in xs) { if (x != null) { t = x }; t = t + x }",
            &["L0085"],
        ),
        (
            "for (x in xs) { t = t + x; if (x == null) { break } }",
            &["L0085"],
        ),
        (
            "val (a, b) = P(1, 2); if (a != null) { t = b + 1 }",
            &["L0085"],
        ),
    ] {
        let mut sources = SourceMap::new();
        let (source, file) = parsed(
            &mut sources,
            "bindings.ko",
            &format!(
                "value class P(val a: Int?, val b: Int?)\n\
                 enum class E {{ A, B(n: Int) }}\n\
                 fun run(m: Map<Int, Int?>): Unit {{\n\
                     val xs: List<Int?> = listOf(1, null)\n\
                     val ps = listOf(P(1, 2))\n\
                     val es = listOf(E.A, E.B(3))\n\
                     var t = 0\n\
                     {body}\n\
                 }}"
            ),
        );
        let inputs = [SourceUnitInput::new("root", "bindings.ko", source, &file)];
        let (name_environment, type_environment) = standard_environments();
        let names = validated_names(&sources, &inputs, &name_environment);
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
            .expect("typed product");
        assert_eq!(
            typed
                .body_diagnostics()
                .iter()
                .map(|diagnostic| diagnostic.code().to_string())
                .collect::<Vec<_>>(),
            expected,
            "{body}"
        );
    }
}

/// SPEC-1522：排除两个 case 之一后离开，形参、`for`、解构绑定与局部 `val` 一样可读另一个 case 的载荷。
/// 证明只补全载荷读取，整值仍是枚举根类型；不能唯一确定 case、可改写或没有离开时照旧拒绝。
#[test]
fn excluding_one_case_leaves_the_other_payload_on_every_stable_binding() {
    let rest = "if (e is E.A) { return }; t = e.n";
    for (body, expected) in [
        (
            format!("fun f(e: E): Unit {{ var t = 0; {rest} }}"),
            &[][..],
        ),
        (
            format!("fun f(own e: E): Unit {{ var t = 0; {rest} }}"),
            &[],
        ),
        (
            format!("fun f(p: P): Unit {{ var t = 0; val (e, k) = p; {rest} }}"),
            &[],
        ),
        (
            "fun f(es: List<E>): Unit { var t = 0
                for (e in es) { if (e is E.A) { continue }; t = e.n } }"
                .into(),
            &[],
        ),
        (
            "fun f(m: Map<Int, E>): Unit { var t = 0
                for ((k, e) in m) { if (e is E.A) { break }; t = k + e.n } }"
                .into(),
            &[],
        ),
        // 整值未改类型：仍可穷尽匹配，也可再作 `is` 判断。
        (
            "fun f(e: E): Int { if (e is E.A) { return 0 }; val k = e.n
                return when (e) { is E.A -> 1; is E.B -> k + e.n } }"
                .into(),
            &[],
        ),
        // 事实不跨轮，也不在离开之前成立。
        (
            "fun f(es: List<E>): Unit { var t = 0
                for (e in es) { t = e.n; if (e is E.A) { continue } } }"
                .into(),
            &["L0113"],
        ),
        (
            "fun f(e: E): Unit { var t = 0; if (e is E.A) { t = 1 }; t = e.n }".into(),
            &["L0113"],
        ),
        (
            "fun f(e: E, b: Boolean): Unit { var t = 0
                if (b) { t = 1 } else if (e is E.A) { return }; t = e.n }"
                .into(),
            &["L0113"],
        ),
        // 剩余两个 case，或形参可改写。
        (
            "fun f(e: T): Int { if (e is T.A) { return 0 }; return e.n }".into(),
            &["L0113"],
        ),
        (
            "fun f(inout e: E): Int { if (e is E.A) { return 0 }; e = E.A; return e.n }".into(),
            &["L0113"],
        ),
    ] {
        let mut sources = SourceMap::new();
        let (source, file) = parsed(
            &mut sources,
            "remaining.ko",
            &format!(
                "enum class E {{ A, B(n: Int) }}
                enum class T {{ A, B(n: Int), C(n: Int) }}
                value class P(val e: E, val k: Int)
                {body}"
            ),
        );
        let inputs = [SourceUnitInput::new("root", "remaining.ko", source, &file)];
        let (name_environment, type_environment) = standard_environments();
        let names = validated_names(&sources, &inputs, &name_environment);
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
            .expect("typed product");
        assert_eq!(
            typed
                .body_diagnostics()
                .iter()
                .map(|diagnostic| diagnostic.code().to_string())
                .collect::<Vec<_>>(),
            expected,
            "{body}"
        );
    }
}

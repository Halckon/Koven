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

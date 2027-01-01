use crate::ssa::{integer_range_value_tests::collect_sources, verify::verify_program};

#[test]
fn copyable_discard_underscore_locals_pass_refine_subset() {
    let sources = [
        r#"fun entry(): Unit { val xs = listOf(10, 20); val _ = xs[0] }"#,
        r#"enum class E { A, B }
fun entry(): Unit { val _ = E.A }"#,
        r#"enum class P { Ok(v: Int), Err }
fun entry(): Unit { val _ = P.Ok(42) }"#,
        r#"value class V(val x: Int)
fun entry(): Unit { val _ = V(9) }"#,
    ]
    .map(str::to_owned);
    let outcomes = collect_sources(&sources);
    assert_eq!(outcomes.len(), sources.len() * 2);
    for (index, result) in outcomes.into_iter().enumerate() {
        let program = result
            .unwrap_or_else(|error| panic!("case={} unit={}: {error}", index / 2, index % 2 == 1));
        verify_program(&program).unwrap_or_else(|error| {
            panic!(
                "case={} unit={} verify: {error:?}",
                index / 2,
                index % 2 == 1
            )
        });
    }
}

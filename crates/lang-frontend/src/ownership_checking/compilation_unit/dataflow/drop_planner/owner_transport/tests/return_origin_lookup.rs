//! Count actual planner return-origin probes over admitted source, not elapsed time.
use super::*;

#[test]
fn planned_returns_do_not_scan_prior_origins_for_each_expression() {
    let measure = |count| {
        let mut text = String::new();
        for i in 0..count {
            use std::fmt::Write;
            writeln!(
                text,
                "fun ordinary{i}(source: String): borrow String from source = source
fun <T> carrier{i}(source: List<T>): View<T> from source {{ return rangeView(source, 0, 1) }}
fun run{i}(): Unit {{ val xs = listOf(\"alive\".clone()); borrow val part = carrier{i}(xs); observe(part); consume(xs) }}"
            )
            .unwrap();
        }
        text.push_str(
            "fun observe(v: View<String>): Unit {}\nfun consume(own xs: List<String>): Unit {}",
        );
        let fixture = Fixture::range_source(&[("return-origins.ko", &text)], 0);
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
        assert_eq!(owned.borrow_return_origins().len(), count);
        assert_eq!(owned.borrow_results().range_return_origins().len(), count);
        let mut measured = None;
        compare_and_inspect(&fixture, &fixture.parts(&owned), |checker| {
            let planner = super::super::super::DropPlanner::new(
                checker,
                super::super::super::liveness::build(checker, true).unwrap(),
            );
            let planner = planner.run().unwrap();
            measured = Some(planner.return_lookup_probe.get());
        });
        measured.unwrap()
    };
    let small @ [queries, work] = measure(8);
    let large @ [large_queries, large_work] = measure(16);
    eprintln!("return lookup [queries, work]: {small:?} -> {large:?}");
    assert!(queries >= 8 && large_queries > queries);
    assert_eq!(work, queries);
    assert_eq!(large_work, large_queries);
}

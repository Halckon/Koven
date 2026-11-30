//! Measure actual ordinary Unit last-use binding row visits, not synthetic receipts.
use super::*;

#[test]
fn last_use_visits_only_a_bounded_number_of_current_binding_rows() {
    let measure = |count| {
        use std::fmt::Write;
        let mut text = String::from(
            "fun view(source:String):borrow String from source=source\nfun read(source:String):Unit{}\nfun consume(own source:String):Unit{}\n",
        );
        for index in 0..count {
            writeln!(text, "fun run{index}():Unit{{val source = \"kept\".clone(); borrow val parent = view(source); borrow val alias = parent; read(alias); consume(source)}}").unwrap();
        }
        let fixture = Fixture::new(&[("last-use-work.ko", &text)]);
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.deferred().is_empty());
        assert_eq!(owned.borrow_results().bindings().len(), 2 * count);
        assert_eq!(owned.borrow_results().ends().len(), 2 * count);
        let mut visits = None;
        compare_and_inspect(&fixture, &fixture.parts(&owned), |checker| {
            let binding = &checker.borrow_results.bindings;
            let ends = &checker.borrow_results.ends;
            for (formed, retired) in binding.chunks_exact(2).zip(ends.chunks_exact(2)) {
                assert_eq!(formed[1].parent, Some(formed[0].binding));
                assert_eq!(retired[0].binding, formed[1].binding);
                assert_eq!(retired[1].binding, formed[0].binding);
                assert_eq!(retired[0].point, retired[1].point);
            }
            visits = Some(checker.test_state.last_use_binding_visits.get());
        });
        visits.unwrap()
    };
    let (small, large) = (measure(8), measure(16));
    eprintln!("last-use binding rows for 8/16 functions: {small}/{large}");
    assert!(small <= 8 * 10 && large <= 16 * 10);
}

#[test]
fn last_use_binding_rows_do_not_publish_after_an_assignment_rolls_back() {
    let text = "fun view(source:String):borrow String from source=source
fun read(source:String):Unit{}
fun run():Unit { var source = \"kept\".clone(); borrow val parent = view(source); borrow val alias = parent; source = \"rejected\".clone(); read(alias) }";
    let fixture = Fixture::new(&[("last-use-rollback.ko", text)]);
    let owned = fixture.shared();
    let [diagnostic] = owned.diagnostics() else {
        panic!(
            "the active child keeps the replaced source borrowed: {:?}",
            owned.diagnostics()
        );
    };
    assert_eq!(diagnostic.code().to_string(), "L0135");
    assert_eq!(
        fixture.sources.slice(diagnostic.primary_span()),
        Ok("source")
    );
    assert!(owned.borrow_results().bindings().is_empty());
    assert!(owned.borrow_results().ends().is_empty());
    assert!(owned.loans().is_empty());
    assert!(owned.drops().is_empty());
    assert!(owned.validate().is_err());
}

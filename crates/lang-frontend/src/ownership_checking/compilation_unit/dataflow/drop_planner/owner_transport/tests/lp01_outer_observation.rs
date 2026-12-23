//! Observe real uncommitted planner rows; the ordinary route stays refused.
use super::super::super::PlannerDropTarget;
use super::*;

#[test]
fn lp01_outer_local_observes_both_edges_and_original_lexical_drop() {
    const SOURCE: &str = include_str!(
        "../../../../../../../../../conformance/refine-extended/pending/lp01_outer_live_fresh_carrier.ko"
    );
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("lp01-outer-raw.ko", SOURCE, rooted);
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty());
        assert!(!owned.deferred().is_empty(), "ordinary route stays closed");
        let outer = fixture.local(0, "outer");
        with_fixture_checker(&fixture, &fixture.parts(&owned), false, |checker| {
            let _ = checker.run().unwrap();
            assert!(checker.diagnostics.is_empty());
            let formed = fixture.expression(0, r#"Guard("drop ${i}")"#);
            let mut locals = checker.parsed.ast().items().iter().filter_map(|(_, row)| {
                let crate::parser::Item::Variable {
                    name, initializer, ..
                } = row.payload()
                else {
                    return None;
                };
                if *initializer == formed {
                    checker.marker_symbol(*name).copied()
                } else {
                    None
                }
            });
            let carrier = locals.next().expect("typed carrier local");
            assert!(locals.next().is_none());
            use super::super::super::partial_resource::fresh_loop::outer_observation::Probe;
            assert!(Probe::checked(checker, carrier, outer).is_none());
            let probe =
                Probe::checked(checker, outer, carrier).expect("typed lexical outer and carrier");
            let mut planner = super::super::super::DropPlanner::new(
                checker,
                super::super::super::liveness::build(checker, true).unwrap(),
            );
            planner.partial_resource.outer_probe = Some(Box::new(probe));
            let planner = planner.run().unwrap();
            let probe = planner.partial_resource.outer_probe.as_ref().unwrap();
            let post = probe
                .seal(&planner.facts, &planner.resource_deferred)
                .expect(
                    "one actual outer identity over both edges and original lexical retirement",
                );
            assert_eq!(post.target(), PlannerDropTarget::Named(outer));
            assert!(planner.partial_resource.loop_receipts.is_empty());
            assert!(planner.partial_resource.mixed_loop_plans.is_none());
            let without_post: Vec<_> = planner
                .facts
                .iter()
                .copied()
                .filter(|row| *row != post)
                .collect();
            assert!(
                probe
                    .seal(&without_post, &planner.resource_deferred)
                    .is_none()
            );
        });
    }
}

#[test]
fn lp01_outer_break_observes_raw_edges_and_actual_header_exit() {
    const SOURCE: &str = include_str!(
        "../../../../../../../../../conformance/refine-extended/pending/lp01_outer_live_fresh_carrier.ko"
    );
    let jump = r#"if (i == 3) { println("jump"); continue }"#;
    assert_eq!(SOURCE.matches(jump).count(), 1);
    let source = SOURCE.replacen(jump, r#"if (i == 3) { println("jump"); break }"#, 1);
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("lp01-outer-break-raw.ko", &source, rooted);
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty());
        assert!(!owned.deferred().is_empty(), "ordinary route stays closed");
        let outer = fixture.local(0, "outer");
        with_fixture_checker(&fixture, &fixture.parts(&owned), false, |checker| {
            let _ = checker.run().unwrap();
            assert!(checker.diagnostics.is_empty());
            let formed = fixture.expression(0, r#"Guard("drop ${i}")"#);
            let mut locals = checker.parsed.ast().items().iter().filter_map(|(_, row)| {
                let crate::parser::Item::Variable {
                    name, initializer, ..
                } = row.payload()
                else {
                    return None;
                };
                if *initializer == formed {
                    checker.marker_symbol(*name).copied()
                } else {
                    None
                }
            });
            let carrier = locals.next().expect("typed carrier local");
            assert!(locals.next().is_none());
            use super::super::super::partial_resource::fresh_loop::outer_observation::Probe;
            assert!(
                Probe::checked(checker, outer, carrier).is_some(),
                "the typed Break shape is now recognized; the ordinary test still cannot publish a plan"
            );
            assert!(Probe::checked_break_diagnostic(checker, carrier, outer).is_none());
            let probe = Probe::checked_break_diagnostic(checker, outer, carrier)
                .expect("typed lexical outer and carrier");
            let mut planner = super::super::super::DropPlanner::new(
                checker,
                super::super::super::liveness::build(checker, true).unwrap(),
            );
            planner.partial_resource.outer_probe = Some(Box::new(probe));
            let planner = planner.run().unwrap();
            let probe = planner.partial_resource.outer_probe.as_ref().unwrap();
            let post = probe
                .observed_break_post(&planner.facts, &planner.resource_deferred)
                .expect(
                    "one actual outer identity on break, natural, and ordinary header exit with original lexical retirement",
                );
            assert_eq!(post.target(), PlannerDropTarget::Named(outer));
            assert!(planner.partial_resource.loop_receipts.is_empty());
            assert!(planner.partial_resource.mixed_loop_plans.is_none());
            let without_post: Vec<_> = planner
                .facts
                .iter()
                .copied()
                .filter(|row| *row != post)
                .collect();
            assert!(
                probe
                    .observed_break_post(&without_post, &planner.resource_deferred)
                    .is_none()
            );
        });
    }
}

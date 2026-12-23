//! The actual bounded Break proof is sealed only after the outer owner survives the exit.
use super::*;

#[test]
fn mixed_loop_outer_break_requires_actual_exit_receipt_and_original_retirement() {
    use crate::ownership_checking::{MixedLoopTransfer, UnitDropPoint, UnitDropTarget};
    const SOURCE: &str = include_str!(
        "../../../../../../../../../../conformance/refine-extended/pending/lp01_outer_live_fresh_carrier.ko"
    );
    let jump = r#"if (i == 3) { println("jump"); continue }"#;
    assert_eq!(SOURCE.matches(jump).count(), 1);
    let text = SOURCE.replacen(jump, r#"if (i == 3) { println("jump"); break }"#, 1);
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("lp01-outer-break.ko", &text, rooted);
        let inputs = fixture.inputs();
        let final_types = crate::type_checking::complete_compilation_unit_types(
            &fixture.sources,
            &inputs,
            &fixture.names,
            &fixture.environment,
            fixture.typed.types(),
        )
        .unwrap()
        .to_owned_receipt();
        let (owned, proof) = crate::ownership_checking::check_with_mixed_loop_cleanup(
            &fixture.sources,
            &inputs,
            &fixture.names,
            &fixture.environment,
            &fixture.typed,
            &final_types,
        )
        .unwrap();
        assert!(owned.diagnostics().is_empty());
        let proof =
            proof.expect("actual break and header exit have an authenticated invariant owner");
        assert!(
            proof
                .validated_plan(&fixture.typed, &final_types, &owned)
                .is_none()
        );
        let plan = proof
            .validated_plan_with_invariant_outer(&fixture.typed, &final_types, &owned)
            .expect("only explicit consumer");
        let qualify =
            |source| UnitExpressionId::new(fixture.source(0), fixture.expression(0, source));
        assert_eq!(
            owned.deferred(),
            &[UnitOwnershipDeferredFact::new(
                plan.split.0,
                OwnershipDeferredReason::ResourceLifetime
            )]
        );
        assert_eq!(plan.transfer, MixedLoopTransfer::Break);
        assert_eq!(plan.guard.3, qualify("break"));
        assert_eq!(plan.loop_scope.1, qualify("i < 4"));
        assert_eq!(
            plan.points,
            [
                UnitDropPoint::AfterStatement(plan.loop_scope.2),
                UnitDropPoint::ControlTransfer(plan.guard.3)
            ]
        );
        assert!(
            plan.same_round_peers().is_none()
                && plan.ordered_peer.is_none()
                && plan.retained_callback.is_none()
                && plan.actions.iter().all(Vec::is_empty)
        );
        let outer = plan.invariant_outer().unwrap();
        assert_eq!(outer.symbol(), fixture.local(0, "outer"));
        assert_eq!(outer.formation(), qualify(r#"Guard("drop outer")"#));
        assert_eq!(
            outer.break_exit(),
            Some((plan.loop_scope.0, plan.loop_scope.1, plan.guard.3))
        );
        assert_eq!(
            outer.post_drop().point(),
            UnitDropPoint::AfterStatement(outer.function_body())
        );
        assert!(
            owned
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Named(outer.symbol()))
                .eq(std::iter::once(&outer.post_drop()))
        );
        assert!(
            proof
                .for_site(
                    fixture.typed.types(),
                    &final_types,
                    plan.caller,
                    plan.generation.0,
                    plan.guard.3
                )
                .is_none()
        );
        assert!(
            proof
                .for_site_with_invariant_outer(
                    fixture.typed.types(),
                    &final_types,
                    plan.caller,
                    plan.generation.0,
                    plan.guard.3
                )
                .is_some()
        );
        let (other, _) = crate::ownership_checking::check_with_mixed_loop_cleanup(
            &fixture.sources,
            &inputs,
            &fixture.names,
            &fixture.environment,
            &fixture.typed,
            &final_types,
        )
        .unwrap();
        assert!(
            proof
                .validated_plan_with_invariant_outer(&fixture.typed, &final_types, &other)
                .is_none()
        );
        // One otherwise legal outer read makes the shape fall outside the no-use invariant.
        let referenced = text.replace(
            "println(\"fallthrough\")",
            "show(outer); println(\"fallthrough\")",
        );
        assert_ne!(referenced, text);
        let fixture =
            Fixture::standard_source("lp01-outer-break-reference.ko", &referenced, rooted);
        let inputs = fixture.inputs();
        let final_types = crate::type_checking::complete_compilation_unit_types(
            &fixture.sources,
            &inputs,
            &fixture.names,
            &fixture.environment,
            fixture.typed.types(),
        )
        .unwrap()
        .to_owned_receipt();
        let (owned, proof) = crate::ownership_checking::check_with_mixed_loop_cleanup(
            &fixture.sources,
            &inputs,
            &fixture.names,
            &fixture.environment,
            &fixture.typed,
            &final_types,
        )
        .unwrap();
        assert!(owned.diagnostics().is_empty() && !owned.deferred().is_empty());
        assert!(proof.is_none());
    }
}

//! The two original outer roots remain separate until their actual lexical retirement.
use super::*;
use crate::ownership_checking::{MixedLoopTransfer, UnitDropPoint, UnitDropTarget};

const SOURCE: &str = include_str!(
    "../../../../../../../../../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko"
);
const SPLIT: &str = r#"if (take) { sink(item) } else { println("retain") }"#;

#[test]
fn two_invariant_outers_seal_only_original_continue_pair_and_lexical_drop_order() {
    for rooted in [false, true] {
        for count in [0, 2, 4] {
            assert_eq!(SOURCE.matches("i < 4").count(), 1);
            let text = SOURCE.replace("i < 4", &format!("i < {count}"));
            let fixture = Fixture::standard_source("lp01-two-outers.ko", &text, rooted);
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
            let qualify =
                |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
            let control = qualify(SPLIT);
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert_eq!(
                owned.deferred(),
                &[UnitOwnershipDeferredFact::new(
                    control,
                    OwnershipDeferredReason::ResourceLifetime
                )],
                "rooted={rooted}, count={count}"
            );
            let proof = proof.expect("actual two-outer Continue receipt");
            assert!(
                proof
                    .validated_plan(&fixture.typed, &final_types, &owned)
                    .is_none()
            );
            let plan = proof
                .validated_plan_with_invariant_outer(&fixture.typed, &final_types, &owned)
                .expect("exact mixed transaction");
            assert!(
                plan.invariant_outer().is_none(),
                "single-root accessor is not a pair"
            );
            let [older, younger] = plan.invariant_outers() else {
                panic!("exact two invariant owners");
            };
            assert_eq!(plan.split, (control, 1));
            assert_eq!(plan.transfer, MixedLoopTransfer::Continue);
            assert_eq!(plan.guard.3, qualify("continue"));
            assert_eq!(plan.generation.0, fixture.local(0, "item"));
            assert_eq!(plan.generation.1, qualify(r#"Guard("drop ${i}")"#));
            assert_eq!(
                plan.points,
                [
                    UnitDropPoint::AfterStatement(plan.loop_scope.2),
                    UnitDropPoint::ControlTransfer(plan.guard.3),
                ]
            );
            assert!(plan.actions.iter().all(Vec::is_empty));
            assert!(
                plan.ordered_peer.is_none()
                    && plan.same_round_peers().is_none()
                    && plan.retained_callback.is_none()
            );
            for (receipt, name, formation) in [
                (older, "older", r#"Guard("drop older")"#),
                (younger, "younger", r#"Guard("drop younger")"#),
            ] {
                assert_eq!(receipt.symbol(), fixture.local(0, name));
                assert_eq!(receipt.formation(), qualify(formation));
                assert_eq!(fixture.sources.slice(receipt.declaration()), Ok(name));
                assert_eq!(receipt.resource(), plan.generation.3);
                assert_eq!(receipt.break_exit(), None);
                assert!(receipt.common_borrow().is_none());
                assert_eq!(
                    receipt.post_drop().point(),
                    UnitDropPoint::AfterStatement(receipt.function_body())
                );
                assert_eq!(
                    receipt.post_drop().target(),
                    UnitDropTarget::Named(receipt.symbol())
                );
                assert!(!plan.points.contains(&receipt.post_drop().point()));
            }
            assert_eq!(older.frame(), younger.frame());
            assert_eq!(older.function_body(), younger.function_body());
            assert_ne!(older.formation(), younger.formation());
            let exact = owned
                .drops()
                .iter()
                .filter(|row| {
                    row.target() == UnitDropTarget::Named(older.symbol())
                        || row.target() == UnitDropTarget::Named(younger.symbol())
                })
                .copied()
                .collect::<Vec<_>>();
            assert_eq!(exact, [younger.post_drop(), older.post_drop()]);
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
        }
        // These shapes are legal source variants, but this new proof must not
        // admit an in-loop outer read, Break, or an arbitrary third outer.
        for text in [
            SOURCE.replace(
                "println(\"fallthrough\")",
                "show(younger); println(\"fallthrough\")",
            ),
            SOURCE.replace("continue", "break"),
            SOURCE
                .replace(
                    "    var i = 0",
                    "    val third = Guard(\"drop third\")\n    var i = 0",
                )
                .replace(
                    "    println(\"done\")",
                    "    show(third)\n    println(\"done\")",
                ),
        ] {
            let fixture = Fixture::standard_source("lp01-two-outers-neighbor.ko", &text, rooted);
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
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert!(
                !owned.deferred().is_empty(),
                "neighbor must retain the existing refusal"
            );
            assert!(proof.is_none(), "neighbor must not acquire pair authority");
        }
    }
}

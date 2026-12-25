//! The two original outer roots remain separate until their actual lexical retirement.
use super::*;
use crate::{
    name_resolution::SymbolKind,
    ownership_checking::{MixedLoopTransfer, UnitDropPoint, UnitDropTarget},
    parser::NameMarker,
};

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
            // Find the real work body and its actual While before finding
            // bindings. The equally named show(item: Guard) formal is not
            // the variable born inside this loop.
            let unit = fixture.source(0);
            let file = &fixture.parsed[0];
            let ast = file.ast();
            let [work] = fixture
                .names
                .names()
                .index()
                .declarations()
                .iter()
                .filter(|row| {
                    row.name() == "work"
                        && row.kind() == SymbolKind::Function
                        && row.source_unit() == unit
                        && file.roots().contains(&row.root())
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one authored work declaration")
            };
            assert_eq!(plan.caller, UnitItemId::new(unit, work.root()));
            let Item::Function {
                form:
                    FunctionForm::Explicit {
                        body: FunctionBody::Block(body),
                        ..
                    },
                ..
            } = ast.items().get(work.root()).unwrap().payload()
            else {
                panic!("real work body")
            };
            let elements = |scope| match ast.statements().get(scope).unwrap().payload() {
                Statement::Block { elements } | Statement::ControlBody { elements } => {
                    elements.as_slice()
                }
                _ => panic!("ordinary lexical body"),
            };
            let [loop_site] = elements(*body)
                .iter()
                .copied()
                .filter(|stmt| {
                    matches!(
                        ast.statements().get(*stmt).unwrap().payload(),
                        Statement::While { .. }
                    )
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one authored work loop")
            };
            let Statement::While {
                condition,
                body: loop_body,
                ..
            } = ast.statements().get(loop_site).unwrap().payload()
            else {
                unreachable!()
            };
            assert_eq!(
                plan.loop_scope,
                (
                    UnitStatementId::new(unit, loop_site),
                    UnitExpressionId::new(unit, *condition),
                    UnitStatementId::new(unit, *loop_body)
                )
            );
            let resolution = fixture.names.names().source_units()[unit.index()].resolution();
            let local = |scope, name: &str, formation| {
                let [marker] = elements(scope)
                    .iter()
                    .filter_map(|stmt| {
                        let Statement::LocalVariable { declaration } =
                            ast.statements().get(*stmt).ok()?.payload()
                        else {
                            return None;
                        };
                        let Item::Variable {
                            name: NameMarker::Present(marker),
                            initializer,
                            ..
                        } = ast.items().get(*declaration).ok()?.payload()
                        else {
                            return None;
                        };
                        (fixture.sources.slice(*marker) == Ok(name)
                            && UnitExpressionId::new(unit, *initializer) == formation)
                            .then_some(*marker)
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("unique actual lexical variable {name}")
                };
                let [symbol] = resolution
                    .symbols()
                    .iter()
                    .filter(|symbol| {
                        symbol.name() == name
                            && symbol.kind() == SymbolKind::Variable
                            && !symbol.is_synthetic()
                            && symbol.span() == marker
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual local binding for {name}")
                };
                UnitSymbolId::new(unit, symbol.id())
            };
            assert_eq!(
                plan.generation.0,
                local(*loop_body, "item", qualify(r#"Guard("drop ${i}")"#))
            );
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
                assert_eq!(receipt.symbol(), local(*body, name, qualify(formation)));
                assert_eq!(receipt.function_body(), UnitStatementId::new(unit, *body));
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

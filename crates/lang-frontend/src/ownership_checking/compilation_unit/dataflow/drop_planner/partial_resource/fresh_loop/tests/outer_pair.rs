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
    seal_original_pair(MixedLoopTransfer::Continue, "continue");
}

#[test]
fn two_invariant_outers_seal_bare_break_pair_and_lexical_drop_order() {
    seal_original_pair(MixedLoopTransfer::Break, "break");
}

fn seal_original_pair(transfer: MixedLoopTransfer, jump: &str) {
    for rooted in [false, true] {
        for count in [0, 2, 4] {
            assert_eq!(SOURCE.matches("i < 4").count(), 1);
            let text = SOURCE
                .replace("i < 4", &format!("i < {count}"))
                .replace("continue", jump);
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
            let proof = proof.expect("actual two-outer transfer receipt");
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
            assert_eq!(plan.transfer, transfer);
            assert_eq!(plan.guard.3, qualify(jump));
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
                assert_eq!(
                    receipt.break_exit(),
                    (transfer == MixedLoopTransfer::Break).then_some((
                        plan.loop_scope.0,
                        plan.loop_scope.1,
                        plan.guard.3
                    ))
                );
                assert!(receipt.return_drop().is_none());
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
        // These legal neighbors retain their existing refusal. Exercise each
        // transfer's own distinct read and extra-root boundary only once.
        // LP-X01 permits the pre-guard older Borrow for Break; a post-guard read remains excluded.
        let unsupported_read = if transfer == MixedLoopTransfer::Break {
            SOURCE.replace("continue", "break").replace(
                "println(\"fallthrough\")",
                "show(older); println(\"fallthrough\")",
            )
        } else {
            SOURCE.replace(
                "println(\"fallthrough\")",
                "show(younger); println(\"fallthrough\")",
            )
        };
        let third = SOURCE
            .replace("continue", jump)
            .replace(
                "    var i = 0",
                "    val third = Guard(\"drop third\")\n    var i = 0",
            )
            .replace(
                "    println(\"done\")",
                "    show(third)\n    println(\"done\")",
            );
        for text in [unsupported_read, third] {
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

// Unlike the previous unresolved diagnostic, this is a strict scoped
// positive: no proof or missing actual completed loan end is a test failure.
#[test]
fn two_invariant_outers_seal_actual_older_common_tail_borrow() {
    assert_two_outer_common_tail("older", "continue");
}

#[test]
fn two_invariant_outers_seal_approved_common_tail_root_transfer() {
    assert_two_outer_common_tail("older", "break");
    assert_two_outer_common_tail("younger", "continue");
}

fn assert_two_outer_common_tail(root: &str, transfer: &str) {
    use crate::ownership_checking::{LoanKind, UnitLoanTarget};
    const ANCHOR: &str = "        take = !take\n";
    assert_eq!(SOURCE.matches(ANCHOR).count(), 1);
    let call_text = format!("show({root})");
    let text = SOURCE
        .replacen(ANCHOR, &format!("        {call_text}\n{ANCHOR}"), 1)
        .replacen("continue", transfer, 1);
    let offset = text.find(&call_text).unwrap();
    assert_eq!(text.matches(&call_text).count(), 2);
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("lp01-two-outer-common.ko", &text, rooted);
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
        let qualify = |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
        let [call] = fixture.parsed[0]
            .ast()
            .expressions()
            .iter()
            .filter_map(|(id, node)| {
                (node.span().start() == offset
                    && fixture.sources.slice(node.span()) == Ok(call_text.as_str()))
                .then_some(UnitExpressionId::new(fixture.source(0), id))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual in-loop call, not the lexical suffix");
        };
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert_eq!(
            owned.deferred(),
            &[UnitOwnershipDeferredFact::new(
                qualify(SPLIT),
                OwnershipDeferredReason::ResourceLifetime
            )]
        );
        let proof = proof.expect("actual pair common-tail receipt");
        assert!(
            proof
                .validated_plan(&fixture.typed, &final_types, &owned)
                .is_none()
        );
        let plan = proof
            .validated_plan_with_invariant_outer(&fixture.typed, &final_types, &owned)
            .expect("actual scoped same-transaction pair");
        let [older, younger] = plan.invariant_outers() else {
            panic!("exact two invariant roots");
        };
        assert_eq!(older.symbol(), fixture.local(0, "older"));
        assert_eq!(younger.symbol(), fixture.local(0, "younger"));
        assert_ne!(older.symbol(), younger.symbol());
        assert_eq!(older.formation(), qualify(r#"Guard("drop older")"#));
        assert_eq!(younger.formation(), qualify(r#"Guard("drop younger")"#));
        assert_eq!(plan.generation.1, qualify(r#"Guard("drop ${i}")"#));
        assert_eq!(
            plan.transfer,
            if transfer == "break" {
                MixedLoopTransfer::Break
            } else {
                MixedLoopTransfer::Continue
            }
        );
        assert_eq!(plan.guard.3, qualify(transfer));
        assert_eq!(plan.split, (qualify(SPLIT), 1));
        assert!(plan.actions.iter().all(Vec::is_empty));
        assert!(
            plan.ordered_peer.is_none()
                && plan.same_round_peers().is_none()
                && plan.retained_callback.is_none()
        );
        assert!(plan.invariant_outer().is_none());
        assert_eq!(older.frame(), younger.frame());
        assert_eq!(older.function_body(), younger.function_body());
        for outer in [older, younger] {
            assert_eq!(
                outer.break_exit(),
                (transfer == "break").then_some((
                    plan.loop_scope.0,
                    plan.loop_scope.1,
                    plan.guard.3
                ))
            );
            assert_eq!(outer.return_drop(), None);
            assert_eq!(
                outer.post_drop().point(),
                UnitDropPoint::AfterStatement(outer.function_body())
            );
            assert_eq!(
                outer.post_drop().target(),
                UnitDropTarget::Named(outer.symbol())
            );
            assert_eq!(outer.post_drop().value_origin(), outer.declaration());
        }
        let (selected, untouched) = if root == "older" {
            (older, younger)
        } else {
            (younger, older)
        };
        let borrow = selected
            .common_borrow()
            .expect("one actual selected root common-tail receipt");
        assert!(untouched.common_borrow().is_none());
        assert_eq!(borrow.call(), call);
        let loan = borrow.loan();
        assert_eq!(loan.call(), call);
        assert_eq!(loan.argument(), borrow.argument());
        assert_eq!(loan.begin_span().start(), offset + "show(".len());
        assert_eq!(fixture.sources.slice(loan.begin_span()), Ok(root));
        assert_eq!(
            fixture.sources.slice(loan.end_span()),
            Ok(call_text.as_str())
        );
        assert_eq!(loan.kind(), LoanKind::Shared);
        assert!(matches!(loan.target(), UnitLoanTarget::Place(place)
            if place.is_root() && place.root() == selected.symbol()));
        let end = borrow
            .completed_end()
            .expect("actual completed action, not just an end span");
        assert_eq!(end.loan(), loan);
        assert_eq!(end.point(), UnitDropPoint::CallReturn(call));
        assert_eq!(end.preceding_drops(), 0);
        assert_eq!(end.preceding_call_loan_ends(), 0);
        assert!(
            !owned
                .direct_call_loan_ends()
                .iter()
                .any(|row| row.loan().call() == call)
        );
        let root_drops = owned
            .drops()
            .iter()
            .filter(|row| {
                [older.symbol(), younger.symbol()]
                    .into_iter()
                    .any(|root| row.target() == UnitDropTarget::Named(root))
            })
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(root_drops, [younger.post_drop(), older.post_drop()]);
    }
}

#[test]
fn two_invariant_outers_common_tail_rejects_other_shapes_and_moved_roots() {
    const ANCHOR: &str = "        take = !take\n";
    let original = SOURCE.replacen(ANCHOR, "        show(older)\n        take = !take\n", 1);
    for rooted in [false, true] {
        // A second read, younger Break, and either common-tail Return
        // remain excluded after the two approved increments.
        for text in [
            SOURCE
                .replacen(ANCHOR, "        show(younger)\n        take = !take\n", 1)
                .replacen("continue", "break", 1),
            SOURCE
                .replacen(ANCHOR, "        show(younger)\n        take = !take\n", 1)
                .replacen("continue", "return", 1),
            original.replacen(
                "        show(older)\n",
                "        show(older)\n        show(older)\n",
                1,
            ),
            original.replacen(
                "        show(older)\n",
                "        show(older)\n        show(younger)\n",
                1,
            ),
            original.replacen("continue", "return", 1),
        ] {
            let fixture = Fixture::standard_source("lp01-two-outer-common-other.ko", &text, rooted);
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
            let (_, proof) = crate::ownership_checking::check_with_mixed_loop_cleanup(
                &fixture.sources,
                &inputs,
                &fixture.names,
                &fixture.environment,
                &fixture.typed,
                &final_types,
            )
            .unwrap();
            assert!(proof.is_none(), "unapproved common-tail shape: {text}");
        }
        for (common_root, jump) in [
            ("older", "continue"),
            ("older", "break"),
            ("younger", "continue"),
        ] {
            let common = format!("        show({common_root})\n");
            let base = SOURCE
                .replacen(ANCHOR, &format!("{common}{ANCHOR}"), 1)
                .replacen("continue", jump, 1);
            for root in ["older", "younger"] {
                let insertion = format!("        sink({root})\n        show({root})\n");
                let text = base.replacen(&common, &format!("{insertion}{common}"), 1);
                let read = format!("sink({root})\n        show(");
                let bad = text.find(&read).unwrap() + read.len();
                let fixture =
                    Fixture::standard_source("lp01-two-outer-common-moved.ko", &text, rooted);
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
                assert!(proof.is_none());
                assert!(
                    owned.diagnostics().iter().any(|diag| {
                        diag.code().to_string() == "L0131"
                            && diag.primary_span().start() == bad
                            && fixture.sources.slice(diag.primary_span()) == Ok(root)
                    }),
                    "expected actual moved root L0131: {:?}",
                    owned.diagnostics()
                );
            }
        }
    }
}

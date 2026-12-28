//! Ordinary FE publication only, independent of the previous private observer.
use super::*;
use crate::{
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action, UnitLoweringFacts,
    },
    parser::{FunctionBody, FunctionForm, Item, Statement},
    type_checking::{UnitExpressionId, UnitStatementId},
};

fn original() -> &'static str {
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/native_cli/runtime_constructor.rs"
    ))
    .split_once("const PREBOUND_MAP_CHOICE: &str = r#\"")
    .unwrap()
    .1
    .split_once("\"#;")
    .unwrap()
    .0
}

#[test]
fn ordinary_validated_retained_map_receipt_uses_actual_unit_rows() {
    let original = original();
    let renamed = original
        .replace("onLeft", "leftHandler")
        .replace("onRight", "rightHandler")
        .replace("selected", "chosen");
    let reversed = original.replace(
        "if (flag) onLeft else onRight",
        "if (flag) onRight else onLeft",
    );
    for rooted in [false, true] {
        for (source, chosen, reverse) in [
            (original, "selected", false),
            (renamed.as_str(), "chosen", false),
            (reversed.as_str(), "selected", true),
        ] {
            let f = Fixture::standard_source("cb-retained-map-public.ko", source, rooted);
            let owned = f
                .shared()
                .validate()
                .expect("actual ordinary ownership Unit");
            let resolve = |text: &str| UnitExpressionId::new(f.source(0), f.expression(0, text));
            let calls = [0, 1, 2].map(|key| resolve(&format!("table.withValue({key}, {chosen})")));
            let receipt = owned
                .retained_map_choice_at(calls[0])
                .expect("one actual public receipt");
            let (caller, scope) = receipt.scope();
            let unit = f.source(0);
            let declaration = &f.names.names().index().declarations()[caller.index()];
            assert_eq!(declaration.id(), caller);
            assert_eq!(declaration.source_unit(), unit);
            assert_eq!(declaration.name(), "visit");
            assert_eq!(declaration.kind(), SymbolKind::Function);
            let ast = f.parsed[0].ast();
            let Item::Function {
                form:
                    FunctionForm::Explicit {
                        body: FunctionBody::Block(block),
                        ..
                    },
                ..
            } = ast.items().get(declaration.root()).unwrap().payload()
            else {
                panic!("actual visit declaration body");
            };
            assert_eq!(scope, UnitStatementId::new(unit, *block));
            let Statement::Block { elements } = ast.statements().get(*block).unwrap().payload()
            else {
                panic!("actual authored block");
            };
            assert_eq!(owned.retained_map_choice(scope), Some(receipt));
            let (selector, split) = receipt.selection();
            let sig = f
                .typed
                .types()
                .signatures()
                .declaration(caller)
                .unwrap()
                .callable()
                .unwrap();
            let [table, left, right, flag] = sig.parameters() else {
                panic!("actual visit formals");
            };
            // The same file contains example's local `table`. Authenticate
            // each formal from the actual visit signature and its authored
            // declaration, never from a globally unique name.
            let resolution = f.names.names().source_units()[unit.index()].resolution();
            let [table, left, right, flag] =
                [table, left, right, flag].map(|formal| formal.symbol().unwrap());
            for (symbol, expected) in [table, left, right, flag]
                .into_iter()
                .zip(["table", "left", "right", "flag"])
            {
                assert_eq!(symbol.source_unit(), unit);
                let declared = &resolution.symbols()[symbol.symbol().index()];
                assert_eq!(declared.kind(), SymbolKind::ValueParameter);
                assert_eq!(f.sources.slice(declared.span()), Ok(expected));
                let body = ast.statements().get(*block).unwrap().span();
                let function = ast.items().get(declaration.root()).unwrap().span();
                assert_eq!(declared.span().source_id(), function.source_id());
                assert!(
                    function.start() <= declared.span().start()
                        && declared.span().end() < body.start()
                );
            }
            assert_eq!(selector.1, flag);
            let selector_span = ast
                .expressions()
                .get(selector.0.expression())
                .unwrap()
                .span();
            let [reference] = f.names.names().references_at(unit, selector_span) else {
                panic!("actual flag reference");
            };
            assert_eq!(reference.target(), &UnitReferenceTarget::Symbol(selector.1));
            let slice = |id: UnitExpressionId| {
                assert_eq!(id.source_unit(), unit);
                f.sources
                    .slice(ast.expressions().get(id.expression()).unwrap().span())
                    .unwrap()
            };
            assert_eq!(slice(selector.0), "flag");
            let names = if chosen == "chosen" {
                ["leftHandler", "rightHandler"]
            } else {
                ["onLeft", "onRight"]
            };
            let arms = if reverse { [names[1], names[0]] } else { names };
            assert_eq!(split.0, UnitStatementId::new(unit, elements[2]));
            assert_eq!(
                split.1,
                resolve(&format!("if (flag) {} else {}", arms[0], arms[1]))
            );
            assert_eq!(split.2, f.local(0, chosen));
            assert_eq!(receipt.receiver(), table);
            assert_eq!(elements.len(), 11);
            assert!(
                receipt
                    .ordered_statements()
                    .eq(elements.iter().map(|id| UnitStatementId::new(unit, *id)))
            );
            for (i, holder) in receipt.holders().iter().enumerate() {
                let (stmt, symbol, formation, _, _, arm) = holder.identities();
                let j = if reverse { 1 - i } else { i };
                assert_eq!(stmt, UnitStatementId::new(unit, elements[j]));
                assert_eq!(symbol, f.local(0, names[j]));
                let root_name = ["left", "right"][j];
                assert_eq!(
                    formation,
                    resolve(&format!(
                        "{{ item -> println({root_name}); println(item) }}"
                    ))
                );
                assert_eq!(slice(arm), arms[i]);
            }
            let expected_roots = [left, right];
            assert_eq!(
                receipt.roots().each_ref().map(|root| root.identities().0),
                expected_roots
            );
            assert_eq!(
                receipt
                    .holders()
                    .each_ref()
                    .map(|holder| holder.identities().3),
                if reverse {
                    [expected_roots[1], expected_roots[0]]
                } else {
                    expected_roots
                }
            );
            let (skips, selected, roots) = receipt.drops();
            for (i, holder) in receipt.holders().iter().enumerate() {
                assert_eq!(
                    skips[i].point(),
                    UnitDropPoint::BranchEntry {
                        control: split.1,
                        branch: i
                    }
                );
                assert_eq!(
                    skips[1 - i].target(),
                    UnitDropTarget::Named(holder.identities().1)
                );
                assert_eq!(
                    roots[i].point(),
                    UnitDropPoint::CallReturn(receipt.roots()[i].identities().2)
                );
                assert_eq!(roots[i].target(), UnitDropTarget::Named(expected_roots[i]));
            }
            assert_eq!(selected.point(), UnitDropPoint::CallReturn(calls[2]));
            assert_eq!(selected.target(), UnitDropTarget::Named(split.2));
            let expected = [skips[0], skips[1], selected, roots[0], roots[1]];
            assert!(
                owned
                    .ownership()
                    .drops()
                    .iter()
                    .filter(|row| expected
                        .iter()
                        .any(|expected| row.target() == expected.target()))
                    .eq(expected.iter())
            );
            for (call, site) in calls.into_iter().zip(receipt.sites()) {
                assert_eq!(owned.retained_map_choice_at(call), Some(receipt));
                assert_eq!(site.call().1, call);
                let actual = f
                    .typed
                    .types()
                    .map_with_value(call)
                    .expect("actual typed Map call");
                assert_eq!(
                    site.operands(),
                    [actual.receiver(), actual.key(), actual.action()]
                );
                // Resolve the actual source-qualified receiver operand
                // independently of the retained receipt's formal symbol.
                let receiver_span = ast
                    .expressions()
                    .get(actual.receiver().expression())
                    .unwrap()
                    .span();
                assert_eq!(actual.receiver().source_unit(), unit);
                let [reference] = f.names.names().references_at(unit, receiver_span) else {
                    panic!("actual visit receiver operand");
                };
                assert_eq!(reference.target(), &UnitReferenceTarget::Symbol(table));
                assert_eq!(f.sources.slice(receiver_span), Ok("table"));
                let (receiver_loan, receiver, key, action) = site.checked_rows();
                assert_eq!(
                    [receiver_loan.argument(), key.argument(), action.argument()],
                    site.operands()
                );
                assert!(owned.ownership().loans().contains(receiver_loan));
                assert!(owned.ownership().loans().contains(key));
                assert!(owned.ownership().loans().contains(action));
                assert!(owned.ownership().receiver_facts().contains(receiver));
                let (registered, removed) = site.retirement();
                assert_eq!(registered, removed);
                assert_eq!(
                    removed,
                    &[
                        Action::EndReceiverLoan(receiver.clone()),
                        Action::EndCallLoan(key.clone()),
                        Action::EndCallLoan(action.clone())
                    ]
                );
                assert!(owned.ownership().retained_alias_view(call).is_none());
                assert!(owned.ownership().conditional_alias_view(call).is_none());
                assert!(owned.ownership().map_callback_choice(call).is_none());
            }
            assert!(owned.retained_map_choice_at(split.1).is_none());
            println!(
                "ordinary CB receipt rooted={rooted} reverse={reverse} scope={scope:?} calls=3; frontend only"
            );
        }
        let unsupported = original.replace("if (hit)", "if (!hit)");
        let f = Fixture::standard_source("unsupported.ko", &unsupported, rooted);
        let owned = f
            .shared()
            .validate()
            .expect("legal source, no narrow receipt");
        let call =
            UnitExpressionId::new(f.source(0), f.expression(0, "table.withValue(0, selected)"));
        assert!(owned.retained_map_choice_at(call).is_none());
        // Keep the normal live-capture rejection for either backing root.
        for root in ["left", "right"] {
            let moved = original
                .replace("    println(left)\n    println(right)\n}", "}")
                .replace(
                    "    val last = table.withValue(2, selected)",
                    &format!("    take({root})\n    val last = table.withValue(2, selected)"),
                );
            let source = format!("fun take(own text: String): Unit {{}}\n{moved}");
            let f = Fixture::standard_source("moved-capture.ko", &source, rooted);
            let owned = f.shared();
            assert!(
                owned
                    .diagnostics()
                    .iter()
                    .any(|diag| diag.code().to_string() == "L0135")
            );
            assert!(owned.retained_map_choice.is_none());
            assert!(owned.validate().is_err());
        }
    }
}

#[test]
fn ordinary_retained_map_publication_rejects_ambiguous_and_missing_actual_rows() {
    let original = original();
    let f = Fixture::standard_source("cb-retained-map-final.ko", original, true);
    let mut raw = f.dataflow(&f.prepublication_parts());
    let choices = raw.retained_map_choices.clone();
    let seal = crate::ownership_checking::compilation_unit::retained_map_choice::take_sealed;
    assert!(seal(true, &mut raw).is_some());
    let [Some(proof)] = choices.as_slice() else {
        panic!("one actual candidate")
    };
    let drops = raw.drops.clone();
    raw.retained_map_choices = choices.clone();
    raw.drops.retain(|row| *row != proof.drops().1);
    assert!(seal(true, &mut raw).is_none());
    raw.drops = drops.clone();
    raw.retained_map_choices = choices.clone();
    raw.drops.push(proof.drops().1);
    assert!(
        seal(true, &mut raw).is_none(),
        "duplicate actual named drop"
    );
    raw.drops = drops;
    for mutate in 0..3 {
        raw.retained_map_choices = choices.clone();
        let candidate = raw.retained_map_choices[0].as_mut().unwrap();
        match mutate {
            0 => candidate.sites[0].removed.swap(0, 1),
            1 => candidate.sites[0].call = proof.sites()[1].call().1,
            2 => candidate.sites[0].key = proof.sites()[1].operands()[1],
            _ => unreachable!(),
        }
        assert!(
            seal(true, &mut raw).is_none(),
            "wrong actual receipt mutation {mutate}"
        );
    }
    let receivers = raw.receiver_facts.clone();
    raw.retained_map_choices = choices.clone();
    raw.receiver_facts
        .push(proof.sites()[0].checked_rows().1.clone());
    assert!(seal(true, &mut raw).is_none());
    raw.receiver_facts = receivers;
    let loans = raw.loans.clone();
    raw.retained_map_choices = choices.clone();
    raw.loans
        .retain(|row| row != proof.sites()[0].checked_rows().2);
    assert!(seal(true, &mut raw).is_none());
    raw.loans = loans;
    raw.retained_map_choices = [choices.clone(), choices.clone()].concat();
    assert!(seal(true, &mut raw).is_none());
    raw.retained_map_choices = choices.clone();
    assert!(seal(false, &mut raw).is_none());
    raw.retained_map_choices = choices.clone();
    let a = raw
        .drops
        .iter()
        .position(|row| *row == proof.drops().0[0])
        .unwrap();
    let b = raw
        .drops
        .iter()
        .position(|row| *row == proof.drops().0[1])
        .unwrap();
    raw.drops.swap(a, b);
    assert!(seal(true, &mut raw).is_none());

    // Two separately typed, valid exact source nominations confer no optional authority.
    let (body, _) = original.split_once("fun example(").unwrap();
    let second = body.replace("fun visit(", "fun visitAgain(");
    let both = format!("{original}\n{second}");
    let f = Fixture::standard_source("two-retained-map.ko", &both, true);
    let owned = f
        .shared()
        .validate()
        .expect("two sources are not a language rejection");
    assert!(owned.ownership().retained_map_choice.is_none());

    // A valid candidate cannot publish across another source's L0137 rejection.
    let escape=include_str!(concat!(env!("CARGO_MANIFEST_DIR"),"/../../scripts/loan_kernel/phase2_replay/tests/selected_capture/cb01_selected_capture_escape_rejected.ko"))
        .split_once("fun main()").unwrap().0;
    let f = Fixture::new(&[("a-main.ko", original), ("z-escape.ko", escape)]);
    let owned = f.shared();
    assert!(
        owned
            .diagnostics()
            .iter()
            .any(|diag| diag.code().to_string() == "L0137")
    );
    assert!(owned.retained_map_choice.is_none());
    assert!(owned.validate().is_err());

    // An independent, legal but deferred resource source is not an ordinary Unit.
    let pending = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko"
    ))
    .split_once("fun main()")
    .unwrap()
    .0
    // Exact still-excluded third invariant root from the existing LP
    // outer_pair neighbor control. Bare Break itself is now in scope.
    .replace(
        "    var i = 0",
        "    val third = Guard(\"drop third\")\n    var i = 0",
    )
    .replace(
        "    println(\"done\")",
        "    show(third)\n    println(\"done\")",
    );
    let f = Fixture::new(&[("a-main.ko", original), ("z-pending.ko", &pending)]);
    let owned = f.shared();
    assert!(owned.diagnostics().is_empty());
    let pending_unit = f.source(1);
    let split = UnitExpressionId::new(
        pending_unit,
        f.expression(1, r#"if (take) { sink(item) } else { println("retain") }"#),
    );
    assert!(
        owned.deferred().iter().any(|row| row.expression() == split
            && row.reason()
                == crate::ownership_checking::OwnershipDeferredReason::ResourceLifetime),
        "actual separate pending resource split: {:?}",
        owned.deferred()
    );
    assert!(
        owned
            .deferred()
            .iter()
            .all(|row| row.expression().source_unit() == pending_unit)
    );
    assert!(owned.retained_map_choice.is_none());
    assert!(owned.validate().is_err());
}

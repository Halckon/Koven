//! Raw actual planner diagnostic for the exact CB-01/02 composed source.
use super::super::super::cb_retained_map_raw::{self, DrainPath, IdentityEvent, Phase};
use super::*;
use crate::{
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{
        LoanKind, OwnershipBindingKind, UnitDropPoint, UnitDropTarget,
        UnitIterationCleanupAction as Action, UnitLoanTarget, UnitReceiverOwnershipKind,
        UnitReceiverOwnershipTarget,
    },
    parser::{Expression, Statement},
    type_checking::{
        BuiltinType, CallableResultSource, ParameterMode, UnitCallReceiverOrigin, UnitExpressionId,
    },
};

#[test]
fn original_prebound_map_choice_records_actual_raw_holder_and_call_retirement() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/native_cli/runtime_constructor.rs"
    ))
    .split_once("const PREBOUND_MAP_CHOICE: &str = r#\"")
    .unwrap()
    .1
    .split_once("\"#;")
    .unwrap()
    .0;
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("cb-retained-map.ko", source, rooted);
        let parts = fixture.prepublication_parts();
        with_fixture_checker(&fixture, &parts, false, |checker| {
            let unit = fixture.source(0);
            let id = |text| UnitExpressionId::new(unit, fixture.expression(0, text));
            let split = id("if (flag) onLeft else onRight");
            let calls = [
                "table.withValue(0, selected)",
                "table.withValue(1, selected)",
                "table.withValue(2, selected)",
            ]
            .map(id);
            let symbols = [
                fixture.symbol(0, "left"),
                fixture.symbol(0, "right"),
                fixture.local(0, "onLeft"),
                fixture.local(0, "onRight"),
                fixture.local(0, "selected"),
            ];
            let [_, _, _, _, chosen] = symbols;
            let descriptors = calls.map(|call| *checker.typed.map_with_value(call).unwrap());
            let ast = checker.parsed.ast();
            let reference = |expr: UnitExpressionId| {
                let span = ast.expressions().get(expr.expression()).unwrap().span();
                let [row] = fixture.names.names().references_at(unit, span) else {
                    panic!("one actual operand reference");
                };
                let UnitReferenceTarget::Symbol(symbol) = row.target() else {
                    panic!("actual symbol");
                };
                *symbol
            };
            let table = reference(descriptors[0].receiver());
            for descriptor in descriptors {
                assert_eq!(reference(descriptor.receiver()), table);
                assert_eq!(reference(descriptor.action()), chosen);
            }
            let [visit] = fixture
                .names
                .names()
                .index()
                .declarations()
                .iter()
                .filter(|declaration| {
                    declaration.source_unit() == unit
                        && declaration.kind() == SymbolKind::Function
                        && declaration.name() == "visit"
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact visit declaration")
            };
            let candidate = checker
                .retained_map_source_candidate(visit.id())
                .expect("source-only candidate, not cleanup proof");
            assert_eq!((candidate.split.1, candidate.split.2), (split, chosen));
            assert_eq!(
                candidate.holders.each_ref().map(|h| h.symbol),
                [symbols[2], symbols[3]]
            );
            assert_eq!(
                candidate.holders.each_ref().map(|h| h.capture.source),
                [symbols[0], symbols[1]]
            );
            let split_statement = candidate.split.0.statement();
            let (raw, rows, drains, identities) = cb_retained_map_raw::observe(
                checker.parsed.source_id(),
                symbols,
                split,
                split_statement,
                calls,
                || checker.run(),
            );
            let raw = raw.expect("one actual original planner traversal");
            assert!(checker.diagnostics.is_empty(), "{:?}", checker.diagnostics);
            assert!(raw.deferred.is_empty(), "{:?}", raw.deferred);
            for row in &rows {
                println!("cb-retained-map-raw rooted={rooted} {row:?}");
            }
            for (ordinal, event) in identities.iter().enumerate() {
                println!("cb-retained-map-identity rooted={rooted} ordinal={ordinal} {event:?}");
            }
            let [
                before,
                merged,
                first_before,
                first_after,
                miss_before,
                miss_after,
                last_before,
                last_after,
                finished,
            ] = rows.as_slice()
            else {
                panic!(
                    "exactly one real split, three normal call frontiers and final raw planner: {rows:?}"
                );
            };
            assert_eq!(
                (before.phase, before.expression, before.states.len()),
                (Phase::BeforeMerge, Some(split), 2)
            );
            assert_eq!(
                (merged.phase, merged.expression, merged.states.len()),
                (Phase::AfterMerge, Some(split), 1)
            );
            assert_eq!(
                (finished.phase, finished.expression),
                (Phase::Finished, None)
            );
            for (ordinal, drain) in drains.iter().enumerate() {
                println!(
                    "cb-retained-map-drain rooted={rooted} ordinal={ordinal} call={:?} path={:?} action={:?}",
                    drain.call, drain.path, drain.action
                );
            }
            assert_eq!(
                checker.bindings.get(&table).unwrap().kind(),
                OwnershipBindingKind::Shared
            );
            let analyzed_drops=raw.drops.iter().copied().filter(|row|matches!(row.target(), UnitDropTarget::Named(symbol) if symbols.contains(&symbol))).collect::<Vec<_>>();
            println!(
                "cb-retained-map-raw rooted={rooted} final planner drops={:?} analyzed drops={analyzed_drops:?}",
                finished.drops
            );
            for ((before, after), descriptor) in [
                (first_before, first_after),
                (miss_before, miss_after),
                (last_before, last_after),
            ]
            .into_iter()
            .zip(descriptors)
            {
                let call = descriptor.expression();
                assert_eq!(
                    (before.phase, before.expression, before.states.len()),
                    (Phase::BeforeReturn, Some(call), 1)
                );
                assert_eq!(
                    (after.phase, after.expression, after.states.len()),
                    (Phase::AfterReturn, Some(call), 1)
                );
                // These are the same traversal’s checked loan descriptors; actual
                // retirement still comes only from the captured planner actions.
                let rows = checker
                    .loans
                    .iter()
                    .filter(|loan| loan.call() == call)
                    .collect::<Vec<_>>();
                assert_eq!(rows.len(), 3, "three actual checked Map loans");
                for (operand, target) in [
                    (descriptor.receiver(), Some(table)),
                    (descriptor.key(), None),
                    (descriptor.action(), Some(chosen)),
                ] {
                    let [loan] = rows
                        .iter()
                        .copied()
                        .filter(|loan| loan.argument() == operand)
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one actual qualified loan");
                    };
                    assert_eq!(loan.kind(), LoanKind::Shared);
                    match (target, loan.target()) {
                        (Some(symbol), UnitLoanTarget::Place(place)) => {
                            assert!(place.is_root() && place.root() == symbol)
                        }
                        (None, actual @ UnitLoanTarget::Temporary(_)) => {
                            assert_eq!(actual, &UnitLoanTarget::Temporary(operand));
                        }
                        _ => panic!("wrong actual loan target {loan:?}"),
                    }
                }
                // Count actual per-site receiver registrations and direct/general
                // removals independently of the legacy direct-call-end table.
                let call_drains = drains
                    .iter()
                    .filter(|drain| drain.call == call)
                    .collect::<Vec<_>>();
                let pending = &before.states[0].pending;
                for operand in [descriptor.key(), descriptor.action()] {
                    let [registered] = pending
                        .iter()
                        .filter(|row| row.call() == call && row.argument() == operand)
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("UNRESOLVED: missing unique actual pending argument {operand:?}");
                    };
                    let [checked] = rows
                        .iter()
                        .copied()
                        .filter(|loan| loan.argument() == operand)
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one qualified checked argument");
                    };
                    assert_eq!(registered, checked);
                    let [removed] = call_drains.iter().copied().filter(|row|matches!(&row.action,Action::EndCallLoan(loan) if loan==registered)).collect::<Vec<_>>()[..] else {
                        panic!("UNRESOLVED: missing unique actual argument drain {operand:?}; {call_drains:?}");
                    };
                    assert!(matches!(
                        removed.path,
                        DrainPath::Direct | DrainPath::General
                    ));
                    assert!(!after.states[0].pending.contains(registered));
                }
                let checked_receivers = checker
                    .receiver_facts
                    .iter()
                    .filter(|row| row.call() == call)
                    .collect::<Vec<_>>();
                let pending_receivers = before.states[0]
                    .pending_receivers
                    .iter()
                    .filter(|row| row.call() == call)
                    .collect::<Vec<_>>();
                let removed_receivers = call_drains
                    .iter()
                    .copied()
                    .filter(|row| matches!(&row.action, Action::EndReceiverLoan(_)))
                    .collect::<Vec<_>>();
                let archived_receivers = after
                    .receiver_return_ends
                    .iter()
                    .filter(|row| row.receiver().call() == call)
                    .collect::<Vec<_>>();
                println!(
                    "cb-retained-map-receiver rooted={rooted} call={call:?} checked={checked_receivers:?} pending={pending_receivers:?} drained={removed_receivers:?} archived={archived_receivers:?}"
                );
                match (
                    checked_receivers.as_slice(),
                    pending_receivers.as_slice(),
                    removed_receivers.as_slice(),
                ) {
                    ([checked], [registered], [removed]) => {
                        assert_eq!(checked, registered);
                        assert_eq!(checked.kind(), UnitReceiverOwnershipKind::SharedLoan);
                        assert_eq!(
                            checked.source(),
                            UnitCallReceiverOrigin::Expression(descriptor.receiver())
                        );
                        assert!(
                            matches!(checked.target(),UnitReceiverOwnershipTarget::Place(place) if place.is_root() && place.root()==table)
                        );
                        assert!(
                            !checked.is_receiver_reservation()
                                && checked.activation_point().is_none()
                        );
                        assert_eq!(removed.path, DrainPath::General);
                        assert_eq!(
                            call_drains.len(),
                            3,
                            "exactly two argument and one receiver drain"
                        );
                        assert_eq!(
                            &removed.action,
                            &Action::EndReceiverLoan((**checked).clone())
                        );
                        assert!(!after.states[0].pending_receivers.contains(checked));
                        assert!(
                            raw.drops
                                .iter()
                                .all(|drop| drop.target() != UnitDropTarget::Named(table))
                        );
                        match archived_receivers.as_slice() {
                            [] => println!(
                                "UNRESOLVED: actual per-call receiver token removed; no existing receiver-return receipt"
                            ),
                            [end] => {
                                assert_eq!(end.receiver(), *checked);
                                assert_eq!(end.point(), UnitDropPoint::CallReturn(call));
                            }
                            _ => panic!("UNRESOLVED: ambiguous receiver return rows"),
                        }
                    }
                    _ => println!(
                        "UNRESOLVED: missing/ambiguous checked, pending, or removed receiver row"
                    ),
                }
                // Do not infer absent raw tokens or retirement from LoanFact end_span.
                // Print actual pending state, owner generations, source identity
                // and cleanup stream at each real return; later proof must use
                // only observed rows, not this diagnostic's successful exit.
                for action in after.actions.iter().filter(
                    |(_, action)| matches!(action,Action::EndCallLoan(loan) if loan.call()==call),
                ) {
                    assert_eq!(action.0, UnitDropPoint::CallReturn(call));
                }
            }
            // Touch actual state fields separately: each state records all 5
            // watched identities in source order; absence is meaningful.
            for row in &rows {
                assert!(row.live_after.iter().all(|symbol| symbols.contains(symbol)));
                for state in &row.states {
                    assert_eq!(state.owners.len(), 5);
                    assert_eq!(state.closures.len(), 5);
                    for (owner, symbol) in state.owners.iter().zip(symbols) {
                        assert!(owner.as_ref().is_none_or(|owner| owner.symbol == symbol));
                    }
                    assert!(
                        state
                            .pending
                            .iter()
                            .all(|loan| calls.contains(&loan.call()))
                    );
                }
            }
            println!(
                "cb-retained-map-raw rooted={rooted} actual raw loans and drop rows only; retained={:?} conditional={:?} inline={:?} direct-call-ends={:?}",
                raw.retained_aliases,
                raw.conditional_aliases,
                raw.map_callback_choices,
                raw.direct_call_loan_ends
            );
            // Preserve the exact actual ordered drains, not merely empty pending.
            assert_eq!(drains.len(), 9);
            for (i, ((before, after), descriptor)) in [
                (first_before, first_after),
                (miss_before, miss_after),
                (last_before, last_after),
            ]
            .into_iter()
            .zip(descriptors)
            .enumerate()
            {
                let call = descriptor.expression();
                let [receiver, key, action] = &drains[i * 3..i * 3 + 3] else {
                    unreachable!()
                };
                assert!(
                    [receiver, key, action]
                        .iter()
                        .all(|row| row.call == call && row.path == DrainPath::General)
                );
                let [receiver_fact] = before.states[0]
                    .pending_receivers
                    .iter()
                    .filter(|row| row.call() == call)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("UNRESOLVED: unique actual receiver pending token");
                };
                assert_eq!(
                    &receiver.action,
                    &Action::EndReceiverLoan(receiver_fact.clone())
                );
                for (drain, operand) in [(key, descriptor.key()), (action, descriptor.action())] {
                    let [actual] = checker
                        .loans
                        .iter()
                        .filter(|loan| loan.call() == call && loan.argument() == operand)
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("UNRESOLVED: unique actual checked argument loan");
                    };
                    let [pending] = before.states[0]
                        .pending
                        .iter()
                        .filter(|loan| loan.call() == call && loan.argument() == operand)
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("UNRESOLVED: unique actual pending argument loan");
                    };
                    assert_eq!(actual, pending);
                    assert_eq!(&drain.action, &Action::EndCallLoan(actual.clone()));
                    assert!(!after.states[0].pending.contains(actual));
                }
            }

            // Earlier before/after merge cuts occur *after* the branch takes.
            // Authenticate actual pre-split holder generations, exact opposite
            // BranchEntry Drop, and the actual taken owner in each arm, before
            // relating the separately materialized selected binding to its
            // three actual call frontiers. No joined closure origin is inferred.
            let [
                IdentityEvent::BeforeSplit {
                    statement: before_statement,
                    state: pre,
                },
                IdentityEvent::BranchEntry {
                    branch: 0,
                    facts: true_entry,
                },
                IdentityEvent::ArmStart(0),
                IdentityEvent::Taken {
                    branch: 0,
                    expression: true_take,
                    value: Some(taken_left),
                },
                IdentityEvent::ArmEnd(0),
                IdentityEvent::BranchEntry {
                    branch: 1,
                    facts: false_entry,
                },
                IdentityEvent::ArmStart(1),
                IdentityEvent::Taken {
                    branch: 1,
                    expression: false_take,
                    value: Some(taken_right),
                },
                IdentityEvent::ArmEnd(1),
                IdentityEvent::SelectedInserted {
                    statement: selected_statement,
                    symbol,
                    state: inserted,
                },
            ] = identities.as_slice()
            else {
                panic!(
                    "UNRESOLVED: expected exact actual pre-split / branch / insertion events, got {identities:?}"
                );
            };
            assert_eq!(*before_statement, split_statement);
            assert_eq!((*selected_statement, *symbol), (split_statement, chosen));
            let [
                Some(left),
                Some(right),
                Some(left_holder),
                Some(right_holder),
                None,
            ] = pre.owners.each_ref().map(Option::as_ref)
            else {
                panic!(
                    "UNRESOLVED: concrete holders and backing owners missing at actual pre-split: {pre:?}"
                );
            };
            assert_eq!(left.symbol, symbols[0]);
            assert_eq!(right.symbol, symbols[1]);
            assert_eq!(
                (left_holder.symbol, right_holder.symbol),
                (symbols[2], symbols[3])
            );
            let holders = [left_holder, right_holder];
            let actual_takes = [(*true_take, taken_left), (*false_take, taken_right)];
            for branch in 0..2 {
                assert_eq!(
                    pre.closures[branch + 2],
                    Some(candidate.holders[branch].capture.formation),
                    "UNRESOLVED: actual pre-split closure formation for branch {branch}"
                );
                assert_eq!(
                    pre.closure_asap[branch + 2],
                    Some(true),
                    "UNRESOLVED: actual pre-split closure ASAP retirement qualification for branch {branch}"
                );
                let (expression, taken) = actual_takes[branch];
                assert_eq!(reference(expression), holders[branch].symbol);
                assert_eq!(taken, holders[branch]);
                let opposite = holders[1 - branch];
                let [entry] = [true_entry, false_entry][branch].as_slice() else {
                    panic!("UNRESOLVED: one exact opposite-holder branch entry drop");
                };
                assert_eq!(
                    entry.point(),
                    UnitDropPoint::BranchEntry {
                        control: split,
                        branch
                    }
                );
                assert_eq!(entry.target(), UnitDropTarget::Named(opposite.symbol));
                assert_eq!(entry.value_origin(), opposite.origin);
                assert!(!entry.is_conditional_temporary());
            }
            let [
                Some(insert_left),
                Some(insert_right),
                None,
                None,
                Some(selected),
            ] = inserted.owners.each_ref().map(Option::as_ref)
            else {
                panic!(
                    "UNRESOLVED: expected one actual selected binding and both retained roots: {inserted:?}"
                );
            };
            assert_eq!((insert_left, insert_right), (left, right));
            assert_eq!(selected.symbol, chosen);
            for row in [
                first_before,
                first_after,
                miss_before,
                miss_after,
                last_before,
            ] {
                let [state] = row.states.as_slice() else {
                    unreachable!()
                };
                assert_eq!(state.owners[4].as_ref(), Some(selected));
                assert_eq!(
                    (state.owners[0].as_ref(), state.owners[1].as_ref()),
                    (Some(left), Some(right))
                );
                assert!(state.owners[2].is_none() && state.owners[3].is_none());
            }
            assert!(last_after.states[0].owners[4].is_none());
            let [end] = finished
                .drops
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Named(chosen))
                .collect::<Vec<_>>()[..]
            else {
                panic!("UNRESOLVED: one actual final selected drop");
            };
            assert_eq!(end.point(), UnitDropPoint::CallReturn(calls[2]));
            assert_eq!(end.value_origin(), selected.origin);
            // The candidate's root_reads identify the Name operands, not their
            // enclosing calls. Authenticate the two actual tail statements
            // and their typed call/argument mapping before comparing DropPoint.
            assert_eq!(candidate.scope.source_unit(), unit);
            let Statement::Block { elements } = ast
                .statements()
                .get(candidate.scope.statement())
                .unwrap()
                .payload()
            else {
                panic!("actual candidate block")
            };
            let [.., left_tail, right_tail] = elements.as_slice() else {
                panic!("two actual tail print statements");
            };
            let string = checker.typed.types().builtin(BuiltinType::String).unwrap();
            let unit_type = checker.typed.types().builtin(BuiltinType::Unit).unwrap();
            for ((root, read), statement) in [left, right]
                .into_iter()
                .zip(candidate.root_reads)
                .zip([*left_tail, *right_tail])
            {
                assert_eq!(read.source_unit(), unit);
                let Statement::Expression { expression } =
                    ast.statements().get(statement).unwrap().payload()
                else {
                    panic!("actual tail call statement")
                };
                let call = UnitExpressionId::new(unit, *expression);
                let call_node = ast.expressions().get(*expression).unwrap();
                let Expression::Call { arguments, .. } = call_node.payload() else {
                    panic!("actual root print call");
                };
                let [operand] = arguments.as_slice() else {
                    panic!("one actual root operand")
                };
                assert_eq!(UnitExpressionId::new(unit, operand.value), read);
                assert!(operand.mode_marker.is_none() && operand.named_prefix.is_none());
                assert_eq!(reference(read), root.symbol);
                assert_eq!(checker.typed.expression_type(read), Some(string));
                assert_eq!(checker.typed.symbol_type(root.symbol), Some(string));
                assert_eq!(call_node.span().source_id(), checker.parsed.source_id());
                let descriptor = checker.typed.call(call).expect("actual typed tail print");
                let [mapped] = descriptor.arguments() else {
                    panic!("one typed root argument mapping")
                };
                assert_eq!(descriptor.expression(), call);
                assert!(
                    descriptor.prints_line()
                        && !descriptor.aborts()
                        && descriptor.receiver().is_none()
                );
                assert_eq!(descriptor.result_source(), CallableResultSource::Owned);
                assert_eq!(descriptor.return_type(), unit_type);
                assert_eq!(checker.typed.expression_falls_through(call), Some(true));
                assert_eq!((mapped.argument_index(), mapped.parameter_index()), (0, 0));
                assert_eq!(mapped.mode(), ParameterMode::Borrow);
                assert_eq!(mapped.parameter_type(), string);
                assert!(!mapped.crosses_thread());
                let [drop] = finished
                    .drops
                    .iter()
                    .filter(|row| row.target() == UnitDropTarget::Named(root.symbol))
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("UNRESOLVED: one actual retained root retirement");
                };
                assert_eq!(drop.point(), UnitDropPoint::CallReturn(call));
                assert_eq!(drop.value_origin(), root.origin);
            }
            println!(
                "cb-retained-map-identity rooted={rooted} actual holder/take/insertion frontiers authenticated; no receipt or route claim"
            );
        });
    }
}

// No thread-local observer is installed. This is a separate actual planner
// traversal using its own scoped state and actual registered/removed rows.
#[test]
fn planner_owned_retained_map_proof_seals_only_exact_completed_root() {
    // Private, test-local projection only: index the three proven calls against
    // their actual final flat rows. This grants no ordinary Unit authority.
    use super::super::super::cb_retained_map_planner::Proof;
    use crate::{
        ownership_checking::{UnitDropFact, UnitLoanFact, UnitReceiverOwnershipFact},
        type_checking::UnitStatementId,
    };
    fn project(
        proofs: &[Proof],
        drops: &[UnitDropFact],
        loans: &[UnitLoanFact],
        receivers: &[UnitReceiverOwnershipFact],
    ) -> Option<std::collections::BTreeMap<UnitExpressionId, UnitStatementId>> {
        let [proof] = proofs else { return None };
        let source = &proof.source;
        if proof.selected.owner.is_some()
            || proof.selected.symbol != source.split.2
            || proof.taken != proof.holders
            || proof.selected_drop.point() != UnitDropPoint::CallReturn(source.sites[2].call)
            || proof.selected_drop.target() != UnitDropTarget::Named(proof.selected.symbol)
        {
            return None;
        }
        for i in 0..2 {
            if proof.holders[i].symbol != source.holders[i].symbol
                || proof.roots[i].symbol != source.roots[i].root
                || proof.skipped[i].point()
                    != (UnitDropPoint::BranchEntry {
                        control: source.split.1,
                        branch: i,
                    })
                || proof.skipped[i].target() != UnitDropTarget::Named(proof.holders[1 - i].symbol)
                || proof.root_drops[i].point() != UnitDropPoint::CallReturn(source.roots[i].call)
                || proof.root_drops[i].target() != UnitDropTarget::Named(proof.roots[i].symbol)
            {
                return None;
            }
        }
        for expected in proof
            .skipped
            .iter()
            .chain(&proof.root_drops)
            .chain([&proof.selected_drop])
        {
            let mut rows = drops.iter().filter(|row| row.target() == expected.target());
            if rows.next() != Some(expected) || rows.next().is_some() {
                return None;
            }
        }
        if drops
            .iter()
            .any(|row| row.target() == UnitDropTarget::Named(source.receiver))
        {
            return None;
        }
        let mut index = std::collections::BTreeMap::new();
        for (site, evidence) in source.sites.iter().zip(&proof.calls) {
            let expected = [
                &evidence.checked.receiver_loan,
                &evidence.checked.key,
                &evidence.checked.callback,
            ];
            let actual = loans
                .iter()
                .filter(|loan| loan.call() == site.call)
                .collect::<Vec<_>>();
            if actual.len() != 3
                || expected
                    .iter()
                    .zip([site.receiver, site.key, site.action])
                    .any(|(loan, operand)| {
                        loan.call() != site.call
                            || loan.argument() != operand
                            || actual.iter().filter(|row| *row == loan).count() != 1
                    })
            {
                return None;
            }
            let mut rows = receivers.iter().filter(|row| row.call() == site.call);
            if rows.next() != Some(&evidence.checked.receiver)
                || rows.next().is_some()
                || evidence.checked.receiver.call() != site.call
                || evidence.registered
                    != [
                        Action::EndReceiverLoan(evidence.checked.receiver.clone()),
                        Action::EndCallLoan(evidence.checked.key.clone()),
                        Action::EndCallLoan(evidence.checked.callback.clone()),
                    ]
                || evidence.removed != evidence.registered
                || index.insert(site.call, source.scope).is_some()
            {
                return None;
            }
        }
        Some(index)
    }
    let original = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/native_cli/runtime_constructor.rs"
    ))
    .split_once("const PREBOUND_MAP_CHOICE: &str = r#\"")
    .unwrap()
    .1
    .split_once("\"#;")
    .unwrap()
    .0;
    let renamed = original
        .replace("onLeft", "leftHandler")
        .replace("onRight", "rightHandler")
        .replace("selected", "chosen");
    let reversed = original.replace(
        "if (flag) onLeft else onRight",
        "if (flag) onRight else onLeft",
    );
    let negative = original.replace("if (hit)", "if (!hit)");
    for rooted in [false, true] {
        for (text, positive, reverse) in [
            (original, true, false),
            (renamed.as_str(), true, false),
            (reversed.as_str(), true, true),
            (negative.as_str(), false, false),
        ] {
            let fixture = Fixture::standard_source("cb-retained-map-planner.ko", text, rooted);
            let parts = fixture.prepublication_parts();
            with_fixture_checker(&fixture, &parts, false, |checker| {
                let raw = checker.run().expect("actual planner traversal");
                assert!(checker.diagnostics.is_empty(), "{:?}", checker.diagnostics);
                assert!(raw.deferred.is_empty(), "{:?}", raw.deferred);
                println!(
                    "cb-retained-map-planner rooted={rooted} positive={positive} reverse={reverse} count={} proofs={:?}",
                    raw.retained_map_proofs.len(),
                    raw.retained_map_proofs
                );
                if !positive {
                    assert!(
                        raw.retained_map_proofs.is_empty(),
                        "unsupported source must not seal"
                    );
                    assert!(
                        project(
                            &raw.retained_map_proofs,
                            &raw.drops,
                            checker.loans.as_slice(),
                            checker.receiver_facts.as_slice()
                        )
                        .is_none()
                    );
                    return;
                }
                let [proof] = raw.retained_map_proofs.as_slice() else {
                    panic!("UNRESOLVED: exact root must yield one actual planner-owned proof");
                };
                let source = &proof.source;
                assert_eq!(
                    proof.roots.each_ref().map(|owner| owner.symbol),
                    [fixture.symbol(0, "left"), fixture.symbol(0, "right")]
                );
                assert_eq!(
                    proof.holders.each_ref().map(|owner| owner.symbol),
                    source.holders.each_ref().map(|h| h.symbol)
                );
                assert_eq!(proof.taken, proof.holders);
                assert!(
                    proof
                        .roots
                        .iter()
                        .chain(&proof.holders)
                        .all(|owner| owner.owner.is_some())
                );
                assert!(proof.selected.owner.is_none());
                assert_eq!(proof.selected.symbol, source.split.2);
                for i in 0..2 {
                    assert_eq!(
                        proof.skipped[i].target(),
                        UnitDropTarget::Named(proof.holders[1 - i].symbol)
                    );
                    assert_eq!(
                        proof.skipped[i].point(),
                        UnitDropPoint::BranchEntry {
                            control: source.split.1,
                            branch: i
                        }
                    );
                    assert_eq!(
                        proof.root_drops[i].point(),
                        UnitDropPoint::CallReturn(source.roots[i].call)
                    );
                    assert_eq!(
                        proof.root_drops[i].target(),
                        UnitDropTarget::Named(proof.roots[i].symbol)
                    );
                    assert!(
                        raw.drops.contains(&proof.skipped[i])
                            && raw.drops.contains(&proof.root_drops[i])
                    );
                }
                for (site, evidence) in source.sites.iter().zip(&proof.calls) {
                    assert_eq!(evidence.checked.receiver_loan.argument(), site.receiver);
                    assert_eq!(evidence.checked.receiver.call(), site.call);
                    assert_eq!(evidence.checked.key.argument(), site.key);
                    assert_eq!(evidence.checked.callback.argument(), site.action);
                    assert_eq!(evidence.registered, evidence.removed);
                    assert_eq!(
                        evidence.removed,
                        [
                            Action::EndReceiverLoan(evidence.checked.receiver.clone()),
                            Action::EndCallLoan(evidence.checked.key.clone()),
                            Action::EndCallLoan(evidence.checked.callback.clone())
                        ]
                    );
                }
                assert_eq!(
                    proof.selected_drop.point(),
                    UnitDropPoint::CallReturn(source.sites[2].call)
                );
                assert_eq!(
                    proof.selected_drop.target(),
                    UnitDropTarget::Named(proof.selected.symbol)
                );
                assert!(raw.drops.contains(&proof.selected_drop));
                assert!(raw.retained_aliases.is_empty());
                assert!(raw.conditional_aliases.is_empty());
                assert!(raw.map_callback_choices.is_empty());
                let proofs = raw.retained_map_proofs.as_slice();
                let index = project(
                    proofs,
                    &raw.drops,
                    checker.loans.as_slice(),
                    checker.receiver_facts.as_slice(),
                )
                .expect("actual checked and final rows agree in the private test projection");
                assert_eq!(index.len(), 3);
                for site in &source.sites {
                    assert_eq!(index.get(&site.call), Some(&source.scope));
                }
                // Mutate only copies of actual observed rows/proofs: missing cleanup,
                // duplicate checked receiver, ambiguous proof and wrong drain order.
                let missing = raw
                    .drops
                    .iter()
                    .copied()
                    .filter(|row| *row != proof.selected_drop)
                    .collect::<Vec<_>>();
                assert!(
                    project(
                        proofs,
                        &missing,
                        checker.loans.as_slice(),
                        checker.receiver_facts.as_slice()
                    )
                    .is_none()
                );
                let mut duplicate_receivers = checker.receiver_facts.to_vec();
                duplicate_receivers.push(proof.calls[0].checked.receiver.clone());
                assert!(
                    project(
                        proofs,
                        &raw.drops,
                        checker.loans.as_slice(),
                        &duplicate_receivers
                    )
                    .is_none()
                );
                assert!(
                    project(
                        &[proof.clone(), proof.clone()],
                        &raw.drops,
                        checker.loans.as_slice(),
                        checker.receiver_facts.as_slice()
                    )
                    .is_none()
                );
                let mut reversed_drain = proof.clone();
                reversed_drain.calls[0].removed.swap(1, 2);
                assert!(
                    project(
                        &[reversed_drain],
                        &raw.drops,
                        checker.loans.as_slice(),
                        checker.receiver_facts.as_slice()
                    )
                    .is_none()
                );
                println!(
                    "cb-retained-map-private-index rooted={rooted} reverse={reverse} actual calls=3 wrong-row controls=4; test only, no publication"
                );
            });
        }
    }
}

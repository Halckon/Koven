//! Conservative lexical/typed admission, separate from actual action closure validation.
use super::*;
use crate::ownership_checking::compilation_unit::loan_region_validation::{Candidate, Expected};
use crate::ownership_checking::{LoanKind, UnitLoanTarget};
use crate::type_checking::{CallableResultSource, UnitCallTarget, UnitItemId};

pub(super) struct AdmissionIndex {
    callables: BTreeMap<usize, UnitItemId>,
    pub(super) receivers: BTreeMap<UnitExpressionId, Vec<usize>>,
    pub(super) loans: BTreeMap<UnitExpressionId, Vec<usize>>,
}

impl AdmissionIndex {
    // Planner holds a shared reference to the checked source. Fact appends and
    // rollback finish before this snapshot; replay planners share the same cell.
    pub(super) fn get<'cell>(
        cell: &'cell std::cell::OnceCell<Self>,
        checker: &Checker<'_>,
    ) -> &'cell Self {
        cell.get_or_init(|| {
            let mut calls = BTreeMap::new();
            for &item in checker.parsed.roots() {
                let Ok(node) = checker.parsed.ast().items().get(item) else {
                    continue;
                };
                let Item::Function { name, form, .. } = node.payload() else {
                    continue;
                };
                if checker.receiver_context(*name).is_some() {
                    continue;
                }
                let expressions = match form {
                    FunctionForm::Explicit {
                        body: FunctionBody::Expression { expression, .. },
                        ..
                    } => Some(vec![*expression]),
                    FunctionForm::ImplicitUnitBlock(body)
                    | FunctionForm::Explicit {
                        body: FunctionBody::Block(body),
                        ..
                    } => checker
                        .parsed
                        .ast()
                        .statements()
                        .get(*body)
                        .ok()
                        .and_then(|node| {
                            let Statement::Block { elements } = node.payload() else {
                                return None;
                            };
                            elements
                                .iter()
                                .map(|id| {
                                    let node = checker.parsed.ast().statements().get(*id).ok()?;
                                    if let Statement::Expression { expression } = node.payload() {
                                        Some(*expression)
                                    } else {
                                        None
                                    }
                                })
                                .collect::<Option<Vec<_>>>()
                        }),
                    _ => None,
                };
                let Some(expressions) = expressions else {
                    continue;
                };
                if expressions.iter().all(|id| {
                    checker
                        .parsed
                        .ast()
                        .expressions()
                        .get(*id)
                        .is_ok_and(|node| matches!(node.payload(), Expression::Call { .. }))
                }) {
                    for id in expressions {
                        calls.insert(id.index(), UnitItemId::new(checker.source_unit, item));
                    }
                }
            }
            let loan_base = checker.source_loan_base;
            let receiver_base = checker.source_receiver_base;
            let source_loans = checker
                .loans
                .get(loan_base..)
                .expect("loan rollback must preserve the preceding source prefix");
            let source_receivers = checker
                .receiver_facts
                .get(receiver_base..)
                .expect("receiver rollback must preserve the preceding source prefix");
            let mut loans = BTreeMap::<_, Vec<_>>::new();
            // The admission users still dereference global aggregate
            // ordinals, not an index into these current-source slices.
            for (offset, loan) in source_loans.iter().enumerate() {
                #[cfg(test)]
                source_index_work::visit(0);
                loans
                    .entry(loan.call())
                    .or_default()
                    .push(loan_base + offset);
            }
            let mut receivers = BTreeMap::<_, Vec<_>>::new();
            for (offset, receiver) in source_receivers.iter().enumerate() {
                #[cfg(test)]
                source_index_work::visit(1);
                receivers
                    .entry(receiver.call())
                    .or_default()
                    .push(receiver_base + offset);
            }
            AdmissionIndex {
                receivers,
                callables: calls,
                loans,
            }
        })
    }
}

impl DropPlanner<'_, '_> {
    pub(super) fn enter_loan_region(&mut self, call: ExpressionId, state: &ValueState) -> usize {
        let mut callable = self
            .loan_region_index()
            .callables
            .get(&call.index())
            .copied();
        let expected = callable.and_then(|_| self.loan_region_expected(call, state));
        let receiver_protocol = self
            .checker
            .typed
            .call(self.checker.unit_expression(call))
            .is_some_and(|call| call.receiver().is_some());
        let consumer = self.loan_consumer_region_expected(call, state);
        if let Some((item, _)) = &consumer {
            callable = Some(*item);
        }
        let protocol = if self.is_consumer_loan_region(call) {
            4
        } else if receiver_protocol {
            2
        } else if self.is_named_loan_region(call) {
            3
        } else {
            1
        };
        let receiver =
            callable.and_then(|item| self.loan_receiver_region_expected(call, item, state));
        let named = callable.and_then(|item| self.loan_named_region_expected(call, item, state));
        self.iteration_actions.enter_region(Candidate {
            call: self.checker.unit_expression(call),
            callable,
            expected,
            protocol,
            receiver,
            named,
            consumer: consumer.map(|(_, expected)| expected),
            start: 0,
            end: None,
        })
    }

    pub(super) fn loan_region_index(&self) -> &AdmissionIndex {
        AdmissionIndex::get(&self.loan_region_index, self.checker)
    }

    fn loan_region_expected(
        &self,
        expression: ExpressionId,
        state: &ValueState,
    ) -> Option<Vec<Expected>> {
        if !self.loop_boundaries.is_empty()
            || !state.iterations.is_empty()
            || !state.pending_loans.is_empty()
            || !state.pending_temporaries.is_empty()
            || !state.pending_borrows.is_empty()
            || !state.pending_capture_borrows.is_empty()
            || !state.pending_borrow_results.is_empty()
        {
            return None;
        }
        let id = self.checker.unit_expression(expression);
        let call = self.checker.typed.call(id)?;
        if !matches!(call.target(), UnitCallTarget::Declaration(_))
            || call.receiver().is_some()
            || call.result_source() != CallableResultSource::Owned
            || call.aborts()
            || !call.instance().type_arguments().is_empty()
            || !matches!(
                self.checker.typed.types().get(call.return_type()),
                Some(UnitTypeKind::Builtin(BuiltinType::Int | BuiltinType::Unit))
            )
        {
            return None;
        }
        let Expression::Call {
            callee, arguments, ..
        } = self
            .checker
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .ok()?
            .payload()
        else {
            return None;
        };
        if !matches!(
            self.checker
                .parsed
                .ast()
                .expressions()
                .get(*callee)
                .ok()?
                .payload(),
            Expression::Name
        ) || arguments.len() != call.arguments().len()
        {
            return None;
        }
        let contracts = self
            .checker
            .contracts_by_call
            .get(&id)
            .map_or(&[][..], Vec::as_slice);
        if contracts.len() != arguments.len() {
            return None;
        }
        let loans = self
            .loan_region_index()
            .loans
            .get(&id)
            .map_or(&[][..], Vec::as_slice);
        if loans.len() != arguments.len() {
            return None;
        }
        let mut expected = Vec::new();
        for (index, argument) in arguments.iter().enumerate() {
            let typed = call.arguments()[index];
            let contract = contracts[index];
            let argument_id = self.checker.unit_expression(argument.value);
            let node = self
                .checker
                .parsed
                .ast()
                .expressions()
                .get(argument.value)
                .ok()?;
            let Expression::String { parts, .. } = node.payload() else {
                return None;
            };
            if !parts.iter().all(|part| matches!(part, StringPart::Text(_)))
                || typed.argument_index() != index
                || typed.mode() != ParameterMode::Borrow
                || typed.crosses_thread()
                || contract.crosses_thread()
                || contract.kind() != UnitCallArgumentOwnershipKind::SharedLoan
                || contract.argument() != argument_id
                || contract.call() != id
                || contract.parameter_index() != typed.parameter_index()
                || contract.parameter_type() != typed.parameter_type()
                || self.checker.typed.expression_type(argument_id) != Some(typed.parameter_type())
                || !matches!(
                    self.checker.typed.types().get(typed.parameter_type()),
                    Some(UnitTypeKind::Builtin(BuiltinType::String))
                )
            {
                return None;
            }
            let matches: Vec<_> = loans
                .iter()
                .map(|&index| &self.checker.loans[index])
                .filter(|loan| loan.argument() == argument_id)
                .collect();
            let [loan] = matches.as_slice() else {
                return None;
            };
            if loan.begin_span() != node.span()
                || loan.parameter_span() != contract.parameter_span()
                || loan.kind() != LoanKind::Shared
                || loan.target() != &UnitLoanTarget::Temporary(argument_id)
            {
                return None;
            }
            expected.push(Expected {
                loan: (*loan).clone(),
                origin: node.span(),
            });
        }
        Some(expected)
    }
}

#[cfg(test)]
mod source_index_work {
    use super::*;
    use crate::ownership_checking::{
        UnitDropPoint, UnitLoanAction, UnitLoanActionCoverage, UnitReceiverOwnershipKind,
        UnitReceiverOwnershipTarget, compilation_unit::formed_tests::Fixture,
    };
    use std::{cell::Cell, collections::BTreeSet};

    thread_local! {
        static VISITS: Cell<Option<[usize; 2]>> = const { Cell::new(None) };
    }

    pub(super) fn visit(index: usize) {
        VISITS.with(|slot| {
            if let Some(mut counts) = slot.get() {
                counts[index] += 1;
                slot.set(Some(counts));
            }
        });
    }

    fn measure(run: impl FnOnce()) -> [usize; 2] {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                VISITS.with(|slot| slot.set(None));
            }
        }
        VISITS.with(|slot| assert!(slot.replace(Some([0; 2])).is_none()));
        let _reset = Reset;
        run();
        VISITS.with(|slot| slot.take().unwrap())
    }

    #[test]
    fn ordinary_loan_region_index_visits_only_current_source_facts() {
        const API: &str =
            "package api\nfun inspect(text: String): Int = 1\nclass Reader { fun read(): Int = 1 }";
        for count in [8, 16] {
            let texts = (0..count)
                .map(|i| {
                    let package = format!("p{i:02}");
                    (
                        format!("{package}/source.ko"),
                        format!(
                            r#"package {package}
import api.inspect
import api.Reader
fun run(): Unit {{ inspect("kept") }}
fun runReceiver(own node: Reader): Unit {{ node.read() }}"#
                        ),
                    )
                })
                .collect::<Vec<_>>();
            for reversed in [false, true] {
                let mut inputs = vec![("api/source.ko", API)];
                inputs.extend(
                    texts
                        .iter()
                        .map(|(file, source)| (file.as_str(), source.as_str())),
                );
                if reversed {
                    inputs.reverse();
                }
                let fixture = Fixture::new(&inputs);
                let api_index = inputs
                    .iter()
                    .position(|(file, _)| *file == "api/source.ko")
                    .unwrap();
                let api_source = fixture.parsed[api_index].source_id();
                let visits = measure(|| {
                    let checked = fixture
                        .shared()
                        .validate()
                        .expect("genuine ordinary validated Unit");
                    let facts = checked.ownership();
                    assert_eq!(facts.loans().len(), count);
                    assert_eq!(facts.receiver_call_return_ends().len(), count);
                    let mut resolved_locs = BTreeSet::new();
                    let mut original_targets = BTreeSet::new();
                    for i in (0..inputs.len()).filter(|&i| i != api_index) {
                        let source = fixture.source(i);
                        let call = UnitExpressionId::new(
                            source,
                            fixture.expression(i, r#"inspect("kept")"#),
                        );
                        let arg = UnitExpressionId::new(source, fixture.expression(i, r#""kept""#));
                        let observation = facts
                            .loan_action_observations()
                            .iter()
                            .find(|row| row.source() == source)
                            .expect("unique real planner catalog");
                        let region = observation
                            .regions()
                            .iter()
                            .find(|row| row.call() == call)
                            .expect("actual cross-source call region");
                        assert_eq!(region.coverage(), UnitLoanActionCoverage::Complete);
                        assert_eq!(region.protocol_version(), 1);
                        assert_eq!(region.callable().unwrap().source_unit(), source);
                        let mut begins = region.action_ids().filter_map(|action| match observation
                            .action(&action)
                        {
                            Some(UnitLoanAction::Begin(loan)) => Some(loan),
                            _ => None,
                        });
                        let loan = begins.next().expect("actual ordinary loan Begin");
                        assert!(begins.next().is_none());
                        assert_eq!(loan.call(), call);
                        assert_eq!(loan.argument(), arg);
                        assert_eq!(loan.parameter_span().unwrap().source_id(), api_source);
                        assert_eq!(loan.target(), &UnitLoanTarget::Temporary(arg));
                        assert!(facts.loans().contains(loan));
                        let receiver_call =
                            UnitExpressionId::new(source, fixture.expression(i, "node.read()"));
                        let root = fixture.symbol(i, "node");
                        let end = facts
                            .receiver_call_return_ends()
                            .iter()
                            .find(|row| row.receiver().call() == receiver_call)
                            .expect("genuine original receiver End");
                        assert_eq!(end.point(), UnitDropPoint::CallReturn(receiver_call));
                        assert_eq!(end.receiver().kind(), UnitReceiverOwnershipKind::SharedLoan);
                        assert!(
                            matches!(end.receiver().target(), UnitReceiverOwnershipTarget::Place(place)
                            if place.is_root() && place.root() == root)
                        );
                        let recv_region = observation
                            .regions()
                            .iter()
                            .find(|row| row.call() == receiver_call)
                            .expect("actual receiver region");
                        assert_eq!(recv_region.protocol_version(), 2);
                        assert_eq!(recv_region.coverage(), UnitLoanActionCoverage::Complete);
                        assert_eq!(recv_region.callable().unwrap().source_unit(), source);
                        let mut beginnings = recv_region.action_ids().filter_map(|action| {
                            match observation.action(&action) {
                                Some(UnitLoanAction::ReceiverBegin(fact)) => Some(fact),
                                _ => None,
                            }
                        });
                        assert_eq!(beginnings.next(), Some(end.receiver()));
                        assert!(beginnings.next().is_none());
                        assert_eq!(
                            end.receiver().declaration_span().unwrap().source_id(),
                            api_source
                        );
                        assert!(original_targets.insert(root));
                        resolved_locs.insert((
                            call.expression().index(),
                            receiver_call.expression().index(),
                        ));
                    }
                    assert_eq!(
                        resolved_locs.len(),
                        1,
                        "bare AST collisions across real sources"
                    );
                });
                eprintln!(
                    "ordinary loan-region index row visits at {count} sources, reversed={reversed}: {visits:?}"
                );
                assert_eq!(visits, [count; 2]);
            }
        }
    }
}

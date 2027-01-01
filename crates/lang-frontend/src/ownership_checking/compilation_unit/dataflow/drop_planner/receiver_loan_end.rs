//! 观察正常完成、return/break/continue 和 Result 传播退出时实际结束的接收者借用。
//! 传播退出还保留同一调用已结束的临时 String 实参借用，沿用原有清理顺序。
use super::{DropPlanner, PlannerDropPoint, ValueState};
use crate::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{
        BorrowBindingStorage, LoanKind, OwnershipBindingKind, UnitIterationCleanupAction as Action,
        UnitLoanFact, UnitLoanTarget, UnitReceiverCallPrefixEndFact, UnitReceiverCallReturnEndFact,
        UnitReceiverOwnershipFact, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    parser::Expression,
    type_checking::{
        BuiltinType, CallableResultSource, NominalKind, ParameterMode, UnitCallReceiverOrigin,
        UnitCallTarget, UnitTypeKind,
    },
};
use std::collections::BTreeMap;
mod mbc02;
#[cfg(feature = "loan-observation-test-support")]
pub(in crate::ownership_checking::compilation_unit) mod mbc02_private;
pub(in crate::ownership_checking::compilation_unit) mod vpl01_private;

// Build once after checker rollback is complete. None permanently poisons a
// duplicate call, even if the repeated facts are identical. Borrow the actual
// successful transitions; never reconstruct activation from receiver descriptors.
pub(super) fn activation_index(
    witnesses: &[UnitReceiverOwnershipFact],
) -> BTreeMap<crate::type_checking::UnitExpressionId, Option<&UnitReceiverOwnershipFact>> {
    let mut index = BTreeMap::new();
    for witness in witnesses {
        index
            .entry(witness.call())
            .and_modify(|entry| *entry = None)
            .or_insert(Some(witness));
    }
    index
}

impl DropPlanner<'_, '_> {
    // Bridge a real checker transition only after planner arguments completed.
    // A Nothing callee still activates before dispatch; an early-exiting argument
    // never reaches this point. This is not a dynamic execution timeline.
    pub(super) fn observe_receiver_activation(&mut self, call: ExpressionId, state: &ValueState) {
        let call = self.checker.unit_expression(call);
        let Some(Some(witness)) = self.receiver_activation_index.get(&call) else {
            return;
        };
        let mut pending =
            state
                .pending_loans
                .iter()
                .filter_map(|super::model::PendingLoan(action, _, _)| match action {
                    Action::EndReceiverLoan(receiver) if receiver.call() == call => Some(receiver),
                    _ => None,
                });
        let Some(receiver) = pending.next() else {
            return;
        };
        if pending.next().is_none() && receiver == *witness {
            self.iteration_actions.activate_receiver(receiver.clone());
            vpl01_private::record(
                self,
                state.lambda,
                &state.values,
                &Action::EndReceiverLoan(receiver.clone()),
                vpl01_private::Phase::Activate,
            );
        }
    }

    /// This is only a prospective producer. ActionSource must still observe
    /// the real receiver End followed by the matching ordinary named Drop.
    fn owned_string_result_named_receiver(
        &self,
        fact: &UnitReceiverOwnershipFact,
    ) -> Option<UnitSymbolId> {
        let call = fact.call();
        let typed = self.checker.typed;
        let descriptor = typed.call(call)?;
        let receiver = descriptor.receiver()?;
        let UnitCallReceiverOrigin::Expression(origin) = receiver.origin() else {
            return None;
        };
        let UnitReceiverOwnershipTarget::Place(place) = fact.target() else {
            return None;
        };
        let root = place.root();
        if call.source_unit() != self.checker.source_unit
            || origin.source_unit() != call.source_unit()
            || fact.source() != receiver.origin()
            || fact.kind() != UnitReceiverOwnershipKind::SharedLoan
            || fact.is_receiver_reservation()
            || fact.activation_point().is_some()
            || fact.receiver_type() != receiver.ty()
            || receiver.mode() != ParameterMode::Borrow
            || receiver.is_qualified_super()
            || !matches!(descriptor.target(), UnitCallTarget::Symbol(_))
            || !descriptor.instance().type_arguments().is_empty()
            || !descriptor.arguments().is_empty()
            || descriptor.aborts()
            || descriptor.result_source() != CallableResultSource::Owned
            || typed.types().builtin(BuiltinType::String) != Some(descriptor.return_type())
            || self.checker.call_dispatch.get(&call) != Some(&true)
            || !self.checker.entered_calls.contains(&call)
            || !place.is_root()
            || self.checker.symbol_kind(root) != Some(SymbolKind::Variable)
            || !self.is_observable_owned_loan_root(root)
            || typed.symbol_type(root) != Some(receiver.ty())
            || typed.is_resource_type(receiver.ty()) != Some(false)
            || !self
                .checker
                .parsed
                .ast()
                .expressions()
                .get(origin.expression())
                .is_ok_and(|node| matches!(node.payload(), Expression::Name))
        {
            return None;
        }
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(receiver.ty())?
        else {
            return None;
        };
        (arguments.is_empty()
            && typed
                .signatures()
                .declaration(*declaration)
                .and_then(|signature| signature.nominal())
                .is_some_and(|nominal| nominal.kind() == NominalKind::Class))
        .then_some(root)
    }

    /// An imported Shared formal of an interface-bounded type parameter.
    /// Its actual receiver reborrow may retire without dropping the parent.
    fn imported_bound_string_receiver(
        &self,
        fact: &UnitReceiverOwnershipFact,
    ) -> Option<UnitSymbolId> {
        use crate::type_checking::{UnitCallableTarget, UnitTypeParameterBound};
        let call = fact.call();
        let typed = self.checker.typed;
        let descriptor = typed.call(call)?;
        let receiver = descriptor.receiver()?;
        let (
            UnitCallReceiverOrigin::Expression(origin),
            UnitReceiverOwnershipTarget::Place(place),
            UnitCallTarget::Symbol(member),
        ) = (receiver.origin(), fact.target(), descriptor.target())
        else {
            return None;
        };
        let root = place.root();
        if call.source_unit() != self.checker.source_unit
            || origin.source_unit() != call.source_unit()
            || root.source_unit() != call.source_unit()
            || descriptor.expression() != call
            || fact.source() != receiver.origin()
            || fact.receiver_type() != receiver.ty()
            || fact.kind() != UnitReceiverOwnershipKind::SharedLoan
            || fact.is_receiver_reservation()
            || fact.activation_point().is_some()
            || receiver.mode() != ParameterMode::Borrow
            || receiver.is_qualified_super()
            || !place.is_root()
            || self.checker.symbol_kind(root) != Some(SymbolKind::ValueParameter)
            || !self
                .checker
                .bindings
                .get(&root)
                .is_some_and(|binding| binding.kind() == OwnershipBindingKind::Shared)
            || typed.symbol_type(root) != Some(receiver.ty())
            || !self
                .checker
                .parsed
                .ast()
                .expressions()
                .get(origin.expression())
                .is_ok_and(|node| matches!(node.payload(), Expression::Name))
            || !self
                .checker
                .place(origin.expression())
                .is_ok_and(|operand| operand.as_ref() == Some(place))
            || !descriptor.instance().type_arguments().is_empty()
            || !descriptor.arguments().is_empty()
            || descriptor.aborts()
            || descriptor.result_source() != CallableResultSource::Owned
            || typed.types().builtin(BuiltinType::String) != Some(descriptor.return_type())
            || self.checker.call_dispatch.get(&call) != Some(&true)
            || !self.checker.entered_calls.contains(&call)
        {
            return None;
        }
        let UnitTypeKind::TypeParameter(formal) = typed.types().get(receiver.ty())? else {
            return None;
        };
        let UnitTypeParameterBound::Interface(bound) =
            typed.signatures().type_parameter(*formal)?.bound()
        else {
            return None;
        };
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(bound)?
        else {
            return None;
        };
        let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
        if nominal.kind() != NominalKind::Interface || !arguments.is_empty() {
            return None;
        }
        // This deliberately bounded contract has one abstract member.
        // Do not scan the nominal's member catalogue for each call.
        let [signature] = nominal.members() else {
            return None;
        };
        (signature.target() == UnitCallableTarget::Symbol(member) && !signature.has_body()
            && signature.parameters().is_empty()
            && signature.type_parameters().is_empty() && signature.return_type() == descriptor.return_type()
            && signature.result_source() == CallableResultSource::Owned
            && signature.receiver().is_some_and(|borrow| borrow.mode() == ParameterMode::Borrow
                && matches!(typed.types().get(borrow.ty()), Some(UnitTypeKind::StaticSelf(owner)) if *owner == bound))).then_some(root)
    }

    fn has_named_receiver_place_syntax(&self, mut operand: ExpressionId) -> bool {
        loop {
            let Ok(node) = self.checker.parsed.ast().expressions().get(operand) else {
                return false;
            };
            match node.payload() {
                Expression::Group { expression } => operand = *expression,
                Expression::Member {
                    receiver,
                    safe: false,
                    ..
                } => operand = *receiver,
                Expression::Name => return true,
                _ => return false,
            }
        }
    }

    fn observes_bounded_receiver(&self, receiver: &UnitReceiverOwnershipFact) -> bool {
        let Some(call) = self.checker.typed.call(receiver.call()) else {
            return false;
        };
        if receiver.kind() != UnitReceiverOwnershipKind::SharedLoan
            || !matches!(
                call.target(),
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
            )
            || call.result_source() != CallableResultSource::Owned
        {
            return false;
        }
        // This uses the already checked nominal identity, not the planner's
        // current receiver context (prefix observations are collected later).
        if let UnitReceiverOwnershipTarget::This(owner) = receiver.target() {
            let concrete = matches!(
                self.checker.typed.types().get(receiver.receiver_type()),
                Some(UnitTypeKind::Nominal { declaration, .. }) if declaration == owner
            );
            let same_source = match receiver.source() {
                UnitCallReceiverOrigin::ImplicitThis(source) => source == *owner,
                UnitCallReceiverOrigin::Expression(source) => {
                    source.source_unit() == receiver.call().source_unit()
                        && self
                            .checker
                            .expression_is_this(source.expression())
                            .unwrap_or(false)
                }
            };
            let provider = self.checker.iterations.values().any(|plan| {
                matches!(plan.source(), Some(UnitLoanTarget::This(source)) if source == owner)
            }) || self.checker.map_iterations.values().any(|plan| {
                matches!(plan.source(), Some(UnitLoanTarget::This(source)) if source == owner)
            });
            return concrete && same_source && !provider;
        }
        let UnitCallReceiverOrigin::Expression(operand) = receiver.source() else {
            return false;
        };
        let full_operand = operand.expression();
        if !self.has_named_receiver_place_syntax(full_operand) {
            return false;
        }
        // Resolve the complete typed field path, not merely its named backing root.
        // The syntax walk excludes this fields, indices, safe access and temporaries.
        let Ok(Some(operand_place)) = self.checker.place(full_operand) else {
            return false;
        };
        // Direct first-level bindings retain a canonical source lease. Observe
        // the existing child token; never reinterpret the alias as an owned root
        // or infer a payload address from a callee's borrow-result source.
        let place = if let Some(binding) = self.borrow_binding_by_symbol(operand_place.root()) {
            if !operand_place.is_root()
                || binding.storage() != BorrowBindingStorage::BorrowedStorage
                || binding.parent().is_some()
                || binding.source_loan().is_some()
                || binding.initializer().source_unit() != receiver.call().source_unit()
                || !self.has_named_receiver_place_syntax(binding.initializer().expression())
            {
                return false;
            }
            let UnitLoanTarget::Place(origin) = binding.origin() else {
                return false;
            };
            let Ok(Some(initializer)) = self.checker.place(binding.initializer().expression())
            else {
                return false;
            };
            if &initializer != origin {
                return false;
            }
            origin
        } else {
            &operand_place
        };
        let root = place.root();
        let provenance = self.loan_provenance();
        let owned = provenance.formed_owned.contains(&root)
            || self
                .checker
                .bindings
                .get(&root)
                .is_some_and(|binding| binding.kind() == OwnershipBindingKind::Owned);
        // A nested Shared receiver reborrow may end while the caller's parameter
        // loan and owner remain live. Borrow/Inout parameters may both establish
        // Shared reborrows; this does not admit an Exclusive receiver reservation.
        let nonowning_parameter = self.checker.symbol_kind(root)
            == Some(SymbolKind::ValueParameter)
            && self.checker.bindings.get(&root).is_some_and(|binding| {
                matches!(
                    binding.kind(),
                    OwnershipBindingKind::Shared | OwnershipBindingKind::Exclusive
                )
            });
        // Keep the same root membership checks on the immutable checker index.
        let provider = provenance.iteration_providers.contains(&root);
        (owned || nonowning_parameter)
            && !provider
            && place.elements().is_empty()
            && matches!(
                self.checker.symbol_kind(root),
                Some(SymbolKind::Variable | SymbolKind::ValueParameter)
            )
            && !provenance.borrow_bindings.contains(&root)
            && matches!(receiver.target(), UnitReceiverOwnershipTarget::Place(target) if target == place)
    }

    // A normal-return observation for a direct owned or Inout parameter root. This
    // consumes the actual pending token; it does not certify activation or restore
    // the parent permission, and does not broaden the Shared-only legacy projection.
    fn observes_exclusive_root_return(&self, receiver: &UnitReceiverOwnershipFact) -> bool {
        if receiver.kind() != UnitReceiverOwnershipKind::ExclusiveLoan
            || !receiver.is_receiver_reservation()
            || receiver.activation_point() != Some(receiver.call())
        {
            return false;
        }
        let Some(call) = self.checker.typed.call(receiver.call()) else {
            return false;
        };
        if !matches!(
            call.target(),
            UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
        ) || call.result_source() != CallableResultSource::Owned
        {
            return false;
        }
        let UnitCallReceiverOrigin::Expression(operand) = receiver.source() else {
            return false;
        };
        // A canonical backing place can omit a field projection. Bound this
        // observation to the actual Name/Group operand, not just its root place.
        let mut expression = operand.expression();
        loop {
            let Ok(node) = self.checker.parsed.ast().expressions().get(expression) else {
                return false;
            };
            match node.payload() {
                Expression::Group { expression: inner } => expression = *inner,
                Expression::Name => break,
                _ => return false,
            }
        }
        let Ok(Some(place)) = self.checker.place(operand.expression()) else {
            return false;
        };
        let root = place.root();
        let provenance = self.loan_provenance();
        let admitted_root = match self.checker.symbol_kind(root) {
            Some(SymbolKind::Variable) => provenance.formed_owned.contains(&root),
            Some(SymbolKind::ValueParameter) => {
                self.checker.bindings.get(&root).is_some_and(|binding| {
                    matches!(
                        binding.kind(),
                        OwnershipBindingKind::Owned | OwnershipBindingKind::Exclusive
                    )
                })
            }
            _ => false,
        };
        place.elements().is_empty()
            && admitted_root
            && !provenance.iteration_providers.contains(&root)
            && !provenance.borrow_bindings.contains(&root)
            && matches!(receiver.target(), UnitReceiverOwnershipTarget::Place(target) if target == &place)
    }

    /// Retire exactly the tokens removed by the old normal-return retain. Move the
    /// qualifying receiver token into its own observation, never synthesize it from
    /// final descriptors. This does not add iteration actions or claim cross-table order.
    pub(super) fn finish_call_pending_loans(
        &mut self,
        call: ExpressionId,
        state: &mut ValueState,
        mut on_removed_receiver: impl FnMut(&UnitReceiverOwnershipFact),
    ) {
        let call = self.checker.unit_expression(call);
        self.consume_paired_range_terminal(
            crate::ownership_checking::UnitDropPoint::CallReturn(call),
            state,
        );
        state.paired_range_associations.discard_call(call);
        let selected_nested = self.nested_return_loan_to_keep(call, state);
        let selected_nested = selected_nested
            .or_else(|| super::nested_range_binding::retain_carrier(self, call, state));
        #[cfg(feature = "loan-observation-test-support")]
        let row03_generation = state.row03_generation.clone();
        for super::model::PendingLoan(action, _, acquisition) in
            state
                .pending_loans
                .extract_if(.., |super::model::PendingLoan(action, _, _)| match action {
                    Action::EndCallLoan(loan) => {
                        loan.call() == call && selected_nested.as_ref() != Some(loan)
                    }
                    Action::EndReceiverLoan(receiver) => receiver.call() == call,
                    _ => false,
                })
        {
            #[cfg(test)]
            super::cb_retained_map_raw::drain(
                self,
                call,
                super::cb_retained_map_raw::DrainPath::General,
                &action,
            );
            #[cfg(feature = "loan-observation-test-support")]
            if super::row03_private::removed(self, call, &action, row03_generation.as_ref())
                && let Some(generation) = &mut state.row03_generation
            {
                generation.removed_end = Some(true);
            }
            vpl01_private::record(
                self,
                state.lambda,
                &state.values,
                &action,
                vpl01_private::Phase::End,
            );
            #[cfg(feature = "loan-observation-test-support")]
            mbc02_private::record(
                self,
                state.lambda,
                state.iterations.is_empty(),
                &action,
                false,
            );
            self.retained_map_drain(call, &action);
            if let Action::EndReceiverLoan(receiver) = &action {
                on_removed_receiver(receiver);
                let _ = self.partial_resource.record_member_return(
                    self.checker,
                    receiver,
                    &state.values,
                );
            }
            #[cfg(test)]
            if let Action::EndReceiverLoan(receiver) = &action
                && let Some(probe) = &mut self.origin_probe
            {
                probe.push(
                    super::owner_transport::origin_probe::Event::ReceiverRemoved(receiver.clone()),
                );
            }
            match action {
                Action::EndReceiverLoan(receiver)
                    if self.observes_bounded_receiver(&receiver)
                        || self.observes_exclusive_root_return(&receiver)
                        || (self.propagating_temporary_receivers.contains(&call)
                            && self.propagating_class_method(&receiver)) =>
                {
                    if let Some(root) = self.owned_string_result_named_receiver(&receiver) {
                        self.iteration_actions
                            .observe_owned_string_receiver_end(call, root);
                    } else if let Some(root) = self.imported_bound_string_receiver(&receiver)
                        && !state.values.iter().any(|value| value.symbol == root)
                    {
                        self.iteration_actions
                            .observe_imported_string_receiver_end(call);
                    }
                    self.iteration_actions
                        .end_receiver(UnitReceiverCallReturnEndFact { receiver });
                }
                Action::EndCallLoan(loan) => {
                    if self.mbc02_inline_field_return(
                        state.lambda,
                        state.iterations.is_empty(),
                        &loan,
                    ) {
                        // This exact actual normal removal is the receipt, not a
                        // reconstruction from the final typed projection.
                        self.iteration_actions
                            .push_projected_print_end(loan.clone());
                    }
                    if let Some(scope) = self.active_same_backing_scope {
                        scope.end(
                            crate::ownership_checking::UnitDropPoint::CallReturn(call),
                            &loan,
                        );
                    }
                    self.observe_range_producer_removal(
                        &loan,
                        &mut state.paired_range_associations,
                    );
                    self.observe_alias_view_end(
                        PlannerDropPoint::CallReturn(call.expression()),
                        &loan,
                    );
                    self.observe_callback_end(
                        PlannerDropPoint::CallReturn(call.expression()),
                        &loan,
                    );
                    #[cfg(test)]
                    if let Some(probe) = &mut self.origin_probe {
                        probe.push(
                            super::owner_transport::origin_probe::Event::PendingBorrowRemoved {
                                loan: loan.clone(),
                                call,
                            },
                        );
                    }
                    self.iteration_actions
                        .capture_loop_return(&loan, acquisition.as_ref());
                    for pending in &mut state.borrow_binding_transports {
                        pending.capture_use_set_return(
                            &mut self.iteration_actions,
                            &loan,
                            acquisition.as_ref(),
                        );
                    }
                    if let Some((loan, acquisition)) = self.finish_binding_child_use(
                        loan,
                        acquisition,
                        &mut state.borrow_binding_transports,
                    ) {
                        self.observe_binding_use_return(
                            loan,
                            acquisition,
                            &mut state.borrow_binding_transports,
                        );
                    }
                }
                _ => {}
            }
        }
    }

    /// 传播退出限于普通类的具名根和完整临时值，不把投影的临时父对象当作接收者。
    fn propagating_class_method(&self, fact: &UnitReceiverOwnershipFact) -> bool {
        let call = fact.call();
        let typed = self.checker.typed;
        let UnitCallReceiverOrigin::Expression(origin) = fact.source() else {
            return false;
        };
        let Some(UnitTypeKind::Nominal { declaration, .. }) =
            typed.types().get(fact.receiver_type())
        else {
            return false;
        };
        if origin.source_unit() != self.checker.source_unit {
            return false;
        }
        let owner_mode = match fact.kind() {
            UnitReceiverOwnershipKind::SharedLoan => {
                let owner = match fact.target() {
                    UnitReceiverOwnershipTarget::Place(place) => {
                        self.observes_bounded_receiver(fact)
                            && place.is_root()
                            && typed.symbol_type(place.root()) == Some(fact.receiver_type())
                            && self
                                .checker
                                .place(origin.expression())
                                .is_ok_and(|actual| actual.as_ref() == Some(place))
                    }
                    UnitReceiverOwnershipTarget::Temporary(temporary) => {
                        *temporary == origin
                            && typed.expression_type(origin) == Some(fact.receiver_type())
                            && self.is_move_only_temporary(origin.expression())
                    }
                    UnitReceiverOwnershipTarget::This(_) => false,
                };
                owner.then_some(ParameterMode::Borrow)
            }
            UnitReceiverOwnershipKind::ExclusiveLoan => self
                .observes_exclusive_root_return(fact)
                .then_some(ParameterMode::Inout),
            _ => None,
        };
        let Some(expected_mode) = owner_mode else {
            return false;
        };
        typed
            .signatures()
            .declaration(*declaration)
            .and_then(|s| s.nominal())
            .is_some_and(|class| class.kind() == NominalKind::Class)
            && self.checker.entered_calls.contains(&call)
            && self.checker.call_dispatch.get(&call) == Some(&true)
            && typed.call(call).is_some_and(|descriptor| {
                matches!(descriptor.target(), UnitCallTarget::Symbol(_))
                    && descriptor.result_source() == CallableResultSource::Owned
                    && descriptor.receiver().is_some_and(|receiver| {
                        receiver.mode() == expected_mode
                            && !receiver.is_qualified_super()
                            && receiver.origin() == fact.source()
                            && receiver.ty() == fact.receiver_type()
                    })
            })
    }

    pub(super) fn completed_string_argument(&self, loan: &UnitLoanFact) -> bool {
        let argument = loan.argument();
        if argument.source_unit() != self.checker.source_unit {
            return false;
        }
        let typed = self.checker.typed;
        let Some(string) = typed.types().builtin(BuiltinType::String) else {
            return false;
        };
        // 分组常量在内层名称处物化。类型、实参契约和求值完成记录仍属于外层表达式。
        let owner = self
            .checker
            .constant_temporary_origin(argument.expression())
            .map_or(argument, |(owner, _)| owner);
        loan.kind() == LoanKind::Shared
            && loan.target() == &UnitLoanTarget::Temporary(owner)
            && self.checker.completed_arguments.contains(&argument)
            && typed.expression_type(argument) == Some(string)
            && self.is_move_only_temporary(argument.expression())
            && self
                .checker
                .contracts_by_call
                .get(&loan.call())
                .is_some_and(|contracts| {
                    contracts.iter().any(|contract| {
                        contract.argument() == argument
                            && contract.kind() == super::UnitCallArgumentOwnershipKind::SharedLoan
                            && contract.parameter_type() == string
                            && !contract.crosses_thread()
                    })
                })
    }

    pub(super) fn receiver_call_prefix_ends(&self) -> Vec<UnitReceiverCallPrefixEndFact> {
        let mut counts = BTreeMap::<_, (usize, usize, usize)>::new();
        let mut arguments = BTreeMap::<_, Vec<_>>::new();
        let mut ends = Vec::new();
        for (point, action) in self.iteration_actions.iter() {
            let PlannerDropPoint::ControlTransfer(transfer) = point else {
                continue;
            };
            let propagation = self
                .checker
                .typed
                .result_propagation(self.checker.unit_expression(*transfer))
                .is_some();
            if !propagation
                && !self
                    .checker
                    .parsed
                    .ast()
                    .expressions()
                    .get(*transfer)
                    .is_ok_and(|node| {
                        matches!(
                            node.payload(),
                            Expression::Return { .. }
                                | Expression::Break { .. }
                                | Expression::Continue { .. }
                        )
                    })
            {
                continue;
            }
            let (drops, calls, receivers) = counts.entry(transfer.index()).or_default();
            match action {
                Action::Drop(_) => *drops += 1,
                Action::EndCallLoan(loan) => {
                    // 只取同一出口、同一调用已发生的结束动作。嵌套调用和后续实参不能借用这份证明。
                    if propagation
                        && self
                            .checker
                            .receiver_contracts_by_call
                            .contains_key(&loan.call())
                        && self.completed_string_argument(loan)
                    {
                        arguments
                            .entry((transfer.index(), loan.call()))
                            .or_default()
                            .push(loan.clone());
                    }
                    *calls += 1;
                }
                Action::EndReceiverLoan(receiver) => {
                    let observed = if propagation {
                        self.propagating_class_method(receiver)
                            || self.observes_exclusive_root_return(receiver)
                    } else {
                        self.observes_bounded_receiver(receiver)
                    };
                    if observed {
                        ends.push(UnitReceiverCallPrefixEndFact {
                            receiver: receiver.clone(),
                            point: point.into_unit(self.checker.source_unit),
                            propagation_arguments: arguments
                                .remove(&(transfer.index(), receiver.call()))
                                .unwrap_or_default()
                                .into_boxed_slice(),
                            preceding_drops: *drops,
                            preceding_call_loan_ends: *calls,
                            preceding_receiver_loan_ends: *receivers,
                        });
                    }
                    *receivers += 1;
                }
                _ => {}
            }
        }
        ends
    }
}
